//! A diagram taking the room its pane gives: a wide left-to-right chart in
//! three titled groups with labelled edges, and a tall top-down chart, each
//! alone in a panel and beside a list. Every label is whole at the sizes
//! the chart fits, and a chart that does not fit starts at its top-left
//! and moves under the pointer. Each is rendered at every size; the
//! gallery fails a scene that cuts a node's title.

use eframe::egui::{self, accesskit::Role};
use egui_kittest::kittest::Queryable;
use serde_json::json;

use super::{Scene, kit};
use crate::studio;

/// Three groups, left to right, with labels on the edges.
const WIDE: &str = "flowchart LR
  subgraph intake[Intake]
    form[Sign-up form] -->|submits| check[Check details]
    check -->|valid| account[Create account]
  end
  subgraph review[Review]
    queue[Review queue] -->|assigned| reviewer[Reviewer]
    reviewer -->|approved| approve[Approve]
    reviewer -->|needs work| back[Send back]
  end
  subgraph launch[Launch]
    welcome[Welcome email] -->|opens| tour[Product tour]
    tour -->|finished| active[Active member]
    tour -->|skipped| nudge[Reminder]
  end
  account -->|waits| queue
  approve -->|sends| welcome
  back -.->|fixes| form";

/// One chain, top to bottom, with a few branches.
const TALL: &str = "flowchart TD
  idea[Idea] --> draft[First draft]
  draft --> review{Good enough?}
  review -->|yes| design[Design pass]
  review -->|no| draft
  design --> build[Build it]
  build --> test[Run the checks]
  test --> fix{Anything broken?}
  fix -->|yes| build
  fix -->|no| docs[Write the guide]
  docs --> ship[Ship it]
  ship --> learn[Collect feedback]";

/// A panel with the diagram of the note `note` alone.
fn alone(note: &str) -> String {
    kit::single(
        "flows",
        "Flows",
        "view.diagram",
        &format!("{{ field: [note/{note}, /body] }}"),
        "",
    )
}

/// A panel with a list of assets beside the diagram of the note `note`.
fn beside_list(note: &str) -> String {
    format!(
        "panel_id: flows\ntitle: \"Flows\"\nlayout: {{ split: {{ direction: horizontal, ratio: 0.3, a: list, b: flow }} }}\ncomponents:\n  - slot: list\n    component: view.table\n    bind: {{ items: [brand_asset] }}\n    props: {{ columns: [title, type] }}\n  - slot: flow\n    component: view.diagram\n    bind: {{ field: [note/{note}, /body] }}\n    controllers: [ctl.navigate]\n"
    )
}

/// The studio's model with the two charts as notes.
fn model() -> crate::model::Model {
    let m = studio::model();
    m.create("note", "wide", json!({"title": "Sign-up", "body": WIDE}));
    m.create("note", "tall", json!({"title": "Release", "body": TALL}));
    m
}

/// The scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::script("fit-diagram-wide", |stage| {
            kit::open(stage, model(), &[&alone("wide")]);
        }),
        Scene::script("fit-diagram-tall", |stage| {
            kit::open(stage, model(), &[&alone("tall")]);
        }),
        Scene::script("fit-diagram-wide-list", |stage| {
            kit::open(stage, model(), &[&beside_list("wide")]);
        }),
        Scene::script("fit-diagram-tall-list", |stage| {
            kit::open(stage, model(), &[&beside_list("tall")]);
        }),
        // Moved by a drag: the part that was out of view shows, and "Fit"
        // is offered to go back.
        Scene::script("fit-diagram-moved", |stage| {
            kit::open(stage, model(), &[&beside_list("wide")]);
            let from = stage
                .harness
                .get_by_role_and_label(Role::Button, "Sign-up form")
                .rect()
                .center();
            stage.drag(from, from + egui::vec2(-240.0, -40.0));
        }),
    ]
}
