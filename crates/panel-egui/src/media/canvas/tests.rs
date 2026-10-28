use egui::{Event, Role, vec2};
use egui_kittest::kittest::Queryable;
use panel_spec::slice::{ModelSlice, SlicePart};
use serde_json::json;

use super::*;
use crate::tests::{FakeHost, ViewBench, item, view_harness};

const KEY: &str = "art/hero";
const LABEL: &str = "Hero (hero.png)";

fn picture() -> ModelSlice {
    let mut one = item("art", "hero", json!({"title": "Hero"}));
    one.parts
        .push(SlicePart::made("content", "art/hero.png", "image/png"));
    ModelSlice::Asset {
        item: one,
        slot: "content".into(),
    }
}

fn bench() -> ViewBench {
    let mut bench = ViewBench::new(picture());
    let mut host = FakeHost::default();
    host.images.insert(KEY.into(), egui::TextureId::Managed(0));
    host.sizes.insert(KEY.into(), [200, 100]);
    bench.host = host;
    bench
}

#[test]
fn a_well_leaves_room_under_it_for_its_controls() {
    // No end to the room: the shape decides, up to the most.
    assert_eq!(well_height(800.0, 2.0, f32::INFINITY, true), 400.0);
    assert_eq!(well_height(2000.0, 1.0, f32::INFINITY, false), MAX_HEIGHT);
    // A room with an end keeps the controls under the well in view.
    assert_eq!(well_height(800.0, 1.0, 500.0, true), 500.0 - UNDER);
    // Sharing the room, it takes its share and what follows starts in view.
    assert_eq!(well_height(800.0, 1.0, 500.0, false), 500.0 * SHARED);
    // Never shorter than the least, however small the room.
    assert_eq!(well_height(800.0, 1.0, 100.0, true), MIN_HEIGHT);
    assert_eq!(well_height(100.0, 4.0, 900.0, false), MIN_HEIGHT);
}

fn harness(bench: ViewBench) -> egui_kittest::Harness<'static, ViewBench> {
    view_harness(ImageCanvas, bench, vec2(400.0, 500.0))
}

fn well(harness: &egui_kittest::Harness<'static, ViewBench>) -> Rect {
    harness.get_by_role_and_label(Role::Image, LABEL).rect()
}

/// The first response that reported something `pick` finds.
fn found<T>(
    harness: &egui_kittest::Harness<'static, ViewBench>,
    pick: impl Fn(&ViewResponse) -> Option<T>,
) -> Option<T> {
    harness.state().responses.iter().find_map(pick)
}

fn drag(harness: &mut egui_kittest::Harness<'static, ViewBench>, from: Pos2, to: Pos2) {
    crate::tests::media_panels::drag(harness, from, to);
}

#[test]
fn viewports_map_pixels_and_screen() {
    let well = Rect::from_min_size(pos2(0.0, 0.0), vec2(216.0, 116.0));
    let viewport = Viewport::new(well, [200, 100], [0.0, 0.0], 1.0);
    assert_eq!(
        viewport.shown,
        Rect::from_min_size(pos2(8.0, 8.0), vec2(200.0, 100.0))
    );
    assert_eq!(viewport.pixel(pos2(18.5, 8.0)), [10, 0]);
    assert_eq!(viewport.to_screen([10.0, 0.0]), pos2(18.0, 8.0));
    assert!(viewport.holds([0, 0]) && !viewport.holds([200, 0]) && !viewport.holds([-1, 0]));
    assert!(!viewport.holds([0, 100]) && !viewport.holds([0, -1]));
    assert_eq!(
        viewport.rect([10.2, 5.0], [2.0, 20.0]),
        Some(Region::Rect {
            x: 2.0,
            y: 5.0,
            w: 9.0,
            h: 15.0
        })
    );
    assert_eq!(viewport.rect([10.0, 5.0], [10.0, 20.0]), None);
    assert_eq!(viewport.rect([1.0, 5.0], [10.0, 5.0]), None);
    // Off the picture it is clamped.
    assert_eq!(
        viewport.rect([-50.0, -50.0], [500.0, 500.0]),
        Some(Region::Rect {
            x: 0.0,
            y: 0.0,
            w: 200.0,
            h: 100.0
        })
    );
    let zoomed = Viewport::new(well, [200, 100], [10.0, 0.0], 2.0);
    assert_eq!(zoomed.shown.width(), 400.0);
    assert_eq!(tool(&json!({"tool": "fill"})), "fill");
    assert_eq!(tool(&serde_json::Value::Null), "");
}

