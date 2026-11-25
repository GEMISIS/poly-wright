//! The components that show text and plain values in an item's form, as a
//! panel made from an arrangement tells its form to draw them.
//!
//! | Scene | Shows |
//! |---|---|
//! | `component-form-chosen` | a choice of three as segments, one of six as a dropdown, `text.area` at two heights, a structured value as a tree with a branch opened |
//! | `component-form-chosen-empty` | the same form with nothing in it: no segment lit, the boxes' hints, the structured value named with nothing under it |

use serde_json::json;

use super::Scene;
use super::kit;

/// A shot: where it stands, how it feels, what it says and how it is
/// graded.
const SHOT: &str = r#"
id: shot
name: Shot
fields:
  type: object
  x-order: [title, status, mood, summary, notes, grade]
  properties:
    title: { type: string }
    status: { enum: [planned, shot, cut] }
    mood: { enum: [calm, tense, dark, light, wry, loud] }
    summary: { type: string, format: textarea }
    notes: { type: string, format: textarea }
    grade: { type: object }
  x-pieces:
    summary: { hint: "What happens, in a line or two" }
    notes: { hint: "Anything the edit should know" }
"#;

/// The shots the scenes draw.
fn model() -> crate::model::Model {
    let model = crate::model::Model::new(&[SHOT]);
    model.create(
        "shot",
        "harbour",
        json!({
            "title": "Harbour at dawn",
            "status": "shot",
            "mood": "calm",
            "summary": "The boat comes in with no lights.\nMara watches from the wall.",
            "notes": "Second take is the one.\nWind on the mic after the gull.\nKeep the last four seconds for the cut to the stairs.",
            "grade": {
                "look": "cool",
                "lift": 0.02,
                "locked": false,
                "stops": [{"at": 0, "tint": "#1b2a41"}, {"at": 1, "tint": "#c9d6df"}]
            }
        }),
    );
    model.create("shot", "blank", json!({"title": "Untitled shot"}));
    model
}

/// A panel `id` of the shot `item`: its form, told the component of each
/// piece as an arrangement's item area tells it.
fn panel(id: &str, title: &str, item: &str) -> String {
    format!(
        "panel_id: {id}\ntitle: \"{title}\"\nlayout: {{ single: form }}\ncomponents:\n  - slot: \
         form\n    component: view.field_grid\n    bind: {{ item: shot/{item} }}\n    props:\n      \
         section: first\n      shown:\n        title: {{ component: text.line }}\n        status: \
         {{ component: choice }}\n        mood: {{ component: choice }}\n        summary: {{ \
         component: text.area, options: {{ rows: {{ min: 2, max: 4 }} }} }}\n        notes: {{ \
         component: text.area, options: {{ rows: {{ min: 6, max: 10 }} }} }}\n        grade: {{ \
         component: data }}\n    controllers: [ctl.field_edit]\n"
    )
}

/// The form components' scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::script("component-form-chosen", |stage| {
            let yaml = panel("shot-form", "Harbour at dawn", "harbour");
            kit::open(stage, model(), &[&yaml]);
            stage.click("stops (2 items)");
        }),
        Scene::script("component-form-chosen-empty", |stage| {
            let yaml = panel("shot-blank", "Untitled shot", "blank");
            kit::open(stage, model(), &[&yaml]);
        }),
    ]
}
