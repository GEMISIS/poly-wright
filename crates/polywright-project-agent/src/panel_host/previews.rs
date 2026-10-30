//! Live previews (`view.preview_frame` with `ctl.run`): the running product
//! rendered into its panel through pipeui-surface's app view protocol.
//!
//! A preview never starts on its own. The user's press runs the command
//! item behind the project's approvals ([`super::runs`]), and only then is
//! a view opened: its private folder, socket and token, whose variables
//! (`PIPEUI_VIEW`, `PIPEUI_VIEW_TOKEN`, `PIPEUI_VIEW_SIZE`) the app is
//! launched with. The view goes into the project's [`SurfaceRegistry`],
//! which the window shares ([`PanelEvent::Surfaces`]) and draws its frames
//! from; [`PanelEvent::Preview`] tells the panel which surface is its.
//! When the run ends, the view closes.
//!
//! Frames come by the `file` profile only: the hub copies each frame's
//! damage onto the view's board, and a forwarding thread hands it to the
//! window and wakes it. Nothing here blocks the UI.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use pipeui_surface::{Event as ViewEvent, Hub, LiveView, Size, SurfaceRegistry, View, ViewConfig};
use polywright_core::worker::{Event, PanelEvent, PreviewSurfaces};

use super::lock;
use crate::service::Service;

/// The size a preview offers before the app says its own.
pub(crate) const FIRST_SIZE: Size = Size {
    width: 1280,
    height: 720,
    scale: 1.0,
};

/// How long a forwarding thread waits for an event before it looks
/// whether its preview closed.
pub(crate) const POLL: Duration = Duration::from_millis(50);

/// One open preview.
struct Open {
    /// The view.
    view: Arc<View>,
    /// Whether it closed.
    closed: Arc<AtomicBool>,
    /// The window's views it is one of.
    registry: Arc<SurfaceRegistry>,
    /// Its panel.
    panel: String,
    /// What it shows, as its panel named it.
    source: String,
}

/// The project's live previews.
pub(crate) struct Previews {
    /// Opens the views.
    hub: Mutex<Hub>,
    /// The window's views, once the first preview opened.
    registry: OnceLock<Arc<SurfaceRegistry>>,
    /// The open previews, by run.
    open: Mutex<BTreeMap<u64, Open>>,
}

impl Open {
    /// Close it: its forwarding stops, the window lets it go, and its app
    /// is told `bye`.
    fn shut(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.registry.remove(self.view.surface());
        self.view.close();
    }
}

impl std::fmt::Debug for Previews {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let open: Vec<u64> = lock(&self.open).keys().copied().collect();
        f.debug_struct("Previews").field("open", &open).finish()
    }
}

impl Default for Previews {
    fn default() -> Self {
        Self::new(Hub::new(
            pipeui_surface::HubConfig::default(),
            pipeui_surface::Seams::default(),
        ))
    }
}

impl Previews {
    /// No previews, opened by `hub`.
    pub(crate) fn new(hub: Hub) -> Self {
        Self {
            hub: Mutex::new(hub),
            registry: OnceLock::new(),
            open: Mutex::default(),
        }
    }

    /// Open views from `hub` from now on (tests: a temporary folder).
    #[cfg(test)]
    pub(crate) fn set_hub(&self, hub: Hub) {
        *lock(&self.hub) = hub;
    }

    /// The surface id of `run`'s preview, while it is open.
    #[cfg(test)]
    pub(crate) fn surface(&self, run: u64) -> Option<String> {
        lock(&self.open)
            .get(&run)
            .map(|open| open.view.surface().to_owned())
    }

    /// Close every preview: the project is closing.
    pub(crate) fn close_all(&self) {
        for open in std::mem::take(&mut *lock(&self.open)).into_values() {
            open.shut();
        }
    }
}

impl Service {
    /// The project's previews' registry, made (and sent to the window)
    /// with the first.
    fn preview_registry(&self) -> Arc<SurfaceRegistry> {
        let previews = &self.panels.previews;
        let mut made = false;
        let registry = previews.registry.get_or_init(|| {
            made = true;
            let events = self.events.clone();
            Arc::new(SurfaceRegistry::new(Arc::new(move || events.wake())))
        });
        if made {
            let shared = PreviewSurfaces(Arc::clone(registry));
            self.emit(Event::Panel(PanelEvent::Surfaces(shared)));
        }
        Arc::clone(registry)
    }

    /// Open a preview of `source` on the panel `panel` for `run`, about to
    /// start: the variables its app is launched with, or why it couldn't
    /// be set up.
    pub(crate) fn open_preview(
        &self,
        panel: &str,
        source: &str,
        run: u64,
    ) -> Result<Vec<(String, String)>, String> {
        let registry = self.preview_registry();
        let hub = lock(&self.panels.previews.hub).clone();
        let view = hub
            .open(ViewConfig::new(FIRST_SIZE), Vec::new())
            .map_err(|error| format!("The live preview couldn't be set up: {error}."))?;
        let view = Arc::new(view);
        // The window draws a preview only while its panel shows; it never
        // says when it hides, so the app's pacing is all there is.
        let live = Arc::new(LiveView::new(
            Arc::clone(&view),
            Box::new(std::mem::drop::<bool>),
        ));
        registry.insert(Arc::clone(&live));
        let closed = Arc::new(AtomicBool::new(false));
        let env = view.env().to_vec();
        let surface = view.surface().to_owned();
        lock(&self.panels.previews.open).insert(
            run,
            Open {
                view: Arc::clone(&view),
                closed: Arc::clone(&closed),
                registry: Arc::clone(&registry),
                panel: panel.to_owned(),
                source: source.to_owned(),
            },
        );
        self.panels.jobs.run("showing a live preview", move || {
            forward(&view, &live, &registry, &closed);
        });
        self.emit(Event::Panel(PanelEvent::Preview {
            panel: panel.to_owned(),
            run,
            source: source.to_owned(),
            surface: Some(surface),
        }));
        Ok(env)
    }

    /// `run` ended: close its preview, if it had one.
    pub(crate) fn close_preview(&self, run: u64) {
        let Some(open) = lock(&self.panels.previews.open).remove(&run) else {
            return;
        };
        open.shut();
        self.emit(Event::Panel(PanelEvent::Preview {
            panel: open.panel,
            run,
            source: open.source,
            surface: None,
        }));
    }
}

/// Hand `view`'s frames to the window (`live`, then a wake of `registry`)
/// until it is `closed` or its own threads stopped.
fn forward(view: &View, live: &LiveView, registry: &SurfaceRegistry, closed: &AtomicBool) {
    while !closed.load(Ordering::SeqCst) {
        let waited = Instant::now();
        match view.wait_event(POLL) {
            Some(ViewEvent::FrameReady(ready)) => {
                live.frame_ready(ready);
                registry.wake();
            }
            // An app that went away may come back while its run goes; the
            // run's end closes the preview.
            Some(other) => tracing::trace!(?other, "a live preview said something"),
            // Its threads stopped: nothing more will come.
            None if waited.elapsed() < POLL => return,
            None => {}
        }
    }
}

#[cfg(test)]
mod tests;
