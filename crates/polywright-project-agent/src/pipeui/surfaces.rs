//! Live app views ([`PolySurfaceHost`]): pipeui's [`SurfaceHost`] over one
//! pipeui-surface [`Hub`] for the project window. Each run of a command
//! with `surface` gets a view: its private folder and socket, the
//! variables its app is launched with, and a [`LiveView`] in the window's
//! [`SurfaceRegistry`], which is how the UI draws its frames and sends its
//! input without going through the engine.
//!
//! Each view has a forwarding thread that waits on the view's events and
//! turns them into [`SurfaceEvent`]s for the engine, records frames for
//! the UI and wakes it. Nothing here blocks the driver or the UI: opening
//! a view (file I/O) happens in the driver's spawn job, every post is a
//! channel send, and the map of views is held only to look one up.
//!
//! Two of a command's `surface` policies are carried out here, where the
//! view and its clock are:
//!
//! - `hidden`: the UI says when a view shows ([`LiveView::set_visible`]).
//!   `throttle` and `pause` tell the view's session, which withholds
//!   frames (and with `pause` tells the app); `stop` cancels the run.
//! - `connect_timeout_s`: an app that never connects gets a `timeout`
//!   error on its descriptor and in the error strip, with what to check.
//!
//! `restart: on_crash` is the engine's, since it starts runs.
//!
//! GPU profiles ([`gpu`]): with the window's GPU, a view whose command
//! allows `gpu` gets the platform's backend, which answers only the app the
//! runner launched for it ([`PolySurfaceHost::started`]), and publishes
//! its texture for the UI in the view's [`TextureSlot`].

mod convert;
pub(crate) mod gpu;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use pipeui_core::doc::{DEFAULT_CONNECT_TIMEOUT_S, Hidden, ProfileChoice};
use pipeui_core::engine::RunId;
use pipeui_core::host::{
    PortError, PortErrorKind, SurfaceEvent, SurfaceHost, SurfaceRequest, SurfaceSink,
};
use pipeui_core::payload::Payload;
use pipeui_core::wellknown::SurfaceProblem;
use pipeui_surface::{
    Backend, Clock, Descriptor, Event, Hub, LiveView, Ports, Size, Spawner, Status,
    SurfaceRegistry, TextureSlot, View, ViewConfig,
};
use pipeui_sys::Launched;

use pipeui_surface::Arrived;

/// The size a view offers before its `live_view` says its own.
pub(crate) const FIRST_SIZE: Size = Size {
    width: 1280,
    height: 720,
    scale: 1.0,
};

/// How long a forwarding thread waits for an event before it looks at its
/// flags and its connect deadline again.
pub(crate) const POLL: Duration = Duration::from_millis(50);

/// What a view's GPU backend reports to.
#[derive(Debug, Default, Clone)]
pub(crate) struct ViewLink {
    /// Where its texture is published, for the UI.
    pub(crate) texture: Arc<TextureSlot>,
    /// The app it answers, once the runner launched it.
    pub(crate) app: Arc<Launched>,
}

/// The frame paths this build can offer, and the backends behind them.
pub(crate) trait Backends: Send + Sync {
    /// The host's profile preference, best first, for the hub; `file` is
    /// always possible.
    fn profiles(&self) -> Vec<String>;

    /// Fresh backends for a view whose command allows `order`, best first,
    /// reporting to `link`.
    fn backends(&self, order: &[ProfileChoice], link: &ViewLink) -> Vec<Box<dyn Backend>>;
}

/// The `file` profile only: a window with no GPU of its own to share
/// (glow, headless, tests). [`gpu::GpuBackends`] is the rest.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct FileOnly;

impl Backends for FileOnly {
    fn profiles(&self) -> Vec<String> {
        vec!["file".to_owned()]
    }

    fn backends(&self, _order: &[ProfileChoice], _link: &ViewLink) -> Vec<Box<dyn Backend>> {
        Vec::new()
    }
}

/// Stops a run whose view was hidden under `hidden: stop`: the panel and
/// the run.
pub(crate) type StopRun = Arc<dyn Fn(&str, RunId) + Send + Sync>;

/// What the host is made of.
pub(crate) struct SurfaceParts {
    /// The project window's hub.
    pub(crate) hub: Hub,
    /// The window's views, for its UI.
    pub(crate) registry: Arc<SurfaceRegistry>,
    /// The frame paths this build offers.
    pub(crate) backends: Arc<dyn Backends>,
    /// Stops a run.
    pub(crate) stop: StopRun,
    /// The time, for connect deadlines.
    pub(crate) clock: Arc<dyn Clock>,
    /// Starts the forwarding threads.
    pub(crate) spawner: Arc<dyn Spawner>,
    /// How long a forwarding thread waits at a time.
    pub(crate) poll: Duration,
}

