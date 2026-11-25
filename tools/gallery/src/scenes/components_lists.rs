//! The components that show many items, each as a list area compiles to
//! it, with its empty state.
//!
//! | Scene | Component | Shows |
//! |---|---|---|
//! | `component-board` | `board` (`view.board`) | tasks in columns by their stage, a stage nothing is in, a task with no stage yet, one picked |
//! | `component-board-empty` | `board` | a kind with no items yet |

use serde_json::json;

use super::{Scene, kit};
use crate::model::Model;

/// Work that moves through stages.
const TASK: &str = r#"
id: task
name: Task
identity: [title]
fields:
  type: object
  properties:
    title: { type: string }
    stage: { enum: [todo, doing, review, done] }
    owner: { type: string }
    estimate: { type: string }
    order: { type: integer }
"#;

/// A board of the tasks by stage, as `{list: task, as: board, by: stage}`
/// compiles.
fn board_panel() -> String {
    kit::single(
        "tasks",
        "Tasks",
        "view.board",
        "{ items: [task] }",
        "    props: { by: stage, caption: title, fields: [owner, estimate], order: order }\n    controllers:\n      - { pack: ctl.select, into: task }\n      - { pack: ctl.field_edit, fields: [stage] }\n      - { pack: ctl.create, kind: task, select: task }\nselections:\n  task: { kind: task, default: first }\n",
    )
}

/// Tasks in three of their four stages, one with no stage yet.
fn board() -> Scene {
    Scene::script("component-board", |stage| {
        let model = Model::new(&[TASK]);
        for (id, title, at, owner, estimate, order) in [
            ("brief", "Agree the brief with the client", Some("done"), "Ada", "2 days", 1),
            ("script", "Write the shooting script", Some("doing"), "Grace", "1 week", 1),
            ("cast", "Cast the two leads", Some("doing"), "Ada", "3 days", 2),
            ("locations", "Scout the harbour and the market at dawn and at dusk", Some("todo"), "Linus", "2 days", 2),
            ("permits", "Apply for filming permits", Some("todo"), "Grace", "", 1),
            ("music", "Find a composer", None, "", "", 1),
        ] {
            let mut fields = json!({"title": title, "owner": owner, "estimate": estimate, "order": order});
            if let Some(at) = at {
                fields["stage"] = json!(at);
            }
            model.create("task", id, fields);
        }
        kit::open(stage, model, &[&board_panel()]);
    })
}

/// The same board before any task is made.
fn board_empty() -> Scene {
    Scene::script("component-board-empty", |stage| {
        kit::open(stage, Model::new(&[TASK]), &[&board_panel()]);
    })
}

/// The scenes of the components that show many items.
pub fn scenes() -> Vec<Scene> {
    vec![board(), board_empty()]
}
