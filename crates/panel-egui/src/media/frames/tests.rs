use egui::{Role, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use panel_spec::slice::{Playback, SlicePart};
use serde_json::json;

use super::*;
use crate::tests::{FakeHost, ViewBench, item, view_harness};

fn frame_item(id: &str, fields: serde_json::Value) -> SliceItem {
    let mut one = item("frame", id, fields);
    one.parts.push(SlicePart::made(
        "content",
        &format!("{id}.png"),
        "image/png",
    ));
    one
}

fn three() -> ModelSlice {
    ModelSlice::Collection {
        items: vec![
            frame_item("c", json!({"order": 2})),
            frame_item("a", json!({"order": 0, "duration_ms": 50})),
            frame_item("b", json!({"order": 1})),
        ],
    }
}

fn sheet() -> ModelSlice {
    let mut one = item("art", "sheet", json!({}));
    one.parts
        .push(SlicePart::made("content", "sheet.png", "image/png"));
    ModelSlice::Asset {
        item: one,
        slot: "content".into(),
    }
}

fn host() -> FakeHost {
    let mut host = FakeHost::default();
    host.images
        .insert("frame/a".into(), egui::TextureId::Managed(0));
    host.images
        .insert("art/sheet".into(), egui::TextureId::Managed(0));
    host.sizes.insert("art/sheet".into(), [64, 32]);
    host
}

fn bench(slice: ModelSlice, props: serde_json::Value) -> ViewBench {
    let mut bench = ViewBench::new(slice).props(props);
    bench.host = host();
    bench
}

fn strip(bench: ViewBench) -> egui_kittest::Harness<'static, ViewBench> {
    view_harness(SpriteSheet, bench, vec2(400.0, 300.0))
}

#[test]
fn frames_play_in_order_for_their_durations() {
    let harness = strip(bench(three(), json!({"fps": 10})));
    let timeline = harness.state().responses[0].timeline.unwrap();
    // 50 + 100 + 100.
    assert_eq!(timeline.duration_ms, 250);
    assert_eq!(timeline.step_ms, 50);
    let first = harness
        .get_by_role_and_label(Role::Button, "Frame 1")
        .rect();
    let second = harness
        .get_by_role_and_label(Role::Button, "Frame 2")
        .rect();
    assert!(second.left() > first.left());
    assert!(harness.query_by_label("50 ms").is_some());
}

#[test]
fn which_frame_shows_when() {
    let frame = |duration_ms| Frame {
        key: String::new(),
        item: String::new(),
        slot: String::new(),
        uv: whole(),
        shape: 1.0,
        duration_ms,
    };
    let frames = [frame(100), frame(50)];
    assert_eq!(frame_at(&frames, 0), 0);
    assert_eq!(frame_at(&frames, 120), 1);
    assert_eq!(frame_at(&frames, 160), 0);
    assert_eq!(frame_at(&[frame(0)], 5), 0);
}

#[test]
fn a_sheet_is_cut_into_frames() {
    // 64 x 32: square frames as tall as the sheet, two of them.
    let harness = strip(bench(sheet(), json!({})));
    assert!(harness.query_by_label("Frame 2").is_some());
    assert!(harness.query_by_label("Frame 3").is_none());
    // Named frames: 16 x 16, eight.
    let harness = strip(bench(
        sheet(),
        json!({"frame_width": 16, "frame_height": 16}),
    ));
    assert!(harness.query_by_label("Frame 8").is_some());
    // A sheet not made yet has no frames.
    let ModelSlice::Asset { mut item, slot } = sheet() else {
        unreachable!()
    };
    item.parts[0].status = panel_spec::slice::PartStatus::Missing;
    let harness = strip(bench(ModelSlice::Asset { item, slot }, json!({})));
    assert!(harness.query_by_label("Not made yet").is_some());
}

#[test]
fn a_click_picks_a_frame_and_the_selected_and_playing_ones_are_lit() {
    let mut bench = bench(three(), json!({}));
    bench.selected = vec!["frame/b".into()];
    bench.needs.transport = true;
    bench.playback = Playback {
        position_ms: 0,
        playing: true,
    };
    let mut harness = strip(bench);
    let lit = |harness: &egui_kittest::Harness<'static, ViewBench>, name: &str| {
        harness
            .get_by_role_and_label(Role::Button, name)
            .accesskit_node()
            .toggled()
    };
    let (on, off) = (
        Some(egui::accesskit::Toggled::True),
        Some(egui::accesskit::Toggled::False),
    );
    assert_eq!(lit(&harness, "Frame 1"), on);
    assert_eq!(lit(&harness, "Frame 2"), on);
    assert_eq!(lit(&harness, "Frame 3"), off);
    harness
        .get_by_role_and_label(Role::Button, "Frame 3")
        .click();
    harness.run_ok();
    let clicked = harness
        .state()
        .responses
        .iter()
        .find_map(|r| r.clicked.clone());
    assert_eq!(clicked.as_deref(), Some("frame/c"));
}

