//! A Mermaid flowchart outside a panel, such as a mermaid block in a
//! Markdown file's preview: drawn by pipeui's `graph` element through the
//! project window's [`PipeHost`], so it looks as it does in a panel. A node
//! whose `click` line links a project file offers Open from its menu, and
//! what it opens comes back to the caller. Any other element with its data
//! in its props, such as a tree, draws the same way for the gallery, and so
//! does a live app view fed a descriptor and frames.

use std::path::Path;
use std::sync::{Arc, Mutex};

use eframe::egui::{Id, Ui};
use pipeui_core::engine::{ElementEvent, Update};
use pipeui_core::open::OpenRequest;
use pipeui_core::payload::{Payload, Signal};
use pipeui_core::wellknown::SURFACE;
use pipeui_egui::{FrameHost, ImageCache, PanelView};
use serde_json::{Value, json};

use crate::screens::project::pipe::host::{self, PipeHost, Place};
use crate::widgets::PipeControls;

/// A panel reads no assets of its own.
struct NoAssets;

impl pipeui_core::host::AssetReader for NoAssets {
    fn read(
        &self,
        _panel: &str,
        _path: &str,
    ) -> Result<Option<Arc<[u8]>>, pipeui_core::host::PortError> {
        Ok(None)
    }
}

/// The one-element panel that draws `element`, its `open` piped to an
/// `open` sink.
fn document(element: &Value) -> Value {
    let mut element = element.clone();
    element["id"] = json!("shown");
    json!({
        "pipeui": 1, "id": "preview", "title": "Preview",
        "ui": element,
        "sinks": {"go": {"kind": "open"}},
        "pipes": [{"from": "shown.open", "to": "go.open"}]
    })
}

/// What a graph keeps between frames: the element it was made from, as
/// JSON text, and its view.
type Kept = Arc<Mutex<Option<(String, PanelView)>>>;

/// Draw the Mermaid `source`, keeping its view under `key`, with paths
/// under `root`. Returns what the user asked to open this frame.
pub(crate) fn show(ui: &mut Ui, key: Id, source: &str, root: &Path) -> Vec<OpenRequest> {
    let graph = json!({"kind": "graph", "source": source, "fit": true});
    show_element(ui, key, &graph, root)
}

/// Draw the pipeui `element` (one whose `open` the panel pipes to an open
/// sink, such as a graph or a tree), keeping its view under `key`, with
/// paths under `root`. Returns what the user asked to open this frame.
/// Panics when `element` doesn't compile.
fn show_element(ui: &mut Ui, key: Id, element: &Value, root: &Path) -> Vec<OpenRequest> {
    let catalog = polywright_core::pipe_catalog::catalog();
    let events = show_panel(ui, key, &document(element), root, None, None);
    let targets = catalog.open_targets();
    let opened = events.into_iter().filter(|event| event.port == "open");
    opened
        .filter_map(|event| OpenRequest::from_payload(&event.signal, targets).ok())
        .collect()
}

/// Draw the one-element panel `doc` (its element `shown`), keeping its view
/// under `key`, with paths under `root`, `src` on `shown.src` and live app
/// views' frames from `frames`. Returns what it emitted this frame. Panics
/// when `doc` doesn't compile.
fn show_panel(
    ui: &mut Ui,
    key: Id,
    doc: &Value,
    root: &Path,
    src: Option<&Value>,
    frames: Option<&mut dyn FrameHost>,
) -> Vec<ElementEvent> {
    let catalog = polywright_core::pipe_catalog::catalog();
    let kept: Kept = ui.data_mut(|data| data.get_temp_mut_or_default::<Kept>(key).clone());
    // Only this frame's drawing holds it, so it is never busy; when it is,
    // the element waits a frame rather than the window.
    let Ok(mut kept) = kept.try_lock() else {
        ui.ctx().request_repaint();
        return Vec::new();
    };
    let made = format!("{doc}{src:?}");
    if kept.as_ref().is_none_or(|(have, _)| *have != made) {
        let compiled = pipeui_core::compile(doc, &catalog, &NoAssets)
            .expect("a preview's panel compiles whatever its element's data");
        let mut view = PanelView::new(&compiled);
        if let Some(src) = src {
            let mime = pipeui_egui::decode::mime(SURFACE);
            let signal = Signal::Value(Payload::json_as(mime, src));
            let (node, port) = ("shown".to_owned(), "src".to_owned());
            view.apply(vec![Update::Port { node, port, signal }]);
        }
        *kept = Some((made, view));
    }
    let (_, view) = kept.as_mut().expect("made above");
    let mut images = ImageCache::new();
    let mut host = PipeHost {
        place: Place {
            panel: "preview",
            folder: "",
            root,
            allowed: &[],
            catalog: &catalog,
        },
        images: &mut images,
        approvals: &[],
        answering: &[],
        controls: PipeControls,
        theme: host::theme(ui.ctx()),
        commands: Vec::new(),
        asked_fix: false,
        frames: frames.map(|frames| frames as &mut dyn FrameHost),
    };
    view.show(ui, &mut host)
}

/// Draw the Mermaid `source` as the app does, for the gallery.
pub fn preview(ui: &mut Ui, source: &str) {
    let key = Id::unique(("polywright-graph-preview", source));
    show(ui, key, source, Path::new(""));
}

/// Draw the pipeui `element`, its data in its props (a tree's `source`),
/// as a panel does, for the gallery. Panics when it doesn't compile.
pub fn element_preview(ui: &mut Ui, element: &Value) {
    let key = Id::unique(("polywright-element-preview", element.to_string()));
    show_element(ui, key, element, Path::new(""));
}

/// Draw the `live_view` `element` showing the live view `src` (a surface
/// descriptor) with frames from `frames`, as a panel does, for the
/// gallery. Panics when it doesn't compile.
pub fn live_view_preview(ui: &mut Ui, element: &Value, src: &Value, frames: &mut dyn FrameHost) {
    let mut element = element.clone();
    element["id"] = json!("shown");
    let doc = json!({"pipeui": 1, "id": "preview", "title": "Preview", "ui": element});
    let key = Id::unique(("polywright-live-view-preview", doc.to_string()));
    show_panel(ui, key, &doc, Path::new(""), Some(src), Some(frames));
}

#[cfg(test)]
mod tests;
