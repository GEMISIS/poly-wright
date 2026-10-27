//! pipeui panels: one [`Driver`] per open project, running every pipeui
//! panel's engine (accepted panels live, proposals in preview) on the host
//! ports PolyWright implements here:
//!
//! - files ([`ports::PolyFs`]) behind the runtime [`ports::Fence`];
//! - change notifications ([`watch::Hub`]), which also reload panels whose
//!   files change and tell web surfaces which project files changed;
//! - commands ([`runner::PolyRunner`]) under the project's autonomy rules,
//!   each run an activity; "Always allow" in [`approvals`];
//! - state ([`state::PolyState`]), written once changes settle;
//! - the project's items ([`items::PolyItems`]) as `items` sources and
//!   item sinks, and `dispatch` sinks that start the project's agents on
//!   them ([`Service::dispatch_items`]);
//! - transforms, through the runner [`crate::ServiceParts::transforms`]
//!   brings;
//! - live app views ([`surfaces::PolySurfaceHost`]) over one
//!   pipeui-surface hub, their frames and fast path in the window's
//!   [`pipeui_surface::SurfaceRegistry`], which the UI is sent once
//!   ([`Event::PipeSurfaces`]).
//!
//! The driver starts with the workspace ([`polywright_core::Command::LoadWorkspace`])
//! or the first [`PipeCommand`], and stops when the service closes. Every
//! time the workspace changes (an accepted or removed panel, a panel file
//! edited by hand or landed by a task) the panels are synced on the
//! blocking pool and the UI gets [`Event::PipePanels`] when the list
//! changed.

mod agent_sink;
mod approvals;
mod assets;
mod dispatch;
mod image;
mod items;
mod jobs;
mod panels;
mod ports;
mod runner;
mod state;
mod status;
mod surfaces;
mod watch;
mod web_files;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

use pipeui_core::diag::Code;
use pipeui_core::doc::AgentMode;
use pipeui_core::driver::{Driver, DriverEvent, DriverSink, Ports};
use pipeui_core::engine::RunId;
use pipeui_core::host::{ApprovalAnswer, TransformRunner};
use pipeui_core::payload::Payload;
use pipeui_core::std_ports::SystemClock;
use polywright_core::decision::AutonomyLevel;
use polywright_core::worker::{
    Event, NoticeLevel, PipeCommand, PipeSurfaces, PipeVerdict, Subject,
};
use polywright_core::{ActivityId, ActivityKind, ActivityOutcome};

use crate::policy::EffectivePreferences;
use crate::service::{Service, Target};
use approvals::Approvals;
use assets::PanelAssets;
pub(crate) use items::PanelDispatch;
use items::{ItemHost, PolyItems};
pub(crate) use items::{nothing_picked, part_content, part_status};
pub(crate) use jobs::Jobs;
use panels::{Known, Step};
use polywright_core::pipe_status::AgentStatus;
use polywright_core::store::ItemStore;
use ports::{BlockingSpawner, Fence, PolyFs};
use runner::{PolyRunner, RunHost, RunNodes};
use state::{Debounced, PolyState};
pub(crate) use status::{Dispatched, status_outputs};
use status::{Going, StatusHub};
use surfaces::gpu::GpuBackends;
pub use surfaces::gpu::{LiveGpu, Textures};
use surfaces::{Backends, FileOnly, POLL, PolySurfaceHost, StopRun, SurfaceParts};
use watch::{Hub, Seen};
use web_files::WebFiles;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// While the panels' sync loop runs. Dropped as a panic unwinds out of
/// it, it marks the loop as no longer running, so the next ask for a sync
/// starts a new one; a loop that ends as it should marks that itself, under
/// the same lock that saw nothing more wanted.
struct Syncing<'a>(&'a Mutex<Dirty>);

impl Drop for Syncing<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            lock(self.0).running = false;
        }
    }
}

/// Syncs asked for and not yet done.
#[derive(Debug, Default)]
struct Dirty {
    /// Whether a sync is wanted.
    wanted: bool,
    /// Panels whose folders changed since the last sync.
    touched: BTreeSet<String>,
    /// Whether a sync job is running (it takes what is wanted).
    running: bool,
}