#[test]
fn frames_drag_to_reorder_when_wanted() {
    let mut bench = bench(three(), json!({}));
    bench.needs.reorder = true;
    let mut harness = strip(bench);
    let from = harness
        .get_by_role_and_label(Role::Button, "Frame 1")
        .rect()
        .center();
    let to = harness
        .get_by_role_and_label(Role::Button, "Frame 3")
        .rect()
        .center();
    crate::tests::media_panels::drag(&mut harness, from, to);
    let reorder = harness
        .state()
        .responses
        .iter()
        .find_map(|r| r.reorder.clone());
    assert_eq!(reorder.map(|r| r.to), Some(2));
}

#[test]
fn empty_and_pending_strips_say_so() {
    let harness = strip(bench(ModelSlice::Collection { items: vec![] }, json!({})));
    assert!(harness.query_by_label("Nothing here").is_some());
    let harness = strip(bench(ModelSlice::Pending, json!({})));
    assert!(harness.query_by_label("Working on it...").is_some());
}

fn animation(bench: ViewBench) -> egui_kittest::Harness<'static, ViewBench> {
    view_harness(Animation, bench, vec2(400.0, 500.0))
}

#[test]
fn an_animation_plays_by_itself_or_follows_its_playhead() {
    let harness = animation(bench(three(), json!({})));
    assert!(harness.query_all_by_label_contains("of 3").next().is_some());
    let mut bench = bench(three(), json!({}));
    bench.needs.transport = true;
    bench.playback = Playback {
        position_ms: 60,
        playing: false,
    };
    let harness = animation(bench);
    assert!(
        harness
            .query_all_by_label_contains("Frame 2 of 3")
            .next()
            .is_some()
    );
    let timeline = harness.state().responses[0].timeline.unwrap();
    assert_eq!(timeline.duration_ms, 50 + 125 + 125);
    assert!(
        harness
            .query_all_by_label_contains("0:00.3")
            .next()
            .is_some()
    );
}

#[test]
fn an_animation_with_nothing_to_play_says_so() {
    let harness = animation(bench(ModelSlice::Collection { items: vec![] }, json!({})));
    assert!(harness.query_by_label("Nothing here").is_some());
    let harness = animation(bench(ModelSlice::Pending, json!({})));
    assert!(harness.query_by_label("Working on it...").is_some());
}

#[test]
fn a_frame_item_without_a_picture_part_reads_its_content_slot() {
    let bare = item("frame", "z", json!({}));
    assert_eq!(image_slot(&bare), "content");
    let mut wide = frame_item("w", json!({}));
    wide.parts[0].mime = None;
    let mut bench = bench(
        ModelSlice::Collection {
            items: vec![wide, bare],
        },
        json!({}),
    );
    bench.host.sizes.insert("frame/w".into(), [40, 20]);
    let harness = strip(bench);
    assert!(harness.query_by_label("Frame 2").is_some());
}

/// A frog as its artist writes it: the JSON index, the key pose, then the
/// 128 x 64 sheet, idle on the top row and hop below.
fn indexed() -> ModelSlice {
    let mut one = item("hero", "frog", json!({}));
    let mut index = SlicePart::made("sprite", "art/frog.json", "application/json");
    index.value = Some(json!({
        "frame_size": "32x32",
        "fps": 8,
        "sheet": "frog.png",
        "key": "frog-key.png",
        "states": [
            {"name": "idle", "frames": [{"x": 0, "y": 0}, {"x": 32, "y": 0},
                                        {"x": 64, "y": 0}, {"x": 96, "y": 0}]},
            {"name": "hop", "fps": 4, "frames": [{"x": 0, "y": 32}, {"x": 32, "y": 32}]},
        ],
    }));
    one.parts.push(index);
    one.parts
        .push(SlicePart::made("sprite", "art/frog-key.png", "image/png"));
    one.parts
        .push(SlicePart::made("sprite", "art/frog.png", "image/png"));
    ModelSlice::Asset {
        item: one,
        slot: "sprite".into(),
    }
}

