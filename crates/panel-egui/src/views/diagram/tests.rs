use egui::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;

use super::*;
use crate::tests::{ViewBench, item, view_harness};
use crate::view::ViewNeeds;

/// A chart too wide both ways: a root over fifteen leaves `L0`…, beside a
/// column `N1`… starting at the left.
fn too_wide() -> String {
    let chain: Vec<String> = (0..=13).map(|at| format!("N{at}")).collect();
    let fan: String = (0..15).map(|at| format!("\n  N0 --> L{at}")).collect();
    format!("flowchart TD\n  {}{fan}", chain.join(" --> "))
}

fn size() -> egui::Vec2 {
    egui::vec2(560.0, 520.0)
}

/// Room for [`EVERYTHING`] whole, at the least scale it is drawn at.
fn wide() -> egui::Vec2 {
    egui::vec2(3200.0, 520.0)
}

/// Every shape, edge style, arrow, label, a subgraph and some tones.
const EVERYTHING: &str = "flowchart LR
  subgraph S[Group]
    A[Box] --> B(Round)
    B --> C([Stadium])
  end
  C -.-> D((Circle))
  D ==> E{Diamond}
  E --- F[[Sub]]
  F -->|a label| G[(Cyl)]
  G <--> H>Flag]
  H --> H
  A --> I[Red]
  I --> J[Green]
  J --> K[Blue]
  K --> L[Purple]
  L --> M[Orange]
  M --> N[Yellow]
  style I stroke:#ff0000
  style J stroke:#00aa00
  style K stroke:#0000ff
  style L stroke:#8800ff
  style M stroke:#ff8800
  style N stroke:#ffdd00
";

fn text(source: &str) -> ModelSlice {
    ModelSlice::Value {
        value: json!(source),
    }
}

#[test]
fn the_mermaid_source_is_a_fenced_block_or_the_whole_text() {
    assert_eq!(mermaid_of("flowchart TD\nA-->B"), "flowchart TD\nA-->B");
    assert_eq!(
        mermaid_of("Intro\n\n```mermaid\nflowchart TD\nA-->B\n```\n\nOutro"),
        "flowchart TD\nA-->B"
    );
}

#[test]
fn the_source_drawn_is_the_one_a_document_s_markdown_holds() {
    // The rule is pipeui-graph's, which a document is checked by before it
    // is written: it reads the same block Markdown shows as a diagram.
    let markdown = |text: &str| {
        crate::mdparse::parse(text)
            .into_iter()
            .find_map(|block| match block {
                crate::mdparse::Block::Diagram(source) => Some(source),
                _ => None,
            })
            .unwrap_or_else(|| text.to_owned())
    };
    for text in [
        "flowchart TD\nA-->B",
        "Intro\n\n```mermaid\nflowchart TD\nA-->B\n```\n\nOutro",
        "```mermaid\nflowchart LR\nA-->B\n```\n```MERMAID\nflowchart TD\nC-->D\n```",
        "```rust\nfn main() {}\n```\nplain text",
        "> ```mermaid\n> flowchart TD\n\n```mermaid\nflowchart TD\nE-->F\n```",
        "```mermaid\nflowchart TD\nG-->H",
        "````markdown\n# Map\n```mermaid\nflowchart TD\nA-->B\n```\n````",
    ] {
        assert_eq!(mermaid_of(text), markdown(text), "{text:?}");
    }
}

#[test]
fn a_diagram_draws_every_shape_and_reports_a_click_on_a_node() {
    let mut harness = view_harness(Diagram, ViewBench::new(text(EVERYTHING)), wide());
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Box")
            .is_some()
    );
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Diamond")
            .is_some()
    );
    harness.get_by_role_and_label(Role::Button, "Round").click();
    harness.run_ok();
    assert!(
        harness
            .state()
            .responses
            .iter()
            .any(|r| r.clicked.as_deref() == Some("B"))
    );
    assert!(
        harness
            .state()
            .responses
            .iter()
            .any(|r| r.hovered.as_deref() == Some("B"))
    );
}

