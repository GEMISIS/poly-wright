//! A generated panel's visualizations: badges, progress, line and bar
//! charts, a document with a diagram, and a table behind tabs; and the
//! architecture and roadmap recipes filled from sample files.

use std::collections::BTreeMap;

use eframe::egui;
use egui_kittest::kittest::Queryable;
use polywright_core::workspace::WorkspaceManifest;
use serde_json::Value;

use super::common::{self, Startup};
use super::{Launch, Scene};
use crate::fixtures;
use crate::stage::Stage;

/// The visualization scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("components-viz", Launch::Project, components_viz),
        Scene::app("components-viz-doc", Launch::Project, components_viz_doc),
        Scene::app(
            "components-viz-table",
            Launch::Project,
            components_viz_table,
        ),
        Scene::app("recipe-architecture", Launch::Project, recipe_architecture),
        Scene::app("recipe-roadmap", Launch::Project, recipe_roadmap),
    ]
}

/// What the architecture recipe's file holds in the scenes.
const ARCHITECTURE_MD: &str = "# How Northstar fits together\n\nNorthstar is a desktop app for \
    planning with a team. Every edit lands in a **local store** first, so the app works \
    offline; the *sync relay* forwards changes between teammates.\n\n```mermaid\nflowchart LR\n  \
    client[Desktop client<br/>Tauri + TypeScript] -->|edits| store[(Local store<br/>SQLite)]\n  \
    store -->|changes| relay[Sync relay<br/>Rust]\n  click client \"src/\"\n  click store \
    \"src-tauri/src/store.rs\"\n```\n\n## Desktop client\n\nPlans, boards and the quick-add bar, \
    in `src/`.\n\n## Local store\n\nA CRDT log in SQLite, in `src-tauri/src/store.rs`. Conflicts \
    resolve per field, newest edit first.\n\n## Sync relay\n\nForwards changes over a WebSocket; \
    it keeps nothing.";

/// What the roadmap recipe's file holds in the scenes.
const ROADMAP_JSON: &str = r#"{"status": "On track", "release": "Release 0.4", "progress": 0.45,
 "milestones": [
  {"title": "Offline editing for every plan", "due": "Oct 3", "status": "Done", "progress": "100%"},
  {"title": "Share a plan with a link", "due": "Oct 24", "status": "In progress", "progress": "60%"},
  {"title": "Keyboard-first quick add", "due": "Nov 7", "status": "In progress", "progress": "30%"},
  {"title": "Comments on goals", "due": "Nov 21", "status": "Not started", "progress": "0%"}
 ]}"#;

/// `document` with each `{"file"}` binding replaced by what `files` hold
/// there, the way the app resolves it once it reads the project's files.
pub(super) fn inline(document: Value, files: &BTreeMap<&str, &str>) -> Value {
    match document {
        Value::Object(fields) => {
            if let Some(Value::String(file)) = fields.get("file") {
                let text = files.get(file.as_str()).copied().unwrap_or_default();
                return match fields.get("path").and_then(Value::as_str) {
                    Some(pointer) => serde_json::from_str::<Value>(text)
                        .ok()
                        .and_then(|json| json.pointer(pointer).cloned())
                        .unwrap_or(Value::Null),
                    None => Value::String(text.to_owned()),
                };
            }
            Value::Object(
                fields
                    .into_iter()
                    .map(|(key, value)| (key, inline(value, files)))
                    .collect(),
            )
        }
        Value::Array(items) => {
            Value::Array(items.into_iter().map(|item| inline(item, files)).collect())
        }
        other => other,
    }
}

/// Northstar with the recipe `id` as its first panel, filled from `files`.
fn recipe(stage: &mut Stage, id: &str, description: &str, files: &[(&str, &str)]) {
    let recipe = polywright_a2ui::recipes()
        .iter()
        .find(|recipe| recipe.id == id)
        .expect("a recipe");
    let files: BTreeMap<&str, &str> = files.iter().copied().collect();
    let document = inline(serde_json::from_str(recipe.example).expect("JSON"), &files);
    let mut workspace = fixtures::workspace();
    // Northstar already has panels with these ids: the recipe takes its place.
    let at = workspace
        .views
        .iter()
        .position(|view| view.id == id)
        .unwrap_or(0);
    workspace.views[at] =
        fixtures::view(id, recipe.title, description, &document.to_string(), true);
    common::answer(
        stage,
        Startup {
            workspace,
            ..Startup::default()
        },
    );
    stage.click("Close the Project Agent");
    stage.click(recipe.title);
}

/// The architecture recipe over docs/architecture.md.
fn recipe_architecture(stage: &mut Stage) {
    recipe(
        stage,
        "architecture",
        "How the desktop client, local store and sync relay fit together.",
        &[("docs/architecture.md", ARCHITECTURE_MD)],
    );
}

/// The roadmap recipe over its roadmap.json.
fn recipe_roadmap(stage: &mut Stage) {
    recipe(
        stage,
        "roadmap",
        "What ships next, and how far along it is.",
        &[(".polywright/panels/roadmap/roadmap.json", ROADMAP_JSON)],
    );
}

