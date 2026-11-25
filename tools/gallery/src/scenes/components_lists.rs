//! The components that show many items, each as a list area compiles to
//! it, with its empty state.
//!
//! | Scene | Component | Shows |
//! |---|---|---|
//! | `component-board` | `board` (`view.board`) | tickets in columns by their stage, a stage nothing is in, a ticket with no stage yet, one picked |
//! | `component-board-empty` | `board` | a kind with no items yet |
//! | `component-chart` | `chart` (`view.chart`) | findings' effects over the years as marks placed by their year, and as bars with two series |
//! | `component-chart-empty` | `chart` | findings with nothing measured yet: what is missing |

use serde_json::json;

use super::{Scene, kit};
use crate::model::Model;

/// Work that moves through stages.
const TICKET: &str = r#"
id: ticket
name: Ticket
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

/// A board of the tickets by stage, as `{list: ticket, as: board, by: stage}`
/// compiles.
fn board_panel() -> String {
    kit::single(
        "tickets",
        "Tickets",
        "view.board",
        "{ items: [ticket] }",
        "    props: { by: stage, caption: title, fields: [owner, estimate], order: order }\n    controllers:\n      - { pack: ctl.select, into: ticket }\n      - { pack: ctl.field_edit, fields: [stage] }\n      - { pack: ctl.create, kind: ticket, select: ticket }\n      - { pack: ctl.arrange, field: order }\nselections:\n  ticket: { kind: ticket, default: first }\n",
    )
}

/// Tickets in three of their four stages, one with no stage yet.
fn board() -> Scene {
    Scene::script("component-board", |stage| {
        let model = Model::new(&[TICKET]);
        for (id, title, at, owner, estimate, order) in [
            (
                "brief",
                "Agree the brief with the client",
                Some("done"),
                "Ada",
                "2 days",
                1,
            ),
            (
                "script",
                "Write the shooting script",
                Some("doing"),
                "Grace",
                "1 week",
                1,
            ),
            (
                "cast",
                "Cast the two leads",
                Some("doing"),
                "Ada",
                "3 days",
                2,
            ),
            (
                "locations",
                "Scout the harbour and the market at dawn and at dusk",
                Some("todo"),
                "Linus",
                "2 days",
                2,
            ),
            (
                "permits",
                "Apply for filming permits",
                Some("todo"),
                "Grace",
                "",
                1,
            ),
            ("music", "Find a composer", None, "", "", 1),
        ] {
            let mut fields =
                json!({"title": title, "owner": owner, "estimate": estimate, "order": order});
            if let Some(at) = at {
                fields["stage"] = json!(at);
            }
            model.create("ticket", id, fields);
        }
        kit::open(stage, model, &[&board_panel()]);
    })
}

/// The same board before any ticket is made.
fn board_empty() -> Scene {
    Scene::script("component-board-empty", |stage| {
        kit::open(stage, Model::new(&[TICKET]), &[&board_panel()]);
    })
}

/// What a review found, and how large.
const FINDING: &str = r#"
id: finding
name: Finding
identity: [claim]
fields:
  type: object
  properties:
    claim: { type: string }
    year: { type: integer }
    effect: { type: number }
    cost: { type: number }
"#;

/// The findings' effects by year as a scatter chart over their effects
/// and costs as bars, as `{list: finding, as: chart, x: year, y: [effect],
/// kind: scatter}` and its `kind: bar` twin compile.
fn chart_panel() -> String {
    "panel_id: effects\ntitle: \"Effects\"\nlayout: { split: { direction: vertical, a: marks, b: bars } }\nselections:\n  finding: { kind: finding, default: first }\ncomponents:\n  - slot: marks\n    component: view.chart\n    bind: { items: [finding] }\n    props: { kind: scatter, x: year, y: [effect] }\n    controllers: [{ pack: ctl.select, into: finding }]\n  - slot: bars\n    component: view.chart\n    bind: { items: [finding] }\n    props: { kind: bar, x: year, y: [effect, cost] }\n".to_owned()
}

/// Five findings made out of order, two of them years apart from the
/// rest.
fn chart() -> Scene {
    Scene::script("component-chart", |stage| {
        let model = Model::new(&[FINDING]);
        for (id, claim, year, effect, cost) in [
            ("cold", "Units keep working in the cold", 2021, 0.42, 0.3),
            ("noise", "Outdoor units are quieter", 2023, 0.18, 0.1),
            ("cost", "Upfront cost stops adoption", 2014, 0.61, 0.8),
            ("grid", "Peak load rises", 2022, 0.33, 0.5),
            ("early", "Early units lost heat", 2009, 0.12, 0.9),
        ] {
            let fields = json!({"claim": claim, "year": year, "effect": effect, "cost": cost});
            model.create("finding", id, fields);
        }
        kit::open(stage, model, &[&chart_panel()]);
    })
}

/// The same panel while no finding says how large its effect is.
fn chart_empty() -> Scene {
    Scene::script("component-chart-empty", |stage| {
        let model = Model::new(&[FINDING]);
        model.create(
            "finding",
            "cold",
            json!({"claim": "Units keep working in the cold"}),
        );
        model.create(
            "finding",
            "noise",
            json!({"claim": "Outdoor units are quieter"}),
        );
        kit::open(stage, model, &[&chart_panel()]);
    })
}

/// The scenes of the components that show many items.
pub fn scenes() -> Vec<Scene> {
    vec![board(), board_empty(), chart(), chart_empty()]
}
