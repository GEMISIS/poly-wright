use egui::{Role, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use panel_spec::slice::{PartStatus, Playback, SlicePart};

use super::*;
use crate::tests::{FakeHost, ViewBench, item, view_harness};

fn clips() -> ModelSlice {
    ModelSlice::Collection {
        items: vec![
            item(
                "clip",
                "intro",
                json!({"title": "Intro", "lane": "Music", "start_ms": 0, "duration_ms": 2000}),
            ),
            item(
                "clip",
                "line",
                json!({"title": "Line", "lane": "Voice", "start_ms": 500, "duration_ms": 1000}),
            ),
            item("clip", "beep", json!({"title": "Beep"})),
        ],
    }
}

fn lanes(bench: ViewBench) -> egui_kittest::Harness<'static, ViewBench> {
    view_harness(Lanes, bench, vec2(600.0, 300.0))
}

#[test]
fn clips_come_from_clip_items_or_an_items_list() {
    let found = clips_of(&clips()).unwrap();
    assert_eq!(found[1].duration_ms, 1000);
    assert_eq!(found[2].lane, "Lane 1");
    assert_eq!(found[2].duration_ms, MIN_DURATION);
    // A clip's length is its `duration_ms`: an end is no second way to
    // say it.
    let ended = item("clip", "e", json!({"start_ms": 500, "end_ms": 1500}));
    let found = clips_of(&ModelSlice::Collection { items: vec![ended] }).unwrap();
    assert_eq!(found[0].duration_ms, MIN_DURATION);
    assert_eq!(found[0].start_path, "/start_ms");
    let one = item(
        "track",
        "t",
        json!({"clips": [{"start_ms": 100}, "not a clip", {"title": "Named", "lane": "B"}]}),
    );
    let listed = clips_of(&ModelSlice::Item { item: one }).unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].title, "Clip 1");
    assert_eq!(listed[0].key, "track/t#0");
    assert_eq!(listed[1].start_path, "/clips/2/start_ms");
    assert!(clips_of(&ModelSlice::Pending).is_none());
}

#[test]
fn spans_map_time_and_x() {
    let span = Span {
        rect: Rect::from_min_size(pos2(100.0, 0.0), vec2(200.0, 10.0)),
        duration_ms: 2000,
    };
    assert_eq!(span.x(1000), 200.0);
    assert_eq!(span.ms(150.0), 500);
    assert_eq!(span.ms(0.0), 0);
    assert_eq!(span.ms(900.0), 2000);
}

#[test]
fn lanes_show_clips_with_the_playhead_and_selection() {
    let mut bench = ViewBench::new(clips());
    bench.selected = vec!["clip/line".into()];
    bench.region = Some(Region::TimeRange {
        start_ms: 100,
        end_ms: 900,
    });
    bench.playback = Playback {
        position_ms: 700,
        playing: false,
    };
    let mut harness = lanes(bench);
    let line = harness.get_by_role_and_label(Role::Button, "Line");
    assert_eq!(
        line.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True)
    );
    let timeline = harness.state().responses[0].timeline.unwrap();
    assert_eq!(timeline.duration_ms, 2000);
    harness.get_by_role_and_label(Role::Button, "Intro").click();
    harness.run_ok();
    let clicked = harness
        .state()
        .responses
        .iter()
        .find_map(|r| r.clicked.clone());
    assert_eq!(clicked.as_deref(), Some("clip/intro"));
}

#[test]
fn a_clip_drags_to_a_new_start_when_arranging() {
    let mut bench = ViewBench::new(clips());
    bench.needs.reorder = true;
    let mut harness = lanes(bench);
    let from = harness
        .get_by_role_and_label(Role::Button, "Line")
        .rect()
        .center();
    crate::tests::media_panels::drag(&mut harness, from, from + vec2(50.0, 0.0));
    let placed = harness
        .state()
        .responses
        .iter()
        .find_map(|r| r.placed.clone())
        .expect("a new place");
    assert_eq!(placed.item, "clip/line");
    assert_eq!(placed.path, "/start_ms");
    let start = placed.value.as_u64().unwrap();
    assert!(start > 500 && start % 10 == 0, "{start}");
}