/// The project's pipeui driver and everything its ports share.
pub(crate) struct Pipeui {
    /// Third-party transforms (JS and wasm).
    pub(crate) transforms: Arc<dyn TransformRunner>,
    /// What the running panels may read and write.
    fence: Arc<Fence>,
    /// The panels' assets.
    assets: Arc<PanelAssets>,
    /// State writes waiting for changes to settle.
    pub(crate) writes: Arc<Debounced>,
    /// The panels' persistent state.
    state: Arc<PolyState>,
    /// What the user always allowed.
    approvals: Arc<Approvals>,
    /// Which node each run is.
    nodes: Arc<RunNodes>,
    /// The driver, once started.
    driver: Mutex<Option<Driver>>,
    /// The project's watch, once started.
    hub: Mutex<Option<Arc<Hub>>>,
    /// The project's live app views, once started.
    surfaces: Mutex<Option<Arc<PolySurfaceHost>>>,
    /// The panels as the driver last saw them.
    known: Mutex<BTreeMap<String, Known>>,
    /// The panels the UI was last sent.
    sent: Mutex<Option<Vec<polywright_core::worker::PipePanel>>>,
    /// What the running panels' web surfaces watch, so only the changed
    /// files that matter to them reach the UI.
    web: Mutex<WebFiles>,
    /// The service, once the driver started.
    service: OnceLock<Weak<Service>>,
    /// Syncs asked for.
    dirty: Mutex<Dirty>,
    /// Whether the driver has stopped for good.
    stopped: AtomicBool,
    /// How often the watch polls, when it polls rather than hearing from
    /// the OS (tests poll).
    pub(crate) poll: Mutex<Option<std::time::Duration>>,
    /// Where jobs run.
    pub(crate) jobs: Jobs,
    /// The window's GPU, for live views' GPU profiles.
    pub(crate) live_gpu: Option<LiveGpu>,
    /// The live `agent_status` sources.
    pub(crate) statuses: Arc<StatusHub>,
    /// The runs panels' dispatches started, for the busy guard.
    pub(crate) going: Going,
}

impl Pipeui {
    /// pipeui for the project at `root`, with `transforms`, its jobs run by
    /// `jobs`.
    pub(crate) fn new(root: &Path, transforms: Arc<dyn TransformRunner>, jobs: Jobs) -> Self {
        let writes = Arc::new(Debounced::new(jobs.clone()));
        Self {
            transforms,
            fence: Arc::default(),
            assets: Arc::new(PanelAssets::new(root)),
            state: Arc::new(PolyState::new(root, Arc::clone(&writes))),
            writes,
            approvals: Arc::new(Approvals::new(root)),
            nodes: Arc::default(),
            driver: Mutex::new(None),
            hub: Mutex::new(None),
            surfaces: Mutex::new(None),
            known: Mutex::default(),
            sent: Mutex::new(None),
            web: Mutex::default(),
            service: OnceLock::new(),
            dirty: Mutex::default(),
            stopped: AtomicBool::new(false),
            poll: Mutex::new(None),
            jobs,
            live_gpu: None,
            statuses: Arc::default(),
            going: Going::default(),
        }
    }

    /// Run `f` on the driver, if it is running.
    fn with_driver(&self, f: impl FnOnce(&Driver)) {
        if let Some(driver) = lock(&self.driver).as_ref() {
            f(driver);
        }
    }
}

/// Run `f` with the service `weak` names, while it is alive.
fn with_service(weak: &Weak<Service>, f: impl FnOnce(Arc<Service>)) {
    if let Some(service) = weak.upgrade() {
        f(service);
    }
}

/// Where the driver's events go: to the service, while it is alive.
fn driver_sink(weak: Weak<Service>) -> DriverSink {
    Arc::new(move |event| with_service(&weak, |service| service.pipe_event(event)))
}

/// The service, as a command runner sees it.
struct ServiceHost(Weak<Service>);

impl RunHost for ServiceHost {
    fn preferences(&self) -> EffectivePreferences {
        let mut preferences = EffectivePreferences {
            // With no service there is no one to ask, so nothing runs.
            autonomy: AutonomyLevel::GuideMe,
            categories: BTreeMap::new(),
        };
        with_service(&self.0, |service| preferences = service.preferences());
        preferences
    }

    fn started(&self, label: String, panel: &str, run: RunId) -> Option<ActivityId> {
        let mut started = None;
        with_service(&self.0, |service| {
            let id = service.announce(label, ActivityKind::Background, true);
            let target = Target::Pipe(panel.to_owned(), run);
            service.state().targets.insert(id, target);
            started = Some(id);
        });
        started
    }