fn frog_bench(props: serde_json::Value) -> ViewBench {
    let mut bench = bench(indexed(), props);
    bench
        .host
        .images
        .insert("hero/frog".into(), egui::TextureId::Managed(0));
    bench.host.sizes.insert("hero/frog".into(), [128, 64]);
    bench
}

#[test]
fn an_indexed_sheet_plays_its_states_cells_not_its_key_pose() {
    let harness = animation(frog_bench(json!({})));
    // Idle: four 32 x 32 cells of the top row, at the index's 8 fps.
    assert!(
        harness
            .query_all_by_label_contains(" of 4 ")
            .next()
            .is_some()
    );
    let timeline = harness.state().responses[0].timeline.unwrap();
    assert_eq!(timeline.duration_ms, 4 * 125);
    // Both states can be picked.
    assert!(harness.query_by_label("idle").is_some());
    assert!(harness.query_by_label("hop").is_some());
}

#[test]
fn the_state_picker_switches_what_plays() {
    let mut harness = animation(frog_bench(json!({})));
    harness.get_by_label("hop").click();
    harness.run_ok();
    harness.run_ok();
    assert!(
        harness
            .query_all_by_label_contains(" of 2 ")
            .next()
            .is_some()
    );
    // At hop's own 4 fps.
    let timeline = harness.state().responses.last().unwrap().timeline.unwrap();
    assert_eq!(timeline.duration_ms, 2 * 250);
    // A strip shows the state the `state` prop names first.
    let harness = strip(frog_bench(json!({"state": "hop"})));
    assert!(harness.query_by_label("Frame 2").is_some());
    assert!(harness.query_by_label("Frame 3").is_none());
}

#[test]
fn a_cell_is_where_the_index_says_in_the_sheet() {
    let cx_free = states_of(&json!({
        "frame_size": "32X16",
        "states": [
            {"name": "walk", "frames": [{"x": 32, "y": 16}, {"x": 0, "y": 0, "w": 8, "h": 4}]},
            {"name": "count", "frames": 3},
            {"name": "bad", "frames": [{"x": 1}]},
            {"frames": 2},
            {"name": "none"},
        ],
    }));
    assert_eq!(cx_free.len(), 2);
    assert_eq!(cx_free[0].cells, vec![[32, 16, 32, 16], [0, 0, 8, 4]]);
    assert_eq!(cx_free[0].fps, None);
    // A count lays the frames out on the state's own row.
    assert_eq!(
        cx_free[1].cells,
        vec![[0, 16, 32, 16], [32, 16, 32, 16], [64, 16, 32, 16]]
    );
    // No frame size: only cells that say their own size; a count can't be
    // laid out.
    let sized = states_of(&json!({"states": [
        {"name": "a", "frames": [{"x": 0, "y": 0, "w": 4, "h": 4}, {"x": 4, "y": 0}]},
        {"name": "b", "frames": 2},
    ]}));
    assert_eq!(sized.len(), 1);
    assert_eq!(sized[0].cells, vec![[0, 0, 4, 4]]);
    // A cell no wider or taller than nothing, or with no height to take.
    let flat = states_of(&json!({"frame_size": "4x4", "states": [
        {"name": "a", "frames": [{"x": 0, "y": 0, "w": 0}, {"x": 0, "y": 0, "h": 0}, {"y": 0}]},
    ]}));
    assert!(flat.is_empty());
    let no_size =
        states_of(&json!({"states": [{"name": "a", "frames": [{"x": 0, "y": 0, "w": 4}]}]}));
    assert!(no_size.is_empty());
    for bad in [
        json!({}),
        json!({"frame_size": "0x4", "states": [{"name": "z", "frames": 1}]}),
    ] {
        assert!(states_of(&bad).is_empty(), "{bad}");
    }
    assert_eq!(size_of("nope"), None);
    assert_eq!(size_of("ax2"), None);
    assert_eq!(size_of("2xb"), None);
    assert_eq!(pick_state(&cx_free, Some("count")), Some(1));
    assert_eq!(pick_state(&cx_free, Some("gone")), Some(0));
    assert_eq!(pick_state(&[], None), None);
}

#[test]
fn a_sheet_of_one_state_plays_it_with_no_picker() {
    let ModelSlice::Asset { mut item, slot } = indexed() else {
        unreachable!()
    };
    item.parts[0].value = Some(json!({
        "frame_size": "32x32",
        "sheet": "frog.png",
        "states": [{"name": "flutter", "frames": [{"x": 0, "y": 0}, {"x": 32, "y": 0}]}],
    }));
    let mut bench = frog_bench(json!({}));
    bench.slice = ModelSlice::Asset { item, slot };
    let harness = animation(bench);
    assert!(
        harness
            .query_all_by_label_contains(" of 2 ")
            .next()
            .is_some()
    );
    assert!(harness.query_by_label("flutter").is_none());
}

