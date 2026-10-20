//! Layout elements: column, row, grid, card, split, scroll, tabs, divider.

use egui_kittest::kittest::Queryable;
use pipeui_core::payload::Payload;
use serde_json::json;

use super::*;
use crate::layout::{align, finite_or, tab_index};

fn texts(names: &[&str]) -> Value {
    Value::Array(
        names
            .iter()
            .map(|name| json!({"kind": "text", "text": name}))
            .collect(),
    )
}

#[test]
fn columns_and_rows_lay_out_and_click_through_to_the_container() {
    for alignment in ["start", "center", "end", "stretch"] {
        let mut harness = harness(
            json!({"kind": "column", "id": "col", "gap": 4, "align": alignment, "children": [
                {"kind": "row", "align": alignment, "wrap": true, "children": texts(&["One", "Two"])},
                {"kind": "text", "text": "Three"}
            ]}),
        );
        harness.get_by_label("Three").click();
        harness.run_ok();
        assert_eq!(
            take(&mut harness),
            [ev("col", "click", pointer("click", None))]
        );
    }
    assert_eq!(align(None), (egui::Align::Min, false));
    assert_eq!(finite_or(f32::INFINITY, 4.0), 4.0);
    assert_eq!(finite_or(3.0, 4.0), 3.0);
}

#[test]
fn a_grid_fills_rows_of_equal_columns() {
    let mut harness =
        harness(json!({"kind": "grid", "columns": 2, "children": texts(&["A", "B", "C"])}));
    let a = harness.get_by_label("A").rect();
    let b = harness.get_by_label("B").rect();
    let c = harness.get_by_label("C").rect();
    assert!(b.left() > a.right());
    assert!(c.top() > a.bottom());
    harness.run_ok();
}

#[test]
fn a_card_folds_when_collapsible() {
    let mut harness = harness(json!({"kind": "column", "children": [
        {"kind": "card", "id": "c", "title": "Status", "collapsible": true, "children": texts(&["Inside"])},
        {"kind": "card", "title": "Plain", "children": texts(&["Shown"])},
        {"kind": "card", "children": []},
        {"kind": "card", "id": "f", "title": "Folded", "collapsible": true, "collapsed": true, "children": texts(&["Hidden"])}
    ]}));
    assert!(harness.query_by_label("Hidden").is_none());
    harness.get_by_label("Plain");
    harness.get_by_label("- Status").click();
    harness.run_ok();
    assert!(harness.query_by_label("Inside").is_none());
    harness.get_by_label("+ Folded").click();
    harness.run_ok();
    harness.get_by_label("Hidden");
    let saved = harness.state().view.ui_state();
    assert_eq!(saved.elements["c"].collapsed, Some(true));
    assert_eq!(saved.elements["f"].collapsed, Some(false));
}

#[test]
fn a_split_drags_its_divider() {
    let mut harness = harness(
        json!({"kind": "split", "id": "s", "ratio": 0.5, "children": texts(&["Left", "Right"])}),
    );
    let left = harness.get_by_label("Left").rect();
    let right = harness.get_by_label("Right").rect();
    assert!(right.left() > left.right());
    let handle = egui::pos2(right.left() - 4.0, left.center().y);
    harness.hover_at(handle);
    harness.run_ok();
    harness.drag_at(handle);
    harness.run_ok();
    harness.hover_at(handle + egui::vec2(-100.0, 0.0));
    harness.run_ok();
    harness.drop_at(handle + egui::vec2(-100.0, 0.0));
    harness.run_ok();
    let ratio = harness.state().view.ui_state().elements["s"].ratio.unwrap();
    assert!(ratio < 0.45, "{ratio}");
}

#[test]
fn a_vertical_split_stacks_its_panes() {
    let mut harness = harness(json!({"kind": "column", "children": [
        {"kind": "split", "id": "v", "direction": "vertical", "children": texts(&["Top", "Bottom"])},
        {"kind": "scroll", "children": [
            {"kind": "split", "direction": "vertical", "ratio": 0.2, "children": texts(&["Only"])}
        ]}
    ]}));
    let top = harness.get_by_label("Top").rect();
    let bottom = harness.get_by_label("Bottom").rect();
    assert!(bottom.top() > top.bottom());
    let handle = egui::pos2(top.center().x, bottom.top() - 4.0);
    harness.drag_at(handle);
    harness.run_ok();
    harness.drop_at(handle + egui::vec2(0.0, 40.0));
    harness.run_ok();
    harness.get_by_label("Only");
    assert!(
        harness.state().view.ui_state().elements["v"]
            .ratio
            .is_some()
    );
}

#[test]
fn a_scroll_caps_its_height() {
    let many: Vec<String> = (0..60).map(|at| format!("Line {at}")).collect();
    let names: Vec<&str> = many.iter().map(String::as_str).collect();
    let mut harness = harness(json!({"kind": "column", "children": [
        {"kind": "scroll", "max_height": 100, "children": texts(&names)},
        {"kind": "text", "text": "After"}
    ]}));
    let after = harness.get_by_label("After").rect();
    assert!(after.top() < 200.0, "{after:?}");
    harness.run_ok();
}

#[test]
fn tabs_show_one_child_and_emit_the_pick() {
    let mut harness = harness(
        json!({"kind": "tabs", "id": "t", "labels": ["One", "Two"], "children": texts(&["First", "Second"])}),
    );
    harness.get_by_label("First");
    harness.get_by_label("Two").click();
    harness.run_ok();
    harness.get_by_label("Second");
    let hit = json!({"index": 1, "label": "Two"});
    assert_eq!(
        take(&mut harness),
        [
            ev("t", "selected", hit.clone()),
            ev("t", "click", pointer("click", Some(hit)))
        ]
    );
    assert_eq!(harness.state().view.ui_state().elements["t"].tab, Some(1));
    // A value on `selected` wins over the user's pick.
    apply(
        &mut harness,
        vec![value("t", "selected", Payload::json(&json!(0)))],
    );
    harness.get_by_label("First");
    apply(
        &mut harness,
        vec![value("t", "selected", Payload::text("Two"))],
    );
    harness.get_by_label("Second");
    // Clicking the selected tab changes nothing.
    harness.get_by_label("Two").click();
    harness.run_ok();
    assert!(take(&mut harness).is_empty());
}

#[test]
fn tab_indices_read_numbers_objects_and_labels() {
    let labels = vec!["A".to_owned(), "B".to_owned()];
    assert_eq!(tab_index(&Payload::json(&json!(1)), &labels), Some(1));
    assert_eq!(tab_index(&Payload::json(&json!(-1)), &labels), None);
    assert_eq!(
        tab_index(&Payload::json(&json!({"index": 0})), &labels),
        Some(0)
    );
    assert_eq!(tab_index(&Payload::json(&json!("B")), &labels), Some(1));
    assert_eq!(tab_index(&Payload::text("C"), &labels), None);
}

#[test]
fn empty_tabs_and_dividers_draw() {
    let mut harness = harness(json!({"kind": "column", "children": [
        {"kind": "tabs", "labels": [], "children": []},
        {"kind": "divider", "id": "d"},
        {"kind": "text", "text": "Below"}
    ]}));
    let below = harness.get_by_label("Below").rect();
    click_at(
        &mut harness,
        egui::pos2(below.center().x, below.top() - 6.0),
    );
    assert_eq!(
        take(&mut harness),
        [ev("d", "click", pointer("click", None))]
    );
}