    fn finished(&self, activity: ActivityId, outcome: ActivityOutcome) {
        with_service(&self.0, |service| {
            service.state().targets.remove(&activity);
            service.emit(Event::ActivityFinished {
                id: activity,
                outcome,
            });
        });
    }
}

impl ItemHost for ServiceHost {
    fn dispatch(&self, panel: &str, dispatch: PanelDispatch) -> Result<Dispatched, String> {
        let mut started = Err("PolyWright is closing this project.".to_owned());
        with_service(&self.0, |service| {
            started = service.dispatch_once(panel, dispatch);
        });
        started
    }

    fn agent_status(&self, agent: &str) -> AgentStatus {
        let mut status = AgentStatus::missing(agent);
        with_service(&self.0, |service| status = service.agent_status(agent));
        status
    }
}

impl Service {
    /// Start the project's driver and watch, once, and sync its panels.
    pub(crate) fn start_pipeui(self: &Arc<Self>) {
        let pipeui = &self.pipeui;
        let weak = Arc::downgrade(self);
        if pipeui.stopped.load(Ordering::SeqCst) || pipeui.service.set(weak.clone()).is_err() {
            return;
        }
        let root = &self.project.root;
        let seen = weak.clone();
        let on_seen = Arc::new(move |what: Seen| {
            with_service(&seen, |service| service.pipe_files_seen(what));
        });
        let poll = *lock(&pipeui.poll);
        let hub = Hub::start(root, on_seen, poll);
        let surfaces = Arc::new(self.surface_host(&weak));
        *lock(&pipeui.surfaces) = Some(Arc::clone(&surfaces));
        let launched = Arc::clone(&surfaces);
        let runner = PolyRunner {
            root: root.clone(),
            jobs: pipeui.jobs.clone(),
            host: Arc::new(ServiceHost(weak.clone())),
            approvals: Arc::clone(&pipeui.approvals),
            nodes: Arc::clone(&pipeui.nodes),
            launched: Arc::new(move |run, pid| launched.started(run, pid)),
        };
        let items = PolyItems {
            root: root.clone(),
            store: Arc::clone(&self.store) as Arc<dyn ItemStore>,
            watcher: hub.watcher(),
            jobs: pipeui.jobs.clone(),
            host: Arc::new(ServiceHost(weak.clone())),
            statuses: Arc::clone(&pipeui.statuses),
            targets: Mutex::default(),
            subjects: Mutex::default(),
        };
        let ports = Ports {
            fs: Arc::new(PolyFs::new(root, Arc::clone(&pipeui.fence))),
            watcher: Arc::new(hub.watcher()),
            runner: Arc::new(runner),
            state: pipeui.state.clone(),
            clock: Arc::new(SystemClock::new()),
            transforms: Arc::clone(&pipeui.transforms),
            spawner: Arc::new(BlockingSpawner {
                jobs: pipeui.jobs.clone(),
            }),
            assets: pipeui.assets.clone(),
            surfaces: surfaces.clone(),
            host: Arc::new(items),
        };
        *lock(&pipeui.hub) = Some(hub);
        *lock(&pipeui.driver) = Some(Driver::start(ports, driver_sink(weak)));
        let registry = surfaces.registry();
        self.emit(Event::PipeSurfaces(PipeSurfaces(registry)));
        self.pipe_sync(BTreeSet::new());
    }

    /// The project's live app views: one hub in the per-user temp folder,
    /// the platform's GPU profile when the window shares its GPU and the
    /// `file` profile always, waking the window for each frame and stopping
    /// a run through the driver.
    fn surface_host(&self, weak: &Weak<Service>) -> PolySurfaceHost {
        let events = self.events.clone();
        let registry = Arc::new(pipeui_surface::SurfaceRegistry::new(Arc::new(move || {
            events.wake();
        })));
        let backends: Arc<dyn Backends> = match &self.pipeui.live_gpu {
            Some(live) => Arc::new(GpuBackends::new(live.clone())),
            None => Arc::new(FileOnly),
        };
        let config = pipeui_surface::HubConfig {
            profiles: backends.profiles(),
            ..pipeui_surface::HubConfig::default()
        };
        let stopper = weak.clone();
        let stop: StopRun = Arc::new(move |panel, run| {
            with_service(&stopper, |service| service.pipe_cancel(panel, run));
        });
        PolySurfaceHost::new(SurfaceParts {
            hub: pipeui_surface::Hub::new(config, pipeui_surface::Seams::default()),
            registry,
            backends,
            stop,
            clock: Arc::new(pipeui_surface::SystemClock),
            spawner: Arc::new(pipeui_surface::ThreadSpawner),
            poll: POLL,
        })
    }