const FROG_PART: &str = "hero/frog@sprite";

fn picked(harness: &egui_kittest::Harness<'static, ViewBench>) -> Option<FramePick> {
    crate::view::frame_picked(&harness.state().state, FROG_PART)
}

#[test]
fn a_cell_picked_on_the_sheet_plays_its_state_and_holds_its_frame() {
    // A cell of hop clicked on the raw sheet, in another view of the part.
    let mut bench = frog_bench(json!({}));
    let pick = FramePick {
        state: "hop".into(),
        frame: Some(1),
    };
    crate::view::pick_frame(&mut bench.state, FROG_PART, &pick);
    let mut harness = animation(bench);
    // On its own, it holds on the frame picked.
    assert!(
        harness
            .query_all_by_label_contains("Frame 2 of 2")
            .next()
            .is_some()
    );
    // A state's tab plays it again, and picks it for every view.
    harness.get_by_label("idle").click();
    harness.run_ok();
    harness.run_ok();
    assert_eq!(
        picked(&harness),
        Some(FramePick {
            state: "idle".into(),
            frame: None
        })
    );
    assert!(
        harness
            .query_all_by_label_contains(" of 4 ")
            .next()
            .is_some()
    );
}

#[test]
fn with_a_transport_a_picked_frame_moves_the_playhead_once() {
    let mut bench = frog_bench(json!({}));
    bench.needs.transport = true;
    let pick = FramePick {
        state: "hop".into(),
        frame: Some(1),
    };
    crate::view::pick_frame(&mut bench.state, FROG_PART, &pick);
    let mut harness = animation(bench);
    // Hop plays at 4 fps: its second frame starts at 250 ms.
    let seeks: Vec<u64> = harness
        .state()
        .responses
        .iter()
        .filter_map(|response| response.seek)
        .collect();
    assert_eq!(seeks, [250]);
    harness.run_ok();
    let again = harness
        .state()
        .responses
        .iter()
        .filter(|r| r.seek.is_some());
    assert_eq!(
        again.count(),
        1,
        "it goes there once, then follows its playhead"
    );
    // A frame past the state's end is no pick.
    let mut past = frog_bench(json!({}));
    let pick = FramePick {
        state: "hop".into(),
        frame: Some(9),
    };
    crate::view::pick_frame(&mut past.state, FROG_PART, &pick);
    let harness = animation(past);
    assert!(
        harness
            .query_all_by_label_contains(" of 2 ")
            .next()
            .is_some()
    );
}

#[test]
fn a_frame_clicked_in_a_strip_is_picked_for_every_view_of_the_part() {
    let mut harness = strip(frog_bench(json!({})));
    harness.get_by_label("Frame 3").click();
    harness.run_ok();
    assert_eq!(
        picked(&harness),
        Some(FramePick {
            state: "idle".into(),
            frame: Some(2)
        })
    );
    // The frame picked is lit; a pick of another state is not this one's.
    let lit = |harness: &egui_kittest::Harness<'static, ViewBench>, name: &str| {
        harness
            .get_by_role_and_label(Role::Button, name)
            .accesskit_node()
            .toggled()
    };
    assert_eq!(
        lit(&harness, "Frame 3"),
        Some(egui::accesskit::Toggled::True)
    );
    let mut other = frog_bench(json!({}));
    let pick = FramePick {
        state: "nope".into(),
        frame: Some(0),
    };
    crate::view::pick_frame(&mut other.state, FROG_PART, &pick);
    let harness = strip(other);
    assert_eq!(
        lit(&harness, "Frame 1"),
        Some(egui::accesskit::Toggled::False)
    );
}

#[test]
fn a_stage_filling_a_short_room_shrinks_to_leave_its_caption() {
    assert_eq!(stage_side(1000.0, f32::INFINITY, true), STAGE);
    assert_eq!(stage_side(200.0, 900.0, false), 200.0);
    assert_eq!(stage_side(1000.0, 200.0, false), STAGE);
    assert_eq!(stage_side(1000.0, 200.0, true), 200.0 - STAGE_UNDER);
    assert_eq!(stage_side(1000.0, 100.0, true), 100.0 - STAGE_UNDER);
    assert_eq!(stage_side(1000.0, 50.0, true), MIN_FITTED_STAGE);
}
