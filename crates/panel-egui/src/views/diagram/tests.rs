use egui::Role;
use egui_kittest::kittest::Queryable;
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