#[test]
fn a_selected_node_is_marked() {
    let mut bench = ViewBench::new(text("flowchart TD\nA[First] --> B[Second]"));
    bench.selected = vec!["B".into()];
    let harness = view_harness(Diagram, bench, size());
    let node = harness.get_by_role_and_label(Role::Button, "Second");
    use egui_kittest::kittest::NodeT;
    assert_eq!(
        node.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True)
    );
}

#[test]
fn a_diagram_in_a_document_item_is_found_in_its_text_field() {
    let slice = ModelSlice::Item {
        item: item(
            "doc",
            "flow",
            json!({"body": "# Flow\n\n```mermaid\nflowchart TD\nA[Alpha] --> B[Beta]\n```"}),
        ),
    };
    let harness = view_harness(Diagram, ViewBench::new(slice), size());
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Alpha")
            .is_some()
    );
}

#[test]
fn a_navigable_diagram_reports_pan_and_zoom() {
    let mut bench = ViewBench::new(text(&too_wide()));
    bench.needs = ViewNeeds {
        navigate: true,
        ..ViewNeeds::default()
    };
    // A chart too wide both ways: a drag moves it toward its end.
    bench.fill = true;
    let mut harness = view_harness(Diagram, bench, size());
    let from = harness
        .get_by_role_and_label(Role::Button, "N1")
        .rect()
        .center();
    harness.hover_at(from);
    harness.drag_at(from);
    harness.run_ok();
    harness.hover_at(from + egui::vec2(-40.0, -20.0));
    harness.run_ok();
    harness.hover_at(from + egui::vec2(-60.0, -30.0));
    harness.run_ok();
    harness.drop_at(from + egui::vec2(-60.0, -30.0));
    harness.run_ok();
    assert!(harness.state().responses.iter().any(|r| r.pan.is_some()));
    harness.hover_at(from);
    harness.run_ok();
    harness.event(egui::Event::Zoom(1.25));
    harness.run_ok();
    assert!(harness.state().responses.iter().any(|r| r.view.is_some()));
}

#[test]
fn a_pan_and_zoom_in_the_state_move_and_scale_the_drawing() {
    let mut bench = ViewBench::new(text("flowchart TD\nA[First] --> B[Second]"));
    bench.state = json!({"pan": [50.0, 30.0], "zoom": 0.5});
    let harness = view_harness(Diagram, bench, size());
    let rect = harness.get_by_role_and_label(Role::Button, "First").rect();
    assert!(rect.left() > 50.0 && rect.top() > 30.0);
}

#[test]
fn a_garbled_pan_is_no_pan_and_an_empty_group_is_not_framed() {
    let mut bench = ViewBench::new(text(
        "flowchart TD\nsubgraph Empty\nend\nA[First] --> B[Second]",
    ));
    bench.state = json!({"pan": [1.0], "zoom": "big"});
    let harness = view_harness(Diagram, bench, size());
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "First")
            .is_some()
    );
    let mut bench = ViewBench::new(text("flowchart TD\nA[First] --> B[Second]"));
    bench.state = json!({"pan": ["x", "y"]});
    let harness = view_harness(Diagram, bench, size());
    let mut none = ViewBench::new(text("flowchart TD\nA[First] --> B[Second]"));
    none.state = json!({"pan": []});
    assert!(
        view_harness(Diagram, none, size())
            .query_by_role_and_label(Role::Button, "First")
            .is_some()
    );
    let mut half = ViewBench::new(text("flowchart TD\nA[First] --> B[Second]"));
    half.state = json!({"pan": [1.0, "y"]});
    assert!(
        view_harness(Diagram, half, size())
            .query_by_role_and_label(Role::Button, "First")
            .is_some()
    );
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "First")
            .is_some()
    );
}

