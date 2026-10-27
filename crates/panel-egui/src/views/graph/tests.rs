use egui::Role;
use egui_kittest::kittest::Queryable;
use serde_json::json;

use super::*;
use crate::tests::{ViewBench, item, view_harness};

fn size() -> egui::Vec2 {
    egui::vec2(560.0, 420.0)
}

fn level() -> Vec<SliceItem> {
    let mut one = item("level", "one", json!({"title": "Level One"}));
    one.refs.insert("next".into(), vec!["level/two".into()]);
    let mut two = item("level", "two", json!({"title": "Level Two"}));
    two.refs.insert(
        "next".into(),
        vec!["level/three".into(), "level/one".into()],
    );
    // A link to an item outside the graph is left out.
    two.refs
        .insert("secret".into(), vec!["level/hidden".into()]);
    vec![one, two]
}

#[test]
fn items_are_nodes_and_their_links_inside_the_graph_are_edges() {
    let (chart, keys) = chart_of(&level());
    assert_eq!(keys, ["level/one", "level/two"]);
    assert_eq!(chart.nodes.len(), 2);
    assert_eq!(chart.edges.len(), 2);
    assert_eq!(chart.edges[0].label.as_deref(), Some("next"));
}

#[test]
fn a_single_item_shows_where_its_links_go() {
    let mut one = level().remove(1);
    one.refs.remove("secret");
    let (chart, keys) = chart_of(&[one]);
    assert_eq!(keys, ["level/two", "level/three", "level/one"]);
    assert_eq!(chart.edges.len(), 2);
}

#[test]
fn a_graph_draws_its_nodes_and_reports_a_click() {
    let mut harness = view_harness(
        GraphView,
        ViewBench::new(ModelSlice::Collection { items: level() }),
        size(),
    );
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Level One")
            .is_some()
    );
    harness
        .get_by_role_and_label(Role::Button, "Level Two")
        .click();
    harness.run_ok();
    assert!(
        harness
            .state()
            .responses
            .iter()
            .any(|r| r.clicked.as_deref() == Some("level/two"))
    );
}

#[test]
fn one_item_is_drawn_with_its_targets() {
    let mut one = level().remove(0);
    one.refs.insert("next".into(), vec!["level/two".into()]);
    let harness = view_harness(
        GraphView,
        ViewBench::new(ModelSlice::Item { item: one }),
        size(),
    );
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "level/two")
            .is_some()
    );
}

#[test]
fn empty_pending_and_wrong_slices_say_so() {
    let harness = view_harness(
        GraphView,
        ViewBench::new(ModelSlice::Collection { items: Vec::new() }),
        size(),
    );
    assert!(harness.query_by_label("Nothing here").is_some());
    let harness = view_harness(GraphView, ViewBench::new(ModelSlice::Pending), size());
    assert!(harness.query_by_label("Working on it...").is_some());
    let harness = view_harness(
        GraphView,
        ViewBench::new(ModelSlice::Value { value: json!(1) }),
        size(),
    );
    assert!(
        harness
            .query_by_label("view.graph cannot show a value")
            .is_some()
    );
}