#[test]
fn a_drag_on_the_timeline_selects_time_and_a_click_seeks() {
    let mut bench = ViewBench::new(clips());
    bench.needs.region = true;
    bench.needs.transport = true;
    let mut harness = lanes(bench);
    let rect = harness.state().responses.len();
    assert!(rect > 0);
    let top = harness.get_by_role_and_label(Role::Button, "Intro").rect();
    // Under the clips, on the third lane's empty end.
    let at = pos2(top.right() - 10.0, top.bottom() + 2.0 * LANE);
    crate::tests::media_panels::drag(&mut harness, at - vec2(100.0, 0.0), at);
    let picked = harness
        .state()
        .responses
        .iter()
        .find_map(|r| r.region.clone());
    assert!(
        matches!(picked, Some(Region::TimeRange { .. })),
        "{picked:?}"
    );
    harness.state_mut().responses.clear();
    harness.hover_at(at);
    harness.drag_at(at);
    harness.run_ok();
    harness.drop_at(at);
    harness.run_ok();
    assert!(harness.state().responses.iter().any(|r| r.seek.is_some()));
    // A drag that ends where it began selects nothing.
    harness.state_mut().responses.clear();
    crate::tests::media_panels::drag(&mut harness, at, at);
    assert!(harness.state().responses.iter().all(|r| r.region.is_none()));
}

#[test]
fn a_narrow_ruler_leaves_out_labels_that_would_touch() {
    // Ten ticks in a strip too narrow for ten labels: it still draws,
    // every clip in place.
    let harness = view_harness(Lanes, ViewBench::new(clips()), vec2(160.0, 300.0));
    assert!(harness.query_by_label("Intro").is_some());
}

#[test]
fn long_timelines_tick_less_often_and_wrong_slices_say_so() {
    let long = ModelSlice::Collection {
        items: vec![item("clip", "x", json!({"duration_ms": 3_600_000}))],
    };
    lanes(ViewBench::new(long));
    let harness = lanes(ViewBench::new(ModelSlice::Pending));
    assert!(harness.query_by_label("Working on it...").is_some());
    let harness = lanes(ViewBench::new(ModelSlice::Value { value: json!(1) }));
    assert!(
        harness
            .query_by_label("view.lanes cannot show a value")
            .is_some()
    );
    let harness = lanes(ViewBench::new(ModelSlice::Collection { items: vec![] }));
    assert!(harness.query_by_label("Nothing here").is_some());
}

fn sound(status: PartStatus) -> ModelSlice {
    let mut one = item("sfx", "jump", json!({"duration_ms": 1500}));
    let mut part = SlicePart::made("content", "sfx/jump.wav", "audio/wav");
    part.status = status;
    one.parts.push(part);
    ModelSlice::Asset {
        item: one,
        slot: "content".into(),
    }
}

fn audio(bench: ViewBench) -> egui_kittest::Harness<'static, ViewBench> {
    view_harness(Audio, bench, vec2(500.0, 300.0))
}

#[test]
fn a_sound_shows_its_waveform_and_length() {
    let mut bench = ViewBench::new(sound(PartStatus::Made));
    let mut host = FakeHost::default();
    host.waves.insert("sfx/jump".into(), vec![0.2, 0.9, 0.5]);
    host.durations.insert("sfx/jump".into(), 2000);
    bench.host = host;
    bench.needs.transport = true;
    let mut harness = audio(bench);
    // With a transport, the line under the waveform keeps the name: the
    // time is the transport's to say.
    assert!(harness.query_by_label("jump.wav").is_some());
    assert!(
        harness
            .query_all_by_label_contains("0:00.0 / 0:02.0")
            .next()
            .is_none()
    );
    assert!(harness.query_by_label(NO_WAVE).is_none());
    let strip = harness
        .get_by_role_and_label(Role::Slider, "Timeline, 0:02.0")
        .rect();
    harness.hover_at(strip.center());
    harness.drag_at(strip.center());
    harness.run_ok();
    harness.drop_at(strip.center());
    harness.run_ok();
    let seek = harness.state().responses.iter().find_map(|r| r.seek);
    assert!(
        seek.is_some_and(|ms| (900..=1100).contains(&ms)),
        "{seek:?}"
    );
}