#[test]
fn nodes_panned_out_of_view_are_not_clickable() {
    // A chart too wide both ways, moved as far across as it goes: its
    // start is out of view, its end is not.
    let mut bench = ViewBench::new(text(&too_wide()));
    bench.fill = true;
    bench.state = json!({"pan": [-5000.0, 0.0]});
    let harness = view_harness(Diagram, bench, size());
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "N1")
            .is_none()
    );
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "L14")
            .is_some()
    );
}

#[test]
fn a_source_that_cannot_be_drawn_says_why() {
    let harness = view_harness(
        Diagram,
        ViewBench::new(text("not a diagram at all")),
        size(),
    );
    assert!(
        harness
            .query_by_label_contains("This diagram can't be drawn")
            .is_some()
    );
}

#[test]
fn empty_pending_and_wrong_slices_say_so() {
    let harness = view_harness(Diagram, ViewBench::new(text("  ")), size());
    assert!(harness.query_by_label(NO_DIAGRAM).is_some());
    let harness = view_harness(Diagram, ViewBench::new(ModelSlice::Pending), size());
    assert!(harness.query_by_label("Working on it...").is_some());
    let harness = view_harness(
        Diagram,
        ViewBench::new(ModelSlice::Collection { items: Vec::new() }),
        size(),
    );
    assert!(
        harness
            .query_by_label("view.diagram cannot show a list of items")
            .is_some()
    );
}

/// A plan whose `flow` field holds `source`, with a pack that edits it.
fn written(source: &str) -> ViewBench {
    let slice = ModelSlice::Item {
        item: item("note", "plan", json!({"name": "Plan", "flow": source})),
    };
    let mut bench = ViewBench::new(slice).props(json!({"field": "flow"}));
    bench.needs = ViewNeeds {
        edits: true,
        text_field: Some("flow".to_owned()),
        ..ViewNeeds::default()
    };
    bench
}

type Bench = egui_kittest::Harness<'static, ViewBench>;

fn node(harness: &Bench, label: &str) -> bool {
    harness
        .query_by_role_and_label(Role::Button, label)
        .is_some()
}

fn edits(harness: &Bench) -> Vec<crate::view::FieldEdit> {
    harness
        .state()
        .responses
        .iter()
        .flat_map(|response| response.edits.clone())
        .collect()
}

const TWO: &str = "flowchart TD\nA[Alpha] --> B[Beta]";

#[test]
fn a_diagram_that_can_be_written_has_its_drawing_and_its_source_on_two_tabs() {
    use crate::tests::Inputs;
    let mut harness = view_harness(Diagram, written(TWO), wide());
    let tabs: Vec<String> = harness
        .query_all_by_role(Role::Tab)
        .map(|tab| tab.accesskit_node().label().unwrap_or_default())
        .collect();
    assert_eq!(tabs, MODES);
    // It opens drawn, with no box.
    assert!(node(&harness, "Alpha") && node(&harness, "Beta"));
    assert!(harness.text_input(TWO).is_none());
    // Its source is a box to write in, the drawing under it.
    harness.get_by_role_and_label(Role::Tab, "Source").click();
    harness.run_ok();
    harness.run_ok();
    assert!(harness.text_input(TWO).is_some());
    assert!(node(&harness, "Alpha"));
    // What is typed is drawn before it is saved.
    harness.get_text_input(TWO).focus();
    harness.run_ok();
    harness.get_text_input(TWO).type_text("\nB --> C[Gamma]");
    harness.run_ok();
    assert!(node(&harness, "Gamma"));
    assert!(edits(&harness).is_empty());
    // Leaving the box commits it, once.
    harness.get_by_role_and_label(Role::Tab, "Diagram").click();
    harness.run_ok();
    harness.run_ok();
    let made = edits(&harness);
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].item, "note/plan");
    assert_eq!(made[0].path, "/flow");
    assert_eq!(made[0].value, json!(format!("{TWO}\nB --> C[Gamma]")));
}

