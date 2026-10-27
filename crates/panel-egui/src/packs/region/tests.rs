use std::collections::BTreeMap;

use egui_kittest::kittest::Queryable;
use serde_json::json;

use super::*;
use crate::tests::{FakeHost, pack_cx, ui_harness};
use crate::theme::Theme;

#[test]
fn regions_read_in_words() {
    let said = [
        Region::Rect {
            x: 10.0,
            y: 20.0,
            w: 120.0,
            h: 80.0,
        },
        Region::Mask {
            width: 1,
            height: 1,
            runs: vec![1],
        },
        Region::CellRange {
            row0: 0,
            col0: 1,
            row1: 2,
            col1: 3,
        },
        Region::TextRange { start: 3, end: 9 },
        Region::TimeRange {
            start_ms: 1000,
            end_ms: 2500,
        },
        Region::Subset {
            items: vec!["a".into()],
        },
        Region::NodeSet {
            nodes: vec!["a".into(), "b".into()],
        },
    ]
    .iter()
    .map(describe)
    .collect::<Vec<_>>();
    assert_eq!(
        said,
        [
            "Selected area: 120 x 80 px at 10, 20",
            "Selected area: a painted mask",
            "Selected cells: rows 1-3, columns 2-4",
            "Selected text: characters 3-9",
            "Selected time: 0:01.0 to 0:02.5",
            "Selected: 1 items",
            "Selected: 2 nodes",
        ]
    );
    for shape in [
        None,
        Some(RegionShape::Rect),
        Some(RegionShape::Mask),
        Some(RegionShape::CellRange),
        Some(RegionShape::TimeRange),
        Some(RegionShape::TextRange),
        Some(RegionShape::Subset),
        Some(RegionShape::NodeSet),
    ] {
        assert!(
            whole(shape).contains("applies to the whole") || whole(shape).contains("everything")
        );
    }
}

#[test]
fn a_dragged_region_is_written_to_its_selection_and_nothing_else_is() {
    let theme = Theme::default();
    let host = FakeHost::default();
    let decls = BTreeMap::new();
    let attached =
        PackRef::from_value(json!({"pack": "ctl.select_region", "into": "region"})).unwrap();
    let cx = pack_cx(&theme, &host, &attached, &decls, None);
    let mut state = ViewState::default();
    let quiet = SelectRegion.handle_input(
        &cx,
        &mut state,
        &ModelSlice::Pending,
        &ViewResponse::default(),
    );
    assert!(quiet.is_empty());
    let dragged = ViewResponse {
        region: Some(Region::TextRange { start: 0, end: 2 }),
        ..ViewResponse::default()
    };
    let out = SelectRegion.handle_input(&cx, &mut state, &ModelSlice::Pending, &dragged);
    assert_eq!(out.selection_writes[0].name, "region");
    assert!(out.mutations.is_empty());
    let mut needs = ViewNeeds::default();
    SelectRegion.configure(&attached, &mut needs);
    assert!(needs.region);
}

#[test]
fn a_region_pack_with_no_selection_named_draws_nothing() {
    let _harness = ui_harness((), egui::vec2(300.0, 100.0), |ui, _| {
        let theme = Theme::default();
        let host = FakeHost::default();
        let decls = BTreeMap::new();
        let attached = PackRef::new("ctl.select_region");
        let cx = pack_cx(&theme, &host, &attached, &decls, None);
        let mut state = ViewState::default();
        let out = SelectRegion.affordances(ui, &cx, &mut state, &ModelSlice::Pending);
        assert!(out.is_empty());
    });
    // With one, and nothing selected, it says the whole applies.
    let harness = ui_harness((), egui::vec2(400.0, 100.0), |ui, _| {
        let theme = Theme::default();
        let host = FakeHost::default();
        let decls = BTreeMap::new();
        let attached =
            PackRef::from_value(json!({"pack": "ctl.select_region", "into": "cells"})).unwrap();
        let cx = pack_cx(&theme, &host, &attached, &decls, None);
        let mut state = ViewState::default();
        SelectRegion.affordances(ui, &cx, &mut state, &ModelSlice::Pending);
    });
    assert!(harness.query_by_label(whole(None)).is_some());
}
