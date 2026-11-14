use egui::{Event, Role, vec2};
use egui_kittest::kittest::Queryable;
use panel_spec::slice::{ModelSlice, SlicePart};
use serde_json::json;

use super::*;
use crate::tests::contracts::{SET, SHEET, spec, tile_set};
use crate::tests::{FakeHost, ViewBench, item, view_harness};
use crate::view::ViewHost;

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
    assert_eq!(well_height(800.0, 1.0, 500.0, true), 500.0 - FILLED_UNDER);
    // Alone in it, a wide picture's well is as tall as the room leaves,
    // past the most the shape would get, not a strip with blank under it.
    assert_eq!(well_height(800.0, 4.0, 900.0, true), 900.0 - FILLED_UNDER);
    // Sharing the room, it takes its share and what follows starts in view.
    assert_eq!(well_height(800.0, 1.0, 500.0, false), 500.0 * SHARED);
    // Filling a short room, it shrinks to keep what is pinned under it
    // in view, down to its least filled height.
    assert_eq!(well_height(800.0, 1.0, 200.0, true), 200.0 - FILLED_UNDER);
    assert_eq!(well_height(800.0, 1.0, 100.0, true), MIN_FILLED);
    // Never shorter than the least, however small the room.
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
fn a_small_picture_is_fitted_at_a_whole_scale_on_whole_points() {
    // Live run 11's 128 x 64 sheet in a well 96 high was drawn 1.25
    // times: its pixels came out one and two points wide, unevenly.
    let well = Rect::from_min_size(pos2(372.5, 235.0), vec2(413.0, 96.0));
    let viewport = Viewport::new(well, [128, 64], [0.0, 0.0], 1.0);
    assert_eq!(viewport.shown.size(), vec2(128.0, 64.0));
    assert_eq!(viewport.shown.min, viewport.shown.min.round());
    assert!(well.contains_rect(viewport.shown));
    // Room for twice its size: twice, never 2.4 times.
    let well = Rect::from_min_size(pos2(0.0, 0.0), vec2(420.0, 170.0));
    let viewport = Viewport::new(well, [128, 64], [0.0, 0.0], 1.0);
    assert_eq!(viewport.shown.size(), vec2(256.0, 128.0));
    // A picture larger than its well is shrunk to fit, as before.
    let well = Rect::from_min_size(pos2(0.0, 0.0), vec2(216.0, 116.0));
    let viewport = Viewport::new(well, [2048, 1024], [0.0, 0.0], 1.0);
    assert_eq!(viewport.shown.size(), vec2(200.0, 100.0));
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
    // Out of date only for what its item asks now: nothing changed
    // outside, so no badge says it did.
    let mut unmet = self::bench();
    let ModelSlice::Asset { item, .. } = &mut unmet.slice else {
        unreachable!()
    };
    item.parts[0].status = panel_spec::slice::PartStatus::Stale;
    let slot = item.parts[0].slot.clone();
    let mut spec = spec(
        panel_spec::contract::Contract::Image,
        json!({"width": 64, "height": 64}),
    );
    spec.unmet = vec![panel_spec::contract::ContractError::new(
        "",
        "64x64 pixels",
        "32x32",
    )];
    item.specs.insert(slot, spec);
    let shown = harness(unmet);
    assert!(shown.query_by_label(STALE).is_none());
}

const FROG: &str = "hero/frog";
const FROG_PART: &str = "hero/frog@sprite";
const SHEET_LABEL: &str = "Frog (frog.png)";

/// A frog as its artist writes it (live run 7's): its index, its key pose,
/// then its 128 x 64 sheet, idle on the top row and hop below.
fn frog() -> ViewBench {
    let mut one = item("hero", "frog", json!({"title": "Frog"}));
    let mut index = SlicePart::made("sprite", "art/frog.json", "application/json");
    index.value = Some(json!({
        "frame_size": "32x32",
        "fps": 8,
        "sheet": "frog.png",
        "key": "frog-key.png",
        "states": [
            {"name": "idle", "frames": [{"x": 0, "y": 0}, {"x": 32, "y": 0},
                                        {"x": 64, "y": 0}, {"x": 96, "y": 0}]},
            {"name": "hop", "frames": [{"x": 0, "y": 32}, {"x": 32, "y": 32}]},
        ],
    }));
    one.parts.push(index);
    for file in ["art/frog-key.png", "art/frog.png"] {
        one.parts.push(SlicePart::made("sprite", file, "image/png"));
    }
    let states = json!([{"name": "idle", "frames": 4}, {"name": "hop", "frames": 2}]);
    one.specs.insert(
        "sprite".into(),
        spec(
            panel_spec::contract::Contract::SpriteAnimation,
            json!({"frame_size": "32x32", "fps": 8, "states": states}),
        ),
    );
    let mut bench = ViewBench::new(ModelSlice::Asset {
        item: one,
        slot: "sprite".into(),
    });
    bench
        .host
        .images
        .insert(FROG.into(), egui::TextureId::Managed(0));
    bench.host.sizes.insert(FROG.into(), [128, 64]);
    bench
}