/// One run's view.
struct Open {
    /// The view.
    view: Arc<View>,
    /// The UI's side of it, where visibility goes through the policy.
    live: Arc<LiveView>,
    /// Its declared ports, for values sent to it.
    ports: Ports,
    /// Whether the host closed it.
    closed: Arc<AtomicBool>,
    /// The app its GPU profile answers.
    app: Arc<Launched>,
}

/// pipeui's live app views, for one project window. See the
/// [module docs](self).
pub(crate) struct PolySurfaceHost {
    /// What it is made of.
    parts: SurfaceParts,
    /// The open views, by run.
    open: Mutex<BTreeMap<RunId, Open>>,
}

impl PolySurfaceHost {
    /// A host over `parts`.
    pub(crate) fn new(parts: SurfaceParts) -> Self {
        Self {
            parts,
            open: Mutex::default(),
        }
    }

    /// The open views.
    fn views(&self) -> MutexGuard<'_, BTreeMap<RunId, Open>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The window's views, for its UI.
    pub(crate) fn registry(&self) -> Arc<SurfaceRegistry> {
        Arc::clone(&self.parts.registry)
    }

    /// The runner launched `run`'s app as process `pid`: its GPU profile
    /// answers that process and its descendants.
    pub(crate) fn started(&self, run: RunId, pid: u32) {
        if let Some(open) = self.views().get(&run) {
            open.app.started(pid);
        }
    }

    /// Close every view: the window is closing.
    pub(crate) fn close_all(&self) {
        let runs: Vec<RunId> = self.views().keys().copied().collect();
        for run in runs {
            self.close(run);
        }
    }
}

impl SurfaceHost for PolySurfaceHost {
    fn open(
        &self,
        request: &SurfaceRequest,
        sink: SurfaceSink,
    ) -> Result<BTreeMap<String, String>, PortError> {
        let parts = &self.parts;
        let options = &request.options;
        let ports = convert::ports(&request.ports);
        let mut config = ViewConfig::new(FIRST_SIZE);
        config.hidden = match options.hidden {
            Hidden::Pause => pipeui_surface::Hidden::Pause,
            Hidden::Throttle | Hidden::Stop => pipeui_surface::Hidden::Throttle,
        };
        config.ports = ports.clone();
        config.max_fps = options.max_fps;
        let link = ViewLink::default();
        let backends = parts.backends.backends(&options.profile_order(), &link);
        let view = parts.hub.open(config, backends).map_err(|error| {
            let message = format!("the live view couldn't be set up: {error}");
            PortError::new(PortErrorKind::Io, message)
        })?;
        let view = Arc::new(view);
        let stopping = Arc::new(AtomicBool::new(false));
        let on_visible = {
            let (view, stopping, stop) = (Arc::clone(&view), Arc::clone(&stopping), options.hidden);
            Box::new(move |visible: bool| {
                view.post_visible(visible);
                if stop == Hidden::Stop && !visible {
                    stopping.store(true, Ordering::SeqCst);
                }
            })
        };
        let live = LiveView::new(Arc::clone(&view), on_visible).with_texture(link.texture);
        let live = Arc::new(live);
        let closed = Arc::new(AtomicBool::new(false));
        let env = convert::env(view.env());
        self.views().insert(
            request.run,
            Open {
                view: Arc::clone(&view),
                live: Arc::clone(&live),
                ports,
                closed: Arc::clone(&closed),
                app: link.app,
            },
        );
        parts.registry.insert(Arc::clone(&live));
        let timeout = options
            .connect_timeout_s
            .unwrap_or(DEFAULT_CONNECT_TIMEOUT_S);
        let forward = Forward {
            view,
            live,
            registry: Arc::clone(&parts.registry),
            sink,
            panel: request.panel.clone(),
            node: request.node.clone(),
            run: request.run,
            closed,
            stopping,
            stop: Arc::clone(&parts.stop),
            clock: Arc::clone(&parts.clock),
            deadline: Some(parts.clock.now() + Duration::from_secs(timeout)),
            timeout,
            poll: parts.poll,
            last: None,
            title: None,
        };
        let started = parts
            .spawner
            .spawn("pipeui-view-events", Box::new(move || forward.run()));
        match started {
            Ok(()) => Ok(env),
            Err(error) => {
                self.close(request.run);
                let message = format!("the live view couldn't start: {error}");
                Err(PortError::new(PortErrorKind::Io, message))
            }
        }
    }