#[test]
fn a_source_that_stops_being_a_chart_says_why_and_keeps_the_last_drawing() {
    use crate::tests::Inputs;
    let mut bench = written(TWO);
    bench.state = json!({"mode": 1});
    let mut harness = view_harness(Diagram, bench, wide());
    assert!(node(&harness, "Alpha"));
    harness.get_text_input(TWO).focus();
    harness.run_ok();
    harness.get_text_input(TWO).type_text("\nB --> ");
    harness.run_ok();
    // What is wrong is said under the box, and the chart that could be
    // drawn stays under that.
    assert!(harness.query_by_label_contains(CANT_DRAW).is_some());
    assert!(harness.query_by_label(LAST_GOOD).is_some());
    assert!(node(&harness, "Alpha") && node(&harness, "Beta"));
    // Finished, it is drawn again and nothing is said.
    let broken = format!("{TWO}\nB --> ");
    harness.get_text_input(&broken).type_text("C[Gamma]");
    harness.run_ok();
    assert!(harness.query_by_label_contains(CANT_DRAW).is_none());
    assert!(harness.query_by_label(LAST_GOOD).is_none());
    assert!(node(&harness, "Gamma"));

    // A stored source that is no chart, with none drawn before it, says
    // why and draws nothing, on either tab.
    for mode in [0, 1] {
        let mut bench = written("not a diagram at all");
        bench.state = json!({"mode": mode});
        let harness = view_harness(Diagram, bench, wide());
        assert!(
            harness.query_by_label_contains(CANT_DRAW).is_some(),
            "{mode}"
        );
        assert!(harness.query_by_label(LAST_GOOD).is_none(), "{mode}");
    }
}

#[test]
fn an_empty_diagram_opens_on_its_source_and_says_how_one_is_written() {
    let harness = view_harness(Diagram, written(""), wide());
    assert!(harness.query_by_label(NO_DIAGRAM).is_some());
    let painted = harness.output().shapes.iter().any(|clipped| {
        matches!(&clipped.shape, egui::Shape::Text(shape) if shape.galley.text() == SOURCE_HINT)
    });
    assert!(painted);
    // What its piece says to write comes first.
    let bench = written("").props(json!({"field": "flow", "hint": "Draw the level's flow"}));
    let harness = view_harness(Diagram, bench, wide());
    let painted = harness.output().shapes.iter().any(|clipped| {
        matches!(&clipped.shape, egui::Shape::Text(shape) if shape.galley.text() == "Draw the level's flow")
    });
    assert!(painted);
    // Moving to another item's diagram drops the first one's draft and its
    // last drawing, and keeps the tab.
    let mut state = json!({"mode": 1, "base": {"key": "note/other", "field": "flow"}, "good": TWO});
    crate::views::text_doc::rebase(&mut state, &json!({"key": "note/plan", "field": "flow"}));
    assert_eq!(
        state,
        json!({"mode": 1, "base": {"key": "note/plan", "field": "flow"}})
    );
}

#[test]
fn a_diagram_nothing_edits_or_that_may_not_change_is_only_drawn() {
    // No pack that edits: no tabs.
    let mut bench = written(TWO);
    bench.needs = ViewNeeds::default();
    let harness = view_harness(Diagram, bench, wide());
    assert!(node(&harness, "Alpha"));
    assert_eq!(harness.query_all_by_role(Role::Tab).count(), 0);
    // An item that may not be edited: the same.
    let mut item = item("note", "plan", json!({"flow": TWO}));
    item.policy = panel_spec::EditPolicy::Locked;
    let mut bench = ViewBench::new(ModelSlice::Item { item }).props(json!({"field": "flow"}));
    bench.needs = ViewNeeds {
        edits: true,
        ..ViewNeeds::default()
    };
    let harness = view_harness(Diagram, bench, wide());
    assert!(node(&harness, "Alpha"));
    assert_eq!(harness.query_all_by_role(Role::Tab).count(), 0);
}
