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
    assert!(harness.query_by_label("Nothing here").is_some());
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
