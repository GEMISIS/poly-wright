//! A generated panel's visualizations: badges, progress, line and bar
//! charts, a document with a diagram, and a table behind tabs.

use eframe::egui;
use egui_kittest::kittest::Queryable;
use polywright_core::workspace::WorkspaceManifest;

use super::common::{self, Startup};
use super::{Launch, Scene};
use crate::fixtures;
use crate::stage::Stage;

/// The visualization scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("components-viz", Launch::Project, components_viz),
        Scene::app("components-viz-doc", Launch::Project, components_viz_doc),
        Scene::app("components-viz-table", Launch::Project, components_viz_table),
    ]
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