#[test]
fn a_picture_shows_fitted_with_its_size_and_no_controls_when_view_only() {
    let harness = harness(bench());
    well(&harness);
    assert!(harness.query_by_label("200 x 100 px").is_some());
    assert!(harness.query_by_label(ZOOM_IN).is_none());
    assert!(harness.state().responses.iter().all(ViewResponse::is_idle));
}

#[test]
fn empty_pending_missing_and_wrong_slices_say_so() {
    let harness = harness(ViewBench::new(ModelSlice::Pending));
    assert!(harness.query_by_label("Working on it...").is_some());
    let harness = harness_of(ModelSlice::Collection { items: vec![] });
    assert!(
        harness
            .query_by_label("view.image_canvas cannot show a list of items")
            .is_some()
    );
    let ModelSlice::Asset { item, .. } = picture() else {
        unreachable!()
    };
    let harness = harness_of(ModelSlice::Asset {
        item: item.clone(),
        slot: "other".into(),
    });
    assert!(harness.query_all_by_label(NO_PICTURE).next().is_some());
    // Made, but no texture yet: loading.
    let harness = harness_of(picture());
    assert!(harness.query_by_label(LOADING).is_some());
    // Not made yet.
    let mut unmade = item;
    unmade.parts[0].status = panel_spec::slice::PartStatus::Missing;
    let harness = harness_of(ModelSlice::Item { item: unmade });
    assert!(harness.query_all_by_label(NO_PICTURE).next().is_some());
}

fn harness_of(slice: ModelSlice) -> egui_kittest::Harness<'static, ViewBench> {
    harness(ViewBench::new(slice))
}

#[test]
fn the_zoom_buttons_and_a_pinch_report_zoom_and_fit() {
    let mut bench = bench();
    bench.needs.navigate = true;
    let mut harness = harness(bench);
    for label in [ZOOM_OUT, ZOOM_IN, FIT] {
        harness.get_by_label(label).click();
        harness.run_ok();
    }
    let zooms: Vec<f32> = harness
        .state()
        .responses
        .iter()
        .filter_map(|r| r.zoom)
        .collect();
    assert!(zooms.contains(&ZOOM_STEP) && zooms.contains(&(1.0 / ZOOM_STEP)));
    assert!(found(&harness, |r| r.fit.then_some(())).is_some());
    let center = well(&harness).center();
    harness.hover_at(center);
    harness.run_ok();
    harness.input_mut().events.push(Event::Zoom(1.5));
    harness.run_ok();
    assert!(found(&harness, |r| r.zoom.filter(|z| *z == 1.5)).is_some());
}

#[test]
fn a_drag_pans_when_only_navigation_is_wanted_and_a_secondary_drag_always_does() {
    let mut bench = bench();
    bench.needs.navigate = true;
    let mut harness = harness(bench);
    let center = well(&harness).center();
    drag(&mut harness, center, center + vec2(30.0, 0.0));
    assert!(found(&harness, |r| r.pan).is_some());
    harness.state_mut().responses.clear();
    let button = |pressed| Event::PointerButton {
        pos: center,
        button: PointerButton::Secondary,
        pressed,
        modifiers: Default::default(),
    };
    harness.hover_at(center);
    harness.input_mut().events.push(button(true));
    harness.run_ok();
    for step in 1..=3 {
        harness.hover_at(center + vec2(10.0 * step as f32, 5.0));
        harness.run_ok();
    }
    harness.input_mut().events.push(button(false));
    harness.run_ok();
    assert!(found(&harness, |r| r.pan).is_some());
    assert!(found(&harness, |r| r.region.clone()).is_none());
}

#[test]
fn with_nothing_attached_a_drag_reports_nothing() {
    let mut harness = harness(bench());
    let center = well(&harness).center();
    drag(&mut harness, center, center + vec2(30.0, 10.0));
    assert!(harness.state().responses.iter().all(ViewResponse::is_idle));
}

