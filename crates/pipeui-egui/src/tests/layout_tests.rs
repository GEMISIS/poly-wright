//! Layout elements: column, row, grid, card, split, scroll, tabs, divider.

use egui_kittest::kittest::Queryable;
use pipeui_core::payload::Payload;
use pipeui_core::wellknown::PROGRESS;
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
fn a_canvas_in_a_row_keeps_its_controls_under_it_and_inside_the_panel() {
    let mut harness = harness(json!({"kind": "row", "align": "center", "children": [
        {"kind": "button", "id": "before", "label": "Before"},
        {"kind": "raster", "id": "art", "size": "4x3", "label": "Art"},
        {"kind": "text", "id": "after", "text": "After"}
    ]}));
    let canvas = harness.get_by_label("Art").rect();
    let zoom = harness.get_by_label("Zoom in").rect();
    assert!(zoom.top() >= canvas.bottom(), "{zoom:?} under {canvas:?}");
    assert!(zoom.right() <= 800.0, "{zoom:?}");
    // An issue on an element in a row sits above it, not beside it.
    let at = harness.get_by_label("Before").rect();
    harness.state_mut().view.apply(vec![Update::Issue {
        node: "before".into(),
        issue: Some(pipeui_core::diag::Diagnostic::new(
            pipeui_core::diag::Code::BadValue,
            "/ui/children/0",
            "broken",
        )),
    }]);
    harness.run_ok();
    let issue = harness.get_by_label("broken").rect();
    let button = harness.get_by_label("Before").rect();
    assert!(issue.bottom() <= button.top(), "{issue:?} above {button:?}");
    assert!((button.left() - at.left()).abs() < 1.0, "{button:?} {at:?}");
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
fn a_card_in_a_short_scroll_is_cut_off_but_can_be_scrolled_to() {
    // What a storyboard's Beat card looked like: the scroll's own height
    // cuts it, as a scroll does; the renderer lays the card out whole.
    let many: Vec<String> = (0..30).map(|at| format!("Beat line {at}")).collect();
    let names: Vec<&str> = many.iter().map(String::as_str).collect();
    let mut harness = harness(json!({"kind": "column", "children": [
        {"kind": "scroll", "max_height": 120, "children": [
            {"kind": "card", "title": "Beat", "children": texts(&names)}
        ]},
        {"kind": "card", "title": "Clip", "children": texts(&["Below"])}
    ]}));
    let below = harness.get_by_label("Below").rect();
    assert!(below.top() < 260.0, "{below:?}");
    harness.get_by_label("Beat line 29").scroll_to_me();
    harness.run_ok();
    let last = harness.get_by_label("Beat line 29").rect();
    assert!(last.bottom() < 260.0, "{last:?}");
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

#[test]
fn a_toolbar_row_on_a_scrolling_page_is_one_line_tall() {
    for alignment in ["start", "center", "end", "stretch"] {
        let compiled = compiled(json!({"kind": "column", "children": [
            {"kind": "row", "id": "bar", "align": alignment, "children": [
                {"kind": "button", "id": "go", "label": "Generate"},
                {"kind": "badge", "id": "state", "text": "Ready", "level": "ok"},
                {"kind": "progress", "id": "busy", "label": "Work"}
            ]},
            {"kind": "text", "text": "Below the bar"}
        ]}));
        let mut harness = super::bounds_tests::paged(&compiled, 900.0);
        harness.state_mut().view.apply(vec![value(
            "busy",
            "value",
            typed(PROGRESS, r#"{"value": 0}"#),
        )]);
        // A stretched row settles on its tallest child's height.
        harness.run_ok();
        let badge = harness.get_by_label("Ready").rect();
        assert!(badge.height() < 40.0, "{alignment}: badge {badge:?}");
        let bar = harness.get_by_label("Work 0%").rect();
        assert!(
            bar.width() <= crate::text::BAR_IN_ROW,
            "{alignment}: {bar:?}"
        );
        let button = harness.get_by_label("Generate").rect();
        let below = harness.get_by_label("Below the bar").rect();
        assert!(below.top() < button.top() + 80.0, "{alignment}: {below:?}");
    }
}

#[test]
fn a_stretched_row_stretches_to_its_tallest_child_and_follows_its_width() {
    let compiled = compiled(json!({"kind": "row", "align": "stretch", "children": [
        {"kind": "button", "label": "Short"},
        {"kind": "code", "text": "one\ntwo\nthree\nfour"}
    ]}));
    let mut harness = super::bounds_tests::paged(&compiled, 600.0);
    let short = harness.get_by_label("Short").rect();
    assert!(short.height() > 60.0, "{short:?}");
    harness.set_size(egui::vec2(500.0, 2400.0));
    harness.run_ok();
    let short = harness.get_by_label("Short").rect();
    assert!(short.height() > 60.0, "{short:?}");
}

#[test]
fn a_progress_in_a_column_takes_the_columns_width() {
    let compiled = compiled(json!({"kind": "progress", "id": "wide", "label": "Wide"}));
    let mut harness = super::bounds_tests::paged(&compiled, 900.0);
    harness.state_mut().view.apply(vec![value(
        "wide",
        "value",
        typed(PROGRESS, r#"{"value": 0}"#),
    )]);
    harness.run_ok();
    let bar = harness.get_by_label("Wide 0%").rect();
    assert!(bar.width() > crate::text::BAR_IN_ROW, "{bar:?}");
}

#[test]
fn a_side_by_side_split_on_a_scrolling_page_has_a_finite_height() {
    let compiled = compiled(json!({"kind": "column", "children": [
        {"kind": "text", "text": "Above"},
        {"kind": "split", "children": [
            {"kind": "video", "id": "left", "fill": true},
            {"kind": "split", "direction": "vertical", "children": [
                {"kind": "video", "id": "top", "fill": true},
                {"kind": "text", "text": "Detail"}
            ]}
        ]},
        {"kind": "text", "text": "After"}
    ]}));
    let harness = super::bounds_tests::paged(&compiled, 900.0);
    let surfaces = &harness.state().host.surfaces;
    let (left, top) = (surfaces["left"], surfaces["top"]);
    let above = harness.get_by_label("Above").rect();
    assert!(left.top() > above.bottom(), "{left:?}");
    assert!(left.bottom() <= 2400.0, "{left:?}");
    assert!(top.bottom() <= left.bottom() + 0.5, "{top:?} {left:?}");
    let after = harness.get_by_label("After").rect();
    assert!(after.top() >= left.bottom(), "{after:?}");
}
