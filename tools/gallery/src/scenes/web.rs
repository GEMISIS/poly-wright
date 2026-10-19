//! Web views and 3D models in a panel, as the gallery draws them: there is
//! no webview here, so each is its placeholder card, and the panel carries
//! its quiet "Web panel" tag.

use super::common::{self, Startup};
use super::{Launch, Scene};
use crate::fixtures;
use crate::stage::Stage;

/// The web scenes.
pub fn scenes() -> Vec<Scene> {
    vec![Scene::app(
        "components-web",
        Launch::Project,
        components_web,
    )]
}

/// A panel with a document, a 3D model and a web view side by side.
const PARTS: &str = r##"{"components": [
  {"id": "root", "component": "Column", "children": ["intro", "views", "notes"]},
  {"id": "intro", "component": "Text", "variant": "caption",
   "text": "The desk lamp's parts, and the routes it ships on."},
  {"id": "views", "component": "Row", "children": ["model", "routes"]},
  {"id": "model", "component": "Model3D", "file": "models/lamp.glb", "aspect": "4:3"},
  {"id": "routes", "component": "WebView", "src": ".polywright/panels/parts/routes.html",
   "note": "There's no native route map yet, so this panel draws the routes as SVG.",
   "aspect": "4:3", "capabilities": {"files": ["data/routes.json"]}},
  {"id": "notes", "component": "Card", "child": "notes-text"},
  {"id": "notes-text", "component": "Markdown",
   "text": "**Lamp v2.** The arm and the shade are new; the base is the same as v1."}
 ]}"##;

/// Northstar with the Parts panel first, open.
fn components_web(stage: &mut Stage) {
    let mut workspace = fixtures::workspace();
    workspace.views[0] = fixtures::view(
        "parts",
        "Parts",
        "The lamp in 3D, and how it ships.",
        PARTS,
        true,
    );
    common::answer(
        stage,
        Startup {
            workspace,
            ..Startup::default()
        },
    );
    stage.click("Close the Project Agent");
    stage.click("Parts");
}