    /// Stop the driver (every engine, every run) and the watch, and write
    /// the state still waiting. Once stopped, it doesn't start again.
    pub(crate) fn stop_pipeui(&self) {
        let pipeui = &self.pipeui;
        pipeui.stopped.store(true, Ordering::SeqCst);
        if let Some(hub) = lock(&pipeui.hub).take() {
            hub.stop();
        }
        let driver = lock(&pipeui.driver).take();
        if let Some(driver) = driver {
            // The driver's thread only stops engines once told; it never
            // waits on the service.
            let _ = driver.shutdown().join();
        }
        if let Some(surfaces) = lock(&pipeui.surfaces).take() {
            surfaces.close_all();
        }
        pipeui.writes.flush();
    }

    /// Note what the UI is told that pipeui must know: a changed workspace
    /// may add, change or remove panels.
    pub(crate) fn pipe_observe(&self, event: &Event) {
        self.status_observe(event);
        if matches!(event, Event::Workspace(_)) {
            self.pipe_sync(BTreeSet::new());
        }
    }

    /// Ask for a sync of the panels, `touched` among them reloaded whatever
    /// their documents; one runs at a time, and asks that come while it
    /// runs are taken by it.
    pub(crate) fn pipe_sync(&self, touched: BTreeSet<String>) {
        let Some(weak) = self.pipeui.service.get().cloned() else {
            return;
        };
        {
            let mut dirty = lock(&self.pipeui.dirty);
            dirty.wanted = true;
            dirty.touched.extend(touched);
            if std::mem::replace(&mut dirty.running, true) {
                return;
            }
        }
        self.pipeui.jobs.run("syncing the panels", move || {
            with_service(&weak, |service| service.pipe_sync_loop());
        });
    }

    /// Sync until no more are wanted. A bug in a sync ends the loop, and
    /// `Syncing` marks it as no longer running, so the next ask starts one.
    fn pipe_sync_loop(&self) {
        let _syncing = Syncing(&self.pipeui.dirty);
        loop {
            let touched = {
                let mut dirty = lock(&self.pipeui.dirty);
                if !dirty.wanted {
                    dirty.running = false;
                    return;
                }
                dirty.wanted = false;
                std::mem::take(&mut dirty.touched)
            };
            self.pipe_sync_once(&touched);
        }
    }

    /// One sync: the workspace as it is saved, compiled and applied.
    fn pipe_sync_once(&self, touched: &BTreeSet<String>) {
        let workspace = match self.store.load_workspace() {
            Ok(workspace) => workspace,
            Err(error) => {
                tracing::debug!(%error, "pipeui could not read the workspace");
                return;
            }
        };
        let pipeui = &self.pipeui;
        let state = Arc::clone(&pipeui.state);
        let ui = move |panel: &str| state.load_ui(panel);
        let synced = {
            let mut known = lock(&pipeui.known);
            panels::sync(&mut known, &workspace, touched, &pipeui.assets, &ui)
        };
        pipeui.fence.set(synced.declared);
        *lock(&pipeui.web) = synced.web;
        pipeui.with_driver(|driver| {
            for step in synced.steps {
                match step {
                    Step::Open(id, compiled, mode) => driver.open(&id, (*compiled).clone(), mode),
                    Step::Reload(id, compiled) => driver.reload(&id, (*compiled).clone()),
                    Step::Close(id) => driver.close(&id),
                }
            }
        });
        let mut sent = lock(&pipeui.sent);
        if sent.as_ref() != Some(&synced.panels) {
            *sent = Some(synced.panels.clone());
            self.emit(Event::PipePanels(synced.panels));
        }
    }

    /// What the watch saw: project files for live reload (only those the
    /// running panels' web surfaces serve or declare, and pictures), and
    /// panels to reload.
    fn pipe_files_seen(&self, seen: Seen) {
        let paths = lock(&self.pipeui.web).filter(seen.files);
        if !paths.is_empty() {
            self.emit(Event::PipeFilesChanged { paths });
        }
        if seen.workspace || !seen.panels.is_empty() {
            self.pipe_sync(seen.panels);
        }
    }

