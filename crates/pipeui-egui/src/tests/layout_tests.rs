//! Layout elements: column, row, grid, card, split, scroll, tabs, divider.

use egui_kittest::kittest::Queryable;
use pipeui_core::payload::Payload;
use pipeui_core::wellknown::PROGRESS;
use serde_json::json;

use super::*;
use crate::layout::{align, columns_that_fit, finite_or, row_gap, stack_gap, tab_index};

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
        let mut harness = super::editing::piped(
            json!({"kind": "column", "id": "col", "gap": 4, "align": alignment, "children": [
                {"kind": "row", "align": alignment, "wrap": true, "children": texts(&["One", "Two"])},
                {"kind": "text", "text": "Three"}
            ]}),
            &["col.click"],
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
    harness.get_by_label("Status").click();
    harness.run_ok();
    assert!(harness.query_by_label("Inside").is_none());
    harness.get_by_label("Folded").click();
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
    // The divider is mid-way between the panes, a group gap from each.
    let handle = egui::pos2(right.left() - gutter() / 2.0, left.center().y);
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
    let handle = egui::pos2(top.center().x, bottom.top() - gutter() / 2.0);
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

/// The space a split sets between its panes.
fn gutter() -> f32 {
    crate::layout::HANDLE + 2.0 * Theme::default().group_gap
}

fn el(ui: Value) -> pipeui_core::doc::Element {
    compiled(ui).doc.ui
}

#[test]
fn the_spacing_scale_climbs_from_label_to_section() {
    for theme in [Theme::dark(), Theme::light()] {
        assert!(theme.label_gap < theme.gap);
        assert!(theme.gap < theme.field_gap);
        assert!(theme.field_gap <= theme.group_gap);
        assert!(theme.group_gap <= theme.section_gap);
        assert!(theme.card_padding >= theme.group_gap);
    }
}

#[test]
fn stacked_blocks_canvases_and_headers_get_more_room_than_lines() {
    let theme = Theme::default();
    let line = el(json!({"kind": "text", "text": "a"}));
    let card = el(json!({"kind": "card", "children": []}));
    let canvas = el(json!({"kind": "raster", "size": "4x4"}));
    let header = el(json!({"kind": "row", "children": [
        {"kind": "text", "text": "Pictures", "style": "title"},
        {"kind": "button", "label": "New"}
    ]}));
    let toolbar = el(json!({"kind": "row", "children": [
        {"kind": "button", "label": "New"}
    ]}));
    assert_eq!(stack_gap(&line, &line, 8.0, &theme), 8.0);
    assert_eq!(stack_gap(&line, &toolbar, 8.0, &theme), 8.0);
    assert_eq!(stack_gap(&line, &canvas, 8.0, &theme), theme.group_gap);
    assert_eq!(stack_gap(&card, &line, 8.0, &theme), theme.section_gap);
    assert_eq!(stack_gap(&line, &card, 8.0, &theme), theme.section_gap);
    assert_eq!(stack_gap(&header, &line, 8.0, &theme), theme.section_gap);
    // A layout that asks for more keeps it.
    assert_eq!(stack_gap(&card, &line, 32.0, &theme), 32.0);
}

#[test]
fn a_row_keeps_kin_close_and_sets_groups_apart() {
    let theme = Theme::default();
    assert_eq!(row_gap("button", "button", 8.0, &theme), 8.0);
    assert_eq!(row_gap("button", "badge", 8.0, &theme), theme.group_gap);
    assert_eq!(row_gap("segmented", "button", 4.0, &theme), theme.group_gap);
    let mut harness = harness(json!({"kind": "row", "children": [
        {"kind": "button", "label": "Undo"},
        {"kind": "button", "label": "Redo"},
        {"kind": "badge", "text": "Saved", "level": "ok"}
    ]}));
    let undo = harness.get_by_label("Undo").rect();
    let redo = harness.get_by_label("Redo").rect();
    let saved = harness.get_by_label("Saved").rect();
    assert!((redo.left() - undo.right() - theme.gap).abs() < 1.0);
    assert!((saved.left() - redo.right() - theme.group_gap).abs() < 1.0);
    // One line of controls and a status sit on a common centre line.
    assert!((undo.center().y - saved.center().y).abs() < 1.0);
    harness.run_ok();
}

#[test]
fn a_card_sets_its_body_a_field_gap_under_its_title() {
    let theme = Theme::default();
    let mut harness = harness(json!({"kind": "card", "title": "Entries", "children": [
        {"kind": "text", "text": "Body"}
    ]}));
    let title = harness.get_by_label("Entries").rect();
    let body = harness.get_by_label("Body").rect();
    assert!(body.top() - title.bottom() >= theme.field_gap - 1.0);
    harness.run_ok();
}

#[test]
fn columns_that_fit_drops_columns_rather_than_narrowing_cells() {
    // Room for three cells of 160 with 8 between: 3 * 160 + 2 * 8 = 496.
    assert_eq!(columns_that_fit(4, 496.0, 8.0, 160.0), 3);
    assert_eq!(columns_that_fit(4, 495.0, 8.0, 160.0), 2);
    assert_eq!(columns_that_fit(4, 2000.0, 8.0, 160.0), 4);
    // Always one, however narrow.
    assert_eq!(columns_that_fit(4, 40.0, 8.0, 160.0), 1);
    assert_eq!(columns_that_fit(0, 400.0, 8.0, 160.0), 1);
}

#[test]
fn a_narrow_grid_wraps_to_fewer_columns() {
    let ui = json!({"kind": "grid", "columns": 4, "children": texts(&["A", "B", "C", "D"])});
    let wide = sized(
        PanelView::new(&compiled(ui.clone())),
        StandaloneHost::default(),
        egui::vec2(800.0, 400.0),
    );
    let (a, b, c) = (
        wide.get_by_label("A").rect(),
        wide.get_by_label("B").rect(),
        wide.get_by_label("C").rect(),
    );
    assert!(b.left() > a.right() && c.top() < a.bottom());
    let mut narrow = sized(
        PanelView::new(&compiled(ui)),
        StandaloneHost::default(),
        egui::vec2(360.0, 400.0),
    );
    let (a, c, d) = (
        narrow.get_by_label("A").rect(),
        narrow.get_by_label("C").rect(),
        narrow.get_by_label("D").rect(),
    );
    // Two columns of cells at least 160 wide: C starts the second row.
    assert!(c.top() > a.bottom() && (c.left() - a.left()).abs() < 1.0);
    assert!(d.left() > c.right());
    narrow.run_ok();
    // A grid names its own narrowest cell.
    let one = sized(
        PanelView::new(&compiled(
            json!({"kind": "grid", "columns": 4, "min_cell": 300, "children": texts(&["A", "B"])}),
        )),
        StandaloneHost::default(),
        egui::vec2(360.0, 400.0),
    );
    let (a, b) = (one.get_by_label("A").rect(), one.get_by_label("B").rect());
    assert!(b.top() > a.bottom());
}

#[test]
fn a_split_sets_a_group_gap_either_side_of_its_divider() {
    let theme = Theme::default();
    let harness = harness(
        json!({"kind": "split", "id": "s", "ratio": 0.5, "children": texts(&["Left", "Right"])}),
    );
    let left = harness.get_by_label("Left").rect();
    let right = harness.get_by_label("Right").rect();
    // The panes start a gutter apart, wherever the text ends.
    let half = (800.0 - gutter()) * 0.5;
    assert!((right.left() - left.left() - half - gutter()).abs() < 12.0);
    assert!(right.left() - left.right() >= gutter() - 1.0);
    assert!(theme.group_gap > 0.0);
}

#[test]
fn a_split_too_narrow_for_its_panes_stacks_them() {
    let ui = json!({"kind": "split", "ratio": 0.25, "children": texts(&["Side", "Main"])});
    let wide = harness(ui.clone());
    let (side, main) = (
        wide.get_by_label("Side").rect(),
        wide.get_by_label("Main").rect(),
    );
    assert!(main.left() > side.right() && (main.top() - side.top()).abs() < 1.0);
    // 25% of what is left of 360 is under the narrowest a pane gets.
    let narrow = sized(
        PanelView::new(&compiled(ui)),
        StandaloneHost::default(),
        egui::vec2(360.0, 400.0),
    );
    let (side, main) = (
        narrow.get_by_label("Side").rect(),
        narrow.get_by_label("Main").rect(),
    );
    assert!(main.top() > side.bottom());
    assert!((main.left() - side.left()).abs() < 1.0);
}

#[test]
fn a_heading_sits_close_to_what_it_titles_and_apart_from_what_came_before() {
    let theme = Theme::default();
    let line = el(json!({"kind": "text", "text": "a"}));
    let heading = el(json!({"kind": "text", "text": "Editing", "style": "heading"}));
    assert_eq!(stack_gap(&line, &heading, 8.0, &theme), theme.section_gap);
    assert_eq!(stack_gap(&heading, &line, 8.0, &theme), theme.field_gap);
}

#[test]
fn a_row_wraps_a_control_to_the_next_line_rather_than_clipping_it() {
    let buttons: Vec<Value> = (0..9)
        .map(|at| json!({"kind": "button", "label": format!("Button {at}")}))
        .collect();
    let mut harness = sized(
        PanelView::new(&compiled(json!({"kind": "row", "children": buttons}))),
        StandaloneHost::default(),
        egui::vec2(300.0, 400.0),
    );
    harness.run_ok();
    for at in 0..9 {
        let rect = harness.get_by_label(&format!("Button {at}")).rect();
        assert!(rect.right() <= 300.0 + 0.5, "{at}: {rect:?}");
    }
}
