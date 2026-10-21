//! A Mermaid flowchart outside a panel, such as a mermaid block in a
//! Markdown file's preview: drawn by pipeui's `graph` element through the
//! project window's [`PipeHost`], so it looks as it does in a panel. A node
//! whose `click` line links a project file offers Open from its menu, and
//! what it opens comes back to the caller. Any other element with its data
//! in its props, such as a tree, draws the same way for the gallery.

use std::path::Path;
use std::sync::{Arc, Mutex};

use eframe::egui::{Id, Ui};
use pipeui_core::open::OpenRequest;
use pipeui_egui::{ImageCache, PanelView};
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
    let kept: Kept = ui.data_mut(|data| data.get_temp_mut_or_default::<Kept>(key).clone());
    // Only this frame's drawing holds it, so it is never busy; when it is,
    // the element waits a frame rather than the window.
    let Ok(mut kept) = kept.try_lock() else {
        ui.ctx().request_repaint();
        return Vec::new();
    };
    let made = element.to_string();
    if kept.as_ref().is_none_or(|(have, _)| *have != made) {
        let compiled = pipeui_core::compile(&document(element), &catalog, &NoAssets)
            .expect("a preview's panel compiles whatever its element's data");
        *kept = Some((made, PanelView::new(&compiled)));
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
    };
    let events = view.show(ui, &mut host);
    let targets = catalog.open_targets();
    let opened = events.into_iter().filter(|event| event.port == "open");
    opened
        .filter_map(|event| OpenRequest::from_payload(&event.signal, targets).ok())
        .collect()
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

#[cfg(test)]
mod tests;