#[test]
fn a_region_drag_reports_a_rectangle_in_pixels_and_the_selection_is_drawn() {
    let mut bench = bench();
    bench.needs.region = true;
    bench.region = Some(Region::Rect {
        x: 0.0,
        y: 0.0,
        w: 10.0,
        h: 10.0,
    });
    let mut harness = harness(bench);
    let center = well(&harness).center();
    drag(&mut harness, center, center + vec2(40.0, 20.0));
    let Some(Region::Rect { w, h, .. }) = found(&harness, |r| r.region.clone()) else {
        panic!("a rectangle");
    };
    assert!(w > 1.0 && h > 1.0);
    // A region that is not an area draws nothing, and is fine.
    harness.state_mut().region = Some(Region::TimeRange {
        start_ms: 0,
        end_ms: 1,
    });
    harness.run_ok();
}

#[test]
fn painting_strokes_and_taps_follow_the_tool_in_hand() {
    let mut bench = bench();
    bench.needs.paint = true;
    bench.needs.region = true;
    bench.state = json!({"color": "#ff0000", "size": 3});
    let mut harness = harness(bench);
    let center = well(&harness).center();
    // No tool chosen: the pencil.
    drag(&mut harness, center, center + vec2(30.0, 0.0));
    let stroke = found(&harness, |r| r.stroke.clone()).expect("a stroke");
    assert!(stroke.len() > 2);
    assert!(found(&harness, |r| r.region.clone()).is_none());
    for tool in ["fill", "picker", "eraser"] {
        harness.state_mut().responses.clear();
        harness.state_mut().state = json!({ "tool": tool });
        harness.run_ok();
        harness.get_by_role_and_label(Role::Image, LABEL).click();
        harness.run_ok();
        assert!(found(&harness, |r| r.tap).is_some(), "{tool} taps");
    }
    // Select hands drags back to the region.
    harness.state_mut().state = json!({"tool": "select"});
    harness.run_ok();
    drag(&mut harness, center, center + vec2(30.0, 20.0));
    assert!(found(&harness, |r| r.region.clone()).is_some());
    // A tap off the picture is not on it.
    harness.state_mut().responses.clear();
    harness.state_mut().state = json!({"tool": "fill"});
    harness.run_ok();
    let edge = well(&harness).left_top() + vec2(2.0, 2.0);
    harness.hover_at(edge);
    harness.run_ok();
    harness.drag_at(edge);
    harness.run_ok();
    harness.drop_at(edge);
    harness.run_ok();
    assert!(found(&harness, |r| r.tap).is_none());
}

#[test]
fn a_drag_off_the_picture_selects_nothing() {
    let mut bench = bench();
    bench.needs.region = true;
    bench.state = json!({"zoom": 0.5});
    let mut harness = harness(bench);
    let rect = well(&harness);
    let top = pos2(rect.center().x - 30.0, rect.top() + 12.0);
    drag(&mut harness, top, top + vec2(60.0, 0.0));
    assert!(found(&harness, |r| r.region.clone()).is_none());
}

#[test]
fn badges_count_the_layers_and_say_when_the_file_changed() {
    let mut bench = bench();
    let ModelSlice::Asset { item, .. } = &mut bench.slice else {
        unreachable!()
    };
    let layer = |id: &str| panel_spec::slice::LayerInfo {
        id: id.into(),
        kind: panel_spec::slice::LayerKind::Strokes,
        actor: panel_spec::Actor::User,
        visible: false,
        payload: serde_json::Value::Null,
    };
    item.parts[0].working = Some(panel_spec::slice::WorkingInfo {
        layers: vec![layer("a"), layer("b")],
        ..Default::default()
    });
    let shown = harness(bench);
    assert!(shown.query_by_label("Unsaved edits: 2 layers").is_some());
    let mut stale = self::bench();
    let ModelSlice::Asset { item, .. } = &mut stale.slice else {
        unreachable!()
    };
    item.parts[0].status = panel_spec::slice::PartStatus::Stale;
    let shown = harness(stale);
    assert!(shown.query_by_label(STALE).is_some());
    assert!(shown.query_by_label_contains("Unsaved").is_none());
}