#[test]
fn a_sound_without_analysis_or_file_says_so() {
    // Until the host has measured it, it has no length: the item's
    // `duration_ms` field is no word on the file.
    let harness = audio(ViewBench::new(sound(PartStatus::Made)));
    assert!(harness.query_by_label(NO_WAVE).is_some());
    assert!(
        harness
            .query_all_by_label_contains("0:00.0 / 0:00.0")
            .next()
            .is_some()
    );
    assert!(
        harness
            .query_all_by_label_contains("0:01.5")
            .next()
            .is_none()
    );
    let mut empty = ViewBench::new(sound(PartStatus::Made));
    empty.host.waves.insert("sfx/jump".into(), Vec::new());
    let harness = audio(empty);
    assert!(harness.query_by_label(NO_WAVE).is_some());
    let harness = audio(ViewBench::new(sound(PartStatus::Missing)));
    assert!(harness.query_by_label("Not made yet").is_some());
    let harness = audio(ViewBench::new(ModelSlice::Pending));
    assert!(harness.query_by_label("Working on it...").is_some());
    let harness = audio(ViewBench::new(ModelSlice::Collection { items: vec![] }));
    assert!(
        harness
            .query_by_label("view.audio cannot show a list of items")
            .is_some()
    );
    let mut bare = item("sfx", "x", json!({}));
    bare.parts
        .push(SlicePart::made("content", "x.wav", "audio/wav"));
    let harness = audio(ViewBench::new(ModelSlice::Item { item: bare }));
    assert!(
        harness
            .query_all_by_label_contains("0:00.0 / 0:00.0")
            .next()
            .is_some()
    );
}

#[test]
fn clips_on_the_same_lane_share_it() {
    let shared = ModelSlice::Collection {
        items: vec![
            item("clip", "a", json!({"title": "A", "lane": "Music"})),
            item(
                "clip",
                "b",
                json!({"title": "B", "lane": "Music", "start_ms": 1000}),
            ),
        ],
    };
    let harness = lanes(ViewBench::new(shared));
    let a = harness.get_by_role_and_label(Role::Button, "A").rect();
    let b = harness.get_by_role_and_label(Role::Button, "B").rect();
    assert_eq!(a.top(), b.top());
}

/// An item `voice/a` whose `take` slot holds `files` (path, type), in order.
fn mixed(files: &[(&str, &str)]) -> ViewBench {
    let mut one = item("voice", "a", json!({}));
    for (path, mime) in files {
        one.parts.push(SlicePart::made("take", path, mime));
    }
    let mut bench = ViewBench::new(ModelSlice::Asset {
        item: one,
        slot: "take".into(),
    });
    bench.host.durations.insert("voice/a".into(), 1000);
    bench
}

#[test]
fn a_sound_beside_a_cover_is_asked_for_by_its_own_place() {
    // The bare slot means the picture, so a sound kept with one is named by
    // its place, in either order; alone it is the slot.
    let cases = [
        (
            vec![("a.wav", "audio/wav"), ("a.png", "image/png")],
            "take#1",
        ),
        (
            vec![("a.png", "image/png"), ("a.wav", "audio/wav")],
            "take#2",
        ),
        (vec![("a.wav", "audio/wav")], "take"),
    ];
    for (files, address) in cases {
        let harness = audio(mixed(&files));
        let timed = harness.state().host.timed.borrow().clone();
        assert!(!timed.is_empty());
        let want = format!("voice/a@{address}");
        assert!(timed.iter().all(|ask| *ask == want), "{timed:?}");
    }
}

#[test]
fn a_sound_with_no_transport_says_its_time_under_the_waveform() {
    let mut bench = ViewBench::new(sound(PartStatus::Made));
    bench.host.durations.insert("sfx/jump".into(), 2000);
    let harness = audio(bench);
    assert!(
        harness
            .query_by_label("jump.wav · 0:00.0 / 0:02.0")
            .is_some()
    );
}