/// Where the sheet's pixel `at` is on screen.
fn on_sheet(harness: &egui_kittest::Harness<'static, ViewBench>, at: [f64; 2]) -> Pos2 {
    let well = harness
        .get_by_role_and_label(Role::Image, SHEET_LABEL)
        .rect();
    Viewport::new(well, [128, 64], [0.0, 0.0], 1.0).to_screen(at)
}

/// Press and let go at `at`, as a click.
fn click_on(harness: &mut egui_kittest::Harness<'static, ViewBench>, at: Pos2) {
    harness.hover_at(at);
    harness.run_ok();
    harness.drag_at(at);
    harness.run_ok();
    harness.drop_at(at);
    harness.run_ok();
}

#[test]
fn an_animated_part_s_canvas_opens_on_its_sheet_not_its_key_pose() {
    // Live run 7: the key pose is listed first in the part, and the canvas
    // opened on it.
    let harness = harness(frog());
    assert!(
        harness
            .query_by_role_and_label(Role::Image, SHEET_LABEL)
            .is_some()
    );
    assert!(harness.query_by_label_contains("2 of 2").is_some());
    // A file picked is shown, the key pose too.
    let mut picked = frog();
    crate::view::pick(&mut picked.state, FROG, 0);
    let harness = self::harness(picked);
    assert!(
        harness
            .query_by_role_and_label(Role::Image, "Frog (frog-key.png)")
            .is_some()
    );
}

#[test]
fn a_cell_clicked_on_the_raw_sheet_picks_its_state_and_frame() {
    let mut harness = harness(frog());
    // Hop's second frame: x 32-64, y 32-64.
    let at = on_sheet(&harness, [48.0, 48.0]);
    click_on(&mut harness, at);
    let pick = crate::view::frame_picked(&harness.state().state, FROG_PART);
    assert_eq!(
        pick,
        Some(FramePick {
            state: "hop".into(),
            frame: Some(1)
        })
    );
    // Past every cell, nothing more is picked.
    let off = on_sheet(&harness, [127.0, 63.0]);
    click_on(&mut harness, off);
    let still = crate::view::frame_picked(&harness.state().state, FROG_PART);
    assert_eq!(still.and_then(|pick| pick.frame), Some(1));
}

#[test]
fn with_a_brush_in_hand_or_no_grid_a_click_picks_no_cell() {
    let mut painting = frog();
    painting.needs.paint = true;
    let mut plain = frog().props(json!({"grid": false}));
    plain.needs.paint = false;
    for bench in [painting, plain] {
        let mut harness = harness(bench);
        let at = on_sheet(&harness, [48.0, 48.0]);
        click_on(&mut harness, at);
        assert_eq!(
            crate::view::frame_picked(&harness.state().state, FROG_PART),
            None
        );
    }
}

#[test]
fn the_state_picked_of_the_part_is_ringed_on_its_sheet() {
    let mut bench = frog();
    let pick = FramePick {
        state: "idle".into(),
        frame: Some(2),
    };
    crate::view::pick_frame(&mut bench.state, FROG_PART, &pick);
    let harness = harness(bench);
    // Drawn, and the pick kept as it was.
    assert_eq!(
        crate::view::frame_picked(&harness.state().state, FROG_PART),
        Some(pick)
    );
    // The key pose, a file of the part but not its sheet, has no cells.
    let ModelSlice::Asset { item, .. } = frog().slice else {
        unreachable!()
    };
    assert!(sheet_cells(&item, &item.parts[1], None).is_none());
    let (key, states) = sheet_cells(&item, &item.parts[2], Some([128, 64]))
        .unwrap()
        .unwrap();
    assert_eq!((key.as_str(), states.len()), (FROG_PART, 2));
    // An index that doesn't hold to its spec is its problems.
    let mut empty = item.clone();
    empty.parts[0].value = Some(json!({"sheet": "frog.png", "states": []}));
    assert!(sheet_cells(&empty, &empty.parts[2], None).unwrap().is_err());
    // An index that names no sheet has none.
    empty.parts[0].value = Some(json!({"states": [{"name": "idle", "frames": 1}]}));
    assert!(sheet_cells(&empty, &empty.parts[2], None).is_none());
    assert_eq!(cell_at(&states, [200, 0]), None);
}