/// A release dashboard that uses every visualization.
const QUALITY: &str = r##"{"components": [
  {"id": "root", "component": "Column", "children": ["status", "numbers", "tabs"]},
  {"id": "status", "component": "Row", "children": ["on-track", "release", "risks", "blocked", "updated"]},
  {"id": "on-track", "component": "Badge", "text": "On track", "tone": "success"},
  {"id": "release", "component": "Badge", "text": "Release 0.4", "tone": "accent"},
  {"id": "risks", "component": "Badge", "text": "2 risks", "tone": "warning"},
  {"id": "blocked", "component": "Badge", "text": "1 blocked", "tone": "danger"},
  {"id": "updated", "component": "Badge", "text": "Updated today"},
  {"id": "numbers", "component": "Row", "children": ["milestones", "runs", "areas"]},
  {"id": "milestones", "component": "Card", "child": "milestones-col"},
  {"id": "milestones-col", "component": "Column", "children": ["milestones-t", "m1", "m2", "m3", "m4"]},
  {"id": "milestones-t", "component": "Text", "text": "Milestones", "variant": "h2"},
  {"id": "m1", "component": "Progress", "value": 1, "label": "Offline editing"},
  {"id": "m2", "component": "Progress", "value": 0.62, "label": "Share a plan with a link"},
  {"id": "m3", "component": "Progress", "value": {"path": "/quick"}, "label": "Keyboard-first quick add"},
  {"id": "m4", "component": "Progress", "value": 0, "label": "Comments on goals"},
  {"id": "runs", "component": "Card", "child": "runs-col"},
  {"id": "runs-col", "component": "Column", "children": ["runs-t", "runs-chart"]},
  {"id": "runs-t", "component": "Text", "text": "Test runs this week", "variant": "h2"},
  {"id": "runs-chart", "component": "Chart", "kind": "line", "labels": {"path": "/days"},
   "series": [{"name": "Passed", "values": {"path": "/passed"}}, {"name": "Failed", "values": {"path": "/failed"}}]},
  {"id": "areas", "component": "Card", "child": "areas-col"},
  {"id": "areas-col", "component": "Column", "children": ["areas-t", "areas-chart"]},
  {"id": "areas-t", "component": "Text", "text": "Open issues by area", "variant": "h2"},
  {"id": "areas-chart", "component": "Chart", "kind": "bar", "labels": ["Client", "Store", "Sync", "Docs"],
   "series": [{"name": "Bugs", "values": [4, 2, 6, 1]}, {"name": "Tasks", "values": [7, 3, 5, 2]}]},
  {"id": "tabs", "component": "Tabs", "tabs": [
    {"label": "Architecture", "child": "doc"},
    {"label": "Open work", "child": "work"}
  ]},
  {"id": "doc", "component": "Markdown", "text": {"path": "/doc"}},
  {"id": "work", "component": "Table",
   "columns": [{"key": "title", "label": "Task"}, {"key": "area", "label": "Area"}, {"key": "owner", "label": "Owner"}, {"key": "estimate", "label": "Estimate (h)"}],
   "rows": {"path": "/work"}}
 ],
 "data": {
   "quick": 0.3,
   "days": ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
   "passed": [182, 190, 188, 201, 214, 214, 220],
   "failed": [12, 9, 14, 6, 3, null, 2],
   "doc": "# How Northstar fits together\n\nThe **desktop client** keeps every plan in a *local store*, and the sync relay forwards changes between teammates. Edits land locally first, so the app works offline.\n\n- `src/` holds the client: plans, boards and the quick-add bar.\n- `src-tauri/` holds the store and the sync client.\n- The relay lives in its own repository.\n\n> Merge conflicts resolve per field, newest edit first.\n\n```mermaid\nflowchart LR\n  client[Desktop client] --> store[(Local store)]\n  store --> relay[Sync relay]\n```\n\n| Part | Language | Owner |\n|---|---|---|\n| Client | TypeScript | Sam |\n| Store | Rust | Priya |\n| Relay | Rust | Lee |",
   "work": [
     {"title": "Resolve conflicts per field instead of per goal", "area": "Sync", "owner": "Priya", "estimate": 8},
     {"title": "Share a plan with a read-only link", "area": "Client", "owner": "Sam", "estimate": 5},
     {"title": "Quick add parses dates like \"next Friday\"", "area": "Client", "owner": "Sam", "estimate": 3},
     {"title": "Compact the CRDT log on launch", "area": "Store", "owner": "Lee", "estimate": 13},
     {"title": "Document the relay’s protocol", "area": "Docs", "owner": "Lee", "estimate": 2}
   ]
 }}"##;

/// Northstar's panels, with the quality dashboard first.
fn workspace() -> WorkspaceManifest {
    let mut workspace = fixtures::workspace();
    workspace.views[0] = fixtures::view(
        "quality",
        "Quality",
        "How the release is going: milestones, test runs and open work.",
        QUALITY,
        true,
    );
    workspace
}

/// The dashboard on its first tab.
fn components_viz(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            workspace: workspace(),
            ..Startup::default()
        },
    );
    stage.click("Close the Project Agent");
    stage.click("Quality");
}

/// Scroll the panel down by `points`, with the pointer over `label`.
fn scroll(stage: &mut Stage, label: &str, points: f32) {
    let at = stage.harness.get_by_label(label).rect().center();
    stage.harness.hover_at(at);
    stage.harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -points),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
    stage.settle();
}

/// The dashboard's document, scrolled to its diagram and table.
fn components_viz_doc(stage: &mut Stage) {
    components_viz(stage);
    scroll(stage, "How Northstar fits together", 470.0);
}

/// The dashboard on its table.
fn components_viz_table(stage: &mut Stage) {
    components_viz(stage);
    stage.click("Open work");
    scroll(stage, "Open work", 360.0);
}
