//! `text.diagram` written in place, and the charts a document draws.
//!
//! | Scene | Shows |
//! |---|---|
//! | `component-text-diagram` | a diagram on its Diagram tab: the chart, with the tabs over it |
//! | `component-text-diagram-source` | its Source tab: the box it is written in, the chart under it |
//! | `component-text-diagram-wrong` | a source that is no chart: what is wrong, under the box |
//! | `component-text-diagram-empty` | nothing written: the box says how a chart is written, and nothing is drawn yet |
//! | `component-text-doc-diagram` | a document whose `mermaid` block is drawn in the flow of its text, beside one whose block is no chart |

use serde_json::json;

use super::Scene;
use super::kit;

/// A plan: a flow, and notes that hold one.
const PLAN: &str = r#"
id: plan
name: Plan
fields:
  type: object
  properties:
    title: { type: string }
    flow: { type: string, format: textarea }
    notes: { type: string, format: textarea }
  x-pieces:
    flow: { hint: "How the release goes out, step by step" }
"#;

const FLOW: &str = "flowchart LR\n  draft[Draft] --> review{Review}\n  review -->|changes| draft\n  review -->|approved| ship[Ship]\n  ship --> notes[Release notes]";

/// The plans the scenes draw.
fn model() -> crate::model::Model {
    let model = crate::model::Model::new(&[PLAN]);
    model.create(
        "plan",
        "release",
        json!({
            "title": "Release",
            "flow": FLOW,
            "notes": format!("## How a release goes out\n\nEvery change is reviewed before it ships.\n\n```mermaid\n{FLOW}\n```\n\nThe notes are written last.")
        }),
    );
    model.create(
        "plan",
        "wrong",
        json!({
            "title": "Half written",
            "flow": "flowchart LR\n  draft[Draft] --> ",
            "notes": "## A block that is no chart\n\n```mermaid\nnot a chart at all\n```\n\nIt is shown as it is written."
        }),
    );
    model.create("plan", "blank", json!({"title": "Untitled plan"}));
    model
}

/// A panel `id` of the diagram of the plan `item`, written in place.
fn diagram(id: &str, title: &str, item: &str) -> String {
    format!(
        "panel_id: {id}\ntitle: \"{title}\"\nlayout: {{ single: flow }}\ncomponents:\n  - slot: \
         flow\n    component: view.diagram\n    bind: {{ item: plan/{item} }}\n    props: {{ \
         field: flow }}\n    controllers: [{{ pack: ctl.text_edit, field: flow }}, \
         ctl.navigate]\n"
    )
}

/// The diagram scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::script("component-text-diagram", |stage| {
            let yaml = diagram("flow", "Release flow", "release");
            kit::open(stage, model(), &[&yaml]);
        }),
        Scene::script("component-text-diagram-source", |stage| {
            let yaml = diagram("flow-source", "Release flow", "release");
            kit::open(stage, model(), &[&yaml]);
            stage.click("Source");
        }),
        Scene::script("component-text-diagram-wrong", |stage| {
            let yaml = diagram("flow-wrong", "Half written", "wrong");
            kit::open(stage, model(), &[&yaml]);
            stage.click("Source");
        }),
        Scene::script("component-text-diagram-empty", |stage| {
            let yaml = diagram("flow-empty", "Untitled plan", "blank");
            kit::open(stage, model(), &[&yaml]);
        }),
        Scene::script("component-text-doc-diagram", |stage| {
            let yaml = "panel_id: notes\ntitle: \"Release notes\"\nlayout: { split: { direction: \
                        horizontal, a: drawn, b: kept } }\ncomponents:\n  - slot: drawn\n    \
                        component: view.text_doc\n    bind: { item: plan/release }\n    props: { \
                        field: notes }\n  - slot: kept\n    component: view.text_doc\n    bind: { \
                        item: plan/wrong }\n    props: { field: notes }\n";
            kit::open(stage, model(), &[yaml]);
        }),
    ]
}