/// The rectangles drawn exactly over `rect`, as `(fill, stroke)`.
fn drawn_over(
    harness: &egui_kittest::Harness<'static, ViewBench>,
    rect: Rect,
) -> Vec<(egui::Color32, Stroke)> {
    harness
        .output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(shape) => {
                let same = (shape.rect.min - rect.min).length() < 0.5
                    && (shape.rect.max - rect.max).length() < 0.5;
                same.then_some((shape.fill, shape.stroke))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn the_picked_frame_is_outlined_stronger_than_its_state_with_its_art_left_readable() {
    // Live run 7's beetle: the picked frame was washed over in the accent,
    // hiding the art it picked.
    let mut bench = frog();
    let pick = FramePick {
        state: "idle".into(),
        frame: Some(2),
    };
    crate::view::pick_frame(&mut bench.state, FROG_PART, &pick);
    let harness = harness(bench);
    let cell = |at: [f64; 2]| {
        Rect::from_min_max(
            on_sheet(&harness, at),
            on_sheet(&harness, [at[0] + 32.0, at[1] + 32.0]),
        )
    };
    let widest = |rect: Rect| {
        drawn_over(&harness, rect)
            .iter()
            .map(|(_, stroke)| stroke.width)
            .fold(0.0_f32, f32::max)
    };
    let tint = |rect: Rect| {
        drawn_over(&harness, rect)
            .iter()
            .map(|(fill, _)| fill.a())
            .max()
            .unwrap_or(0)
    };
    // Idle's other frames are ringed; the picked one stands out from them.
    let (picked, ringed) = (cell([64.0, 0.0]), cell([0.0, 0.0]));
    assert!(widest(ringed) > 0.0);
    assert!(
        widest(picked) >= widest(ringed) + 1.0,
        "picked {} vs ringed {}",
        widest(picked),
        widest(ringed)
    );
    // At most a very light tint over the art.
    assert!(tint(picked) <= 20, "tint alpha {}", tint(picked));
    assert_eq!(tint(ringed), 0);
}

#[test]
fn an_index_that_does_not_hold_to_its_spec_is_shown_invalid_over_its_sheet() {
    let mut bench = frog();
    let ModelSlice::Asset { item, .. } = &mut bench.slice else {
        unreachable!()
    };
    // Live run 7's index, its frames counted: not its contract's shape.
    item.parts[0].value = Some(json!({"frame_size": "32x32", "fps": 8, "sheet": "frog.png",
        "states": [{"name": "idle", "frames": 4}, {"name": "hop", "frames": 2}]}));
    let mut harness = harness(bench);
    assert!(
        harness
            .query_by_label(crate::media::frames::INVALID_SPRITE)
            .is_some()
    );
    // The sheet is still shown, its cells unmarked: a click picks none.
    let at = on_sheet(&harness, [48.0, 48.0]);
    click_on(&mut harness, at);
    assert_eq!(
        crate::view::frame_picked(&harness.state().state, FROG_PART),
        None
    );
}

/// The set's sheet on a canvas, `size` big.
fn sheet_bench(size: [u32; 2]) -> ViewBench {
    let mut bench = ViewBench::new(ModelSlice::Asset {
        item: tile_set(),
        slot: SHEET.into(),
    });
    let mut host = FakeHost::default();
    host.images
        .insert(format!("{SET}@{SHEET}"), egui::TextureId::Managed(0));
    host.sizes.insert(format!("{SET}@{SHEET}"), size);
    bench.host = host;
    bench
}

#[test]
fn a_tile_sheet_is_cut_by_its_spec_only_when_it_is_its_grid() {
    let harness = harness(sheet_bench([128, 16]));
    assert!(
        harness
            .query_by_label_contains("128 x 16 px, 8 tiles of 16 x 16")
            .is_some()
    );
    // Live run 14's 4646 x 468 strip for a 128 x 16 spec: never cut by
    // whatever fits.
    let harness = self::harness(sheet_bench([4646, 468]));
    assert!(
        harness
            .query_by_label_contains("4646 x 468 px, not its spec's 128 x 16 grid")
            .is_some()
    );
    assert!(harness.query_by_label_contains("tiles of").is_none());
    // A sheet of two rows is cut in both.
    let mut tall = sheet_bench([64, 32]);
    let ModelSlice::Asset { item, .. } = &mut tall.slice else {
        unreachable!()
    };
    let mut two_rows = crate::tests::contracts::sheet_spec();
    two_rows["columns"] = json!(4);
    item.specs.insert(
        SHEET.into(),
        spec(panel_spec::contract::Contract::TileSheet, two_rows),
    );
    let harness = self::harness(tall);
    assert!(
        harness
            .query_by_label_contains("64 x 32 px, 8 tiles of 16 x 16")
            .is_some()
    );
    // A picture with no tile sheet spec is a picture.
    let mut plain = sheet_bench([128, 16]);
    let ModelSlice::Asset { item, .. } = &mut plain.slice else {
        unreachable!()
    };
    item.specs.clear();
    let harness = self::harness(plain);
    assert!(harness.query_by_label("128 x 16 px").is_some());
}

#[test]
fn a_slot_of_several_pictures_picks_which_one_it_shows() {
    let mut one = item("art", "tiles", json!({"title": "Tiles"}));
    for name in ["a", "b", "c"] {
        let path = format!("art/{name}.png");
        one.parts.push(SlicePart::made("tiles", &path, "image/png"));
    }
    let mut bench = ViewBench::new(ModelSlice::Asset {
        item: one,
        slot: "tiles".into(),
    });
    let mut host = FakeHost::default();
    // The third has no picture yet: its thumb is a well.
    for address in ["tiles", "tiles#2"] {
        host.images
            .insert(format!("art/tiles@{address}"), egui::TextureId::Managed(1));
    }
    bench.host = host;
    let mut harness = harness(bench);
    harness.get_by_label("b.png").click();
    harness.run_ok();
    assert_eq!(crate::view::picked(&harness.state().state, "art/tiles"), 1);
    assert!(
        harness
            .query_by_role_and_label(Role::Image, "Tiles (b.png)")
            .is_some()
    );
}

#[test]
fn the_row_of_a_slots_pictures_draws_each_at_its_own_shape() {
    // A wide picture's thumb is a strip across its square, not stretched
    // to fill it.
    let mut one = item("art", "tiles", json!({"title": "Tiles"}));
    for name in ["a", "b"] {
        one.parts.push(SlicePart::made(
            "tiles",
            &format!("art/{name}.png"),
            "image/png",
        ));
    }
    let mut bench = ViewBench::new(ModelSlice::Asset {
        item: one,
        slot: "tiles".into(),
    });
    let wide = egui::TextureId::Managed(5);
    let mut host = FakeHost::default();
    host.images.insert("art/tiles@tiles#2".into(), wide);
    host.sizes.insert("art/tiles@tiles#2".into(), [64, 32]);
    bench.host = host;
    let harness = harness(bench);
    let thumbs: Vec<Rect> = crate::tests::pictured(&harness.output().shapes, wide)
        .into_iter()
        .filter(|rect| rect.width() <= FILE_THUMB + 0.5)
        .collect();
    assert_eq!(thumbs.len(), 1, "{thumbs:?}");
    assert!((thumbs[0].width() - FILE_THUMB).abs() < 0.5, "{thumbs:?}");
    assert!(
        (thumbs[0].height() - FILE_THUMB / 2.0).abs() < 0.5,
        "{thumbs:?}"
    );
}

/// The frog with a host that answers as the worker does: by the address a
/// view asks for, over the pictures it decodes (the 32 x 32 key pose and,
/// when `sheet`, the 128 x 64 sheet; never the JSON index).
fn worker_frog(sheet: bool) -> ViewBench {
    let mut bench = frog();
    bench.host.images.clear();
    bench.host.sizes.clear();
    let ModelSlice::Asset { item, .. } = &bench.slice else {
        unreachable!()
    };
    bench.host.items.insert(item.key.clone(), item.clone());
    let mut pictures =
        std::collections::BTreeMap::from([("art/frog-key.png".to_owned(), [32, 32])]);
    if sheet {
        pictures.insert("art/frog.png".to_owned(), [128, 64]);
    }
    bench.host.worker = Some(pictures);
    bench
}

#[test]
fn the_canvas_and_its_thumbnails_get_what_the_worker_gives_for_each_address() {
    let harness = harness(worker_frog(true));
    // The sheet's cells are cut: the bare slot is the sheet at 128 x 64.
    assert!(harness.query_by_label_contains("2 of 2").is_some());
    assert!(harness.query_by_label(COULDNT_LOAD).is_none());
    let host = &harness.state().host;
    // Each file of the row is asked at its own place, and none failed.
    let asked = host.asked.borrow().clone();
    for address in ["sprite", "sprite#2"] {
        assert!(asked.contains(&format!("{FROG}@{address}")), "{asked:?}");
        assert!(host.image_failure(FROG, address).is_none());
    }
}

#[test]
fn a_sheet_that_could_not_be_loaded_is_said_in_words_on_the_canvas() {
    let harness = harness(worker_frog(false));
    assert!(harness.query_by_label(COULDNT_LOAD).is_some());
    // Its thumbnail is marked, the key pose beside it is drawn.
    let host = &harness.state().host;
    assert!(host.image_failure(FROG, "sprite").is_some());
    assert!(host.image_failure(FROG, "sprite#2").is_none());
}

#[test]
fn a_part_not_made_yet_is_not_asked_for_and_never_called_unloadable() {
    let mut bench = worker_frog(false);
    let ModelSlice::Asset { item, .. } = &mut bench.slice else {
        unreachable!()
    };
    for part in &mut item.parts {
        part.status = panel_spec::slice::PartStatus::Missing;
    }
    let one = item.clone();
    bench.host.items.insert(one.key.clone(), one);
    let harness = harness(bench);
    assert!(harness.query_all_by_label(NO_PICTURE).next().is_some());
    assert!(harness.query_by_label(COULDNT_LOAD).is_none());
    assert!(harness.state().host.asked.borrow().is_empty());
}

#[test]
fn a_canvas_on_an_item_slice_names_the_part_it_chose() {
    // On an item's slice the canvas shows its first picture, the key pose
    // of [index, key, sheet]: it asks for that file, not for what the bare
    // slot means (the sheet).
    let mut bench = worker_frog(true);
    let ModelSlice::Asset { item, .. } = bench.slice.clone() else {
        unreachable!()
    };
    bench.slice = ModelSlice::Item { item };
    let harness = harness(bench);
    let asked = harness.state().host.asked.borrow().clone();
    assert!(asked.contains(&format!("{FROG}@sprite#2")), "{asked:?}");
    assert!(!asked.contains(&format!("{FROG}@sprite")), "{asked:?}");
    assert!(
        harness
            .query_by_role_and_label(Role::Image, "Frog (frog-key.png)")
            .is_some()
    );
}

#[test]
fn an_index_where_the_sheet_has_not_landed_is_not_asked_for_as_a_picture() {
    let mut bench = worker_frog(false);
    let ModelSlice::Asset { item, .. } = &mut bench.slice else {
        unreachable!()
    };
    item.parts.truncate(1);
    let one = item.clone();
    bench.host.items.insert(one.key.clone(), one);
    let harness = harness(bench);
    assert!(harness.query_all_by_label(NO_PICTURE).next().is_some());
    assert!(harness.query_by_label(COULDNT_LOAD).is_none());
    assert!(harness.state().host.asked.borrow().is_empty());
}

#[test]
fn a_picture_that_failed_says_why_in_the_workers_words() {
    let harness = harness(worker_frog(false));
    let why = "art/frog.png isn't a picture PolyWright shows.";
    assert!(harness.query_by_label(COULDNT_LOAD).is_some());
    assert!(harness.query_by_label(why).is_some());
}

#[test]
fn a_picture_that_failed_offers_no_zoom_row() {
    let mut failed = worker_frog(false);
    failed.needs.navigate = true;
    let shown = harness(failed);
    assert!(shown.query_by_label(COULDNT_LOAD).is_some());
    for label in [ZOOM_OUT, ZOOM_IN, FIT] {
        assert!(shown.query_by_label(label).is_none(), "{label}");
    }
    // One that loaded keeps it.
    let mut loaded = worker_frog(true);
    loaded.needs.navigate = true;
    let shown = harness(loaded);
    assert!(shown.query_by_label(ZOOM_IN).is_some());
}

#[test]
fn a_failed_picture_fills_its_room_down_to_its_reason_and_no_row() {
    // The window is 500 tall; the well leaves room for the reason under
    // it and nothing else (no row is drawn for it).
    let mut failed = worker_frog(false);
    failed.fill = true;
    let shown = harness(failed);
    let why = shown.get_by_label("art/frog.png isn't a picture PolyWright shows.");
    let bottom = why.rect().bottom();
    assert!(
        (500.0 - 2.0 * CAPTION_UNDER..=500.0).contains(&bottom),
        "{bottom}"
    );
}