    /// Handle a [`PipeCommand`] from a panel on screen.
    pub(crate) fn pipe(self: &Arc<Self>, command: PipeCommand) {
        self.start_pipeui();
        let pipeui = &self.pipeui;
        match command {
            PipeCommand::Element { panel, event } => {
                pipeui.with_driver(|driver| driver.element(&panel, event));
            }
            PipeCommand::Visible { panel, visible } => {
                pipeui.with_driver(|driver| driver.visible(&panel, visible));
            }
            PipeCommand::Approve {
                panel,
                run,
                verdict,
            } => {
                let answer = match verdict {
                    PipeVerdict::Once => ApprovalAnswer::RunOnce,
                    PipeVerdict::Always => ApprovalAnswer::AlwaysAllow,
                    PipeVerdict::Deny => {
                        pipeui.nodes.forget(run);
                        ApprovalAnswer::Deny
                    }
                };
                pipeui.with_driver(|driver| driver.approve(&panel, run, answer));
            }
            PipeCommand::Cancel { panel, run } => self.pipe_cancel(&panel, run),
            PipeCommand::AskFix {
                panel,
                node,
                diagnostic,
            } => {
                let title = self.pipe_title(&panel);
                let text = format!(
                    "The \"{title}\" panel ({panel}) has a problem at its node \"{node}\": \
                     {diagnostic}. Please fix the panel."
                );
                self.pipe_to_agent(&panel, text);
            }
            PipeCommand::SaveUiState { panel, state } => pipeui.state.save_ui(&panel, &state),
            PipeCommand::DecodeImage { panel, key, source } => {
                let root = self.project.root.clone();
                self.spawn(Box::new(move |service| {
                    let image = image::decode(&root, &source);
                    service.emit(Event::PipeImage { panel, key, image });
                }));
            }
        }
    }

    /// Cancel the run `run` of the panel `panel`: its command node's
    /// current run, while it is known.
    pub(crate) fn pipe_cancel(&self, panel: &str, run: RunId) {
        match self.pipeui.nodes.node(panel, run) {
            Some(node) => self
                .pipeui
                .with_driver(|driver| driver.cancel(panel, &node)),
            None => {
                let run = run.0;
                tracing::debug!(%panel, run, "cancel ignored: the run is not known");
            }
        }
    }

    /// The title of the panel `panel`, or its id when it isn't known.
    fn pipe_title(&self, panel: &str) -> String {
        lock(&self.pipeui.sent)
            .iter()
            .flatten()
            .find(|known| known.id == panel)
            .map_or_else(|| panel.to_owned(), |known| known.title.clone())
    }

    /// Send `text` from the panel `panel` to the Project Agent, in the open
    /// conversation; refused when none is open.
    fn pipe_to_agent(self: &Arc<Self>, panel: &str, text: String) {
        let current = self.state().current.clone();
        match current {
            Some(id) => self.send_message(&id, text, Some(panel.to_owned()), None),
            None => self.refuse_with(
                NoticeLevel::Warning,
                Subject::View(panel.to_owned()),
                "Open a conversation before using a panel that talks to the Project Agent."
                    .to_owned(),
            ),
        }
    }

    /// What the driver reported: to the UI, and an `agent` sink's message
    /// to the Project Agent. A `notify` sink's message goes to the UI only
    /// as the driver's event, which the UI shows once. What a panel tried
    /// to start on its own, and the engine stopped, is logged too.
    fn pipe_event(self: &Arc<Self>, event: DriverEvent) {
        match &event {
            DriverEvent::Agent {
                panel,
                node,
                mode,
                message,
            } => self.sink_to_agent(panel, node, message, *mode),
            DriverEvent::Diagnostics { panel, report } => {
                let stopped = report.errors.iter();
                for stopped in stopped.filter(|error| error.code == Code::NotByUser) {
                    tracing::warn!(%panel, at = %stopped.pointer, "{}", stopped.message);
                }
            }
            _ => {}
        }
        self.emit(Event::Pipe(event));
    }

    /// Send the `agent` sink `node`'s `message` from the panel `panel` to
    /// the Project Agent, framed by what it asks (`mode`).
    fn sink_to_agent(
        self: &Arc<Self>,
        panel: &str,
        node: &str,
        message: &Payload,
        mode: AgentMode,
    ) {
        let title = self.pipe_title(panel);
        let body = match message.as_text() {
            Ok(text) => text.to_owned(),
            Err(_) => format!("({} bytes of {})", message.len(), message.mime),
        };
        let text = agent_sink::sink_text(mode, &title, panel, node, &body);
        self.pipe_to_agent(panel, text);
    }
}

#[cfg(test)]
mod tests;