    fn send(&self, run: RunId, port: &str, payload: &Payload) {
        let views = self.views();
        let Some(open) = views.get(&run) else {
            return;
        };
        let view = &open.view;
        let refused = match port {
            "size" => convert::size(payload).map(|size| view.post_resize(size)),
            "input" => convert::input(payload).map(|arrived| match arrived {
                Arrived::Input(input) => view.post_input(vec![input]),
                Arrived::Visible(visible) => open.live.set_visible(visible),
            }),
            name => convert::port_data(&open.ports, name, payload)
                .map(|data| view.post_port(name, data))
                .ok_or_else(|| format!("it isn't a value the app's {name} takes")),
        };
        if let Err(why) = refused {
            let run = run.0;
            tracing::debug!(run, port, %why, "a value for a live app was dropped");
        }
    }

    fn close(&self, run: RunId) {
        let Some(open) = self.views().remove(&run) else {
            return;
        };
        open.closed.store(true, Ordering::SeqCst);
        self.parts.registry.remove(open.view.surface());
        open.view.close();
    }
}

/// One view's forwarding thread.
struct Forward {
    /// The view.
    view: Arc<View>,
    /// The UI's side of it.
    live: Arc<LiveView>,
    /// The window's views.
    registry: Arc<SurfaceRegistry>,
    /// Where the engine hears about it.
    sink: SurfaceSink,
    /// Its panel.
    panel: String,
    /// Its command node.
    node: String,
    /// Its run.
    run: RunId,
    /// Whether the host closed it.
    closed: Arc<AtomicBool>,
    /// Whether it was hidden under `hidden: stop`.
    stopping: Arc<AtomicBool>,
    /// Stops the run.
    stop: StopRun,
    /// The time.
    clock: Arc<dyn Clock>,
    /// When the app must have connected by, until it has.
    deadline: Option<Instant>,
    /// The connect timeout, in seconds.
    timeout: u64,
    /// How long to wait for an event at a time.
    poll: Duration,
    /// The last descriptor the view reported.
    last: Option<Descriptor>,
    /// The title the app last gave itself, carried on its descriptors.
    title: Option<String>,
}

impl Forward {
    /// Forward until the host closes the view, or the view stops.
    fn run(mut self) {
        while !self.closed.load(Ordering::SeqCst) {
            if self.stopping.swap(false, Ordering::SeqCst) {
                (self.stop)(&self.panel, self.run);
            }
            if self.deadline.is_some_and(|at| self.clock.now() >= at) {
                self.never_connected();
            }
            let waited = Instant::now();
            match self.view.wait_event(self.poll) {
                Some(event) => self.forward(event),
                // The view's own threads stopped: nothing more will come.
                None if waited.elapsed() < self.poll => break,
                None => {}
            }
        }
    }

    /// Tell the engine about `event`.
    fn forward(&mut self, event: Event) {
        let sink = &self.sink;
        match event {
            Event::Descriptor(descriptor) => {
                if matches!(descriptor.status, Status::Live | Status::Stalled) {
                    self.deadline = None;
                }
                self.last = Some(descriptor);
                self.show(None);
            }
            Event::FrameReady(ready) => {
                self.live.frame_ready(ready);
                self.registry.wake();
            }
            Event::Emit { port, mime, data } => sink(convert::emit(port, &mime, data)),
            Event::Title(title) => {
                sink(SurfaceEvent::Title(title.clone()));
                self.title = Some(title).filter(|title| !title.is_empty());
                self.show(None);
            }
            Event::Cursor(cursor) => sink(convert::cursor(cursor)),
            Event::Log { level, text } => sink(convert::log(level, text)),
            Event::Error(problem) => sink(convert::problem(&problem)),
            Event::Ended(reason) => {
                if let Some(line) = convert::ended(reason) {
                    sink(line);
                }
            }
        }
    }

    /// The app didn't connect in time: say so on its descriptor and in the
    /// error strip, once.
    fn never_connected(&mut self) {
        self.deadline = None;
        let timeout = self.timeout;
        let message = format!(
            "the app never connected to its live view within {timeout} s: check that its client \
             reads PIPEUI_VIEW and connects with hello, or run `polywright surface-test -- \
             <its command>` to see what is missing"
        );
        self.show(Some(SurfaceProblem {
            code: "timeout".to_owned(),
            message: message.clone(),
        }));
        let error = PortError::new(PortErrorKind::NotFound, message);
        (self.sink)(SurfaceEvent::Error(error));
    }

    /// Show the last descriptor, with the app's title and `error`, once
    /// the view has reported one.
    fn show(&self, error: Option<SurfaceProblem>) {
        let Some(last) = &self.last else {
            return;
        };
        let mut descriptor = convert::descriptor(last, &self.panel, &self.node, error);
        descriptor.title = self.title.clone();
        (self.sink)(SurfaceEvent::Descriptor(descriptor));
    }
}

#[cfg(test)]
mod tests;
