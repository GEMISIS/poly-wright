//! The timeline: the preview, playback, moving, trimming, splitting and
//! deleting clips, snapping, history, view, loading and saving; and the
//! edit list model.

use egui::{
    Color32, ColorImage, Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton,
    Pos2, Rect, TouchPhase, pos2, vec2,
};
use egui_kittest::kittest::Queryable;
use pipeui_core::engine::Update;
use pipeui_core::payload::{Payload, Signal};
use serde_json::{Value, json};

use super::pixel_tests::{drag, drag_with, json_on, press, press_button, raw};
use super::*;
use crate::editor::edits::{EditList, fits, kind_of, snap};
use crate::editor::timeline::{HEADER, LANE, MIN_SCALE, RULER, clock};
use crate::host::ImageKey;

/// What screen readers call the tracks.
const CUT: &str = "Cut";

/// A list with a video, an audio, a picture and an any track.
fn list() -> Value {
    json!({"tracks": [
        {"id": "v1", "name": "Video", "kind": "video", "clips": [
            {"id": "c1", "src": "media/a.mp4", "start": 0, "in": 0, "out": 4},
            {"id": "c2", "src": "media/b.mp4", "name": "B roll", "start": 4, "in": 1, "out": 3}
        ]},
        {"id": "a1", "name": "Music", "kind": "audio", "clips": [
            {"id": "s1", "src": "media/m.mp3", "start": 0, "out": 6}
        ]},
        {"id": "p1", "name": "Stills", "kind": "image", "clips": [
            {"id": "i1", "src": "art/p.png", "start": 8, "out": 2}
        ]},
        {"id": "x1", "name": "Items", "kind": "any", "clips": [
            {"id": "k1", "src": "items/scene-3", "start": 6, "out": 2}
        ]}
    ], "project": "kept"})
}

/// A timeline holding [`list`].
fn loaded() -> Harness<'static, Bench> {
    let mut harness = harness(json!({"kind": "timeline", "id": "cut", "label": CUT}));
    apply(
        &mut harness,
        vec![value("cut", "value", Payload::json(&list()))],
    );
    raw(&mut harness);
    harness
}

/// Where `time` is on track `track` of a timeline `duration` long, fitted.
fn spot(harness: &Harness<'static, Bench>, duration: f64, track: usize, time: f64) -> Pos2 {
    let rect = harness.get_by_label(CUT).rect();
    let scale = ((rect.width() - HEADER - 16.0) / duration.max(10.0) as f32).max(MIN_SCALE);
    let y = rect.top() + RULER + track as f32 * LANE + LANE / 2.0;
    pos2(rect.left() + HEADER + time as f32 * scale, y)
}

/// Where `time` is on the ruler.
fn ruler(harness: &Harness<'static, Bench>, time: f64) -> Pos2 {
    let rect = harness.get_by_label(CUT).rect();
    pos2(spot(harness, 10.0, 0, time).x, rect.top() + RULER / 2.0)
}

/// The list last emitted on `port`.
fn last(harness: &mut Harness<'static, Bench>, port: &str) -> Value {
    json_on(&raw(harness), port).unwrap_or_else(|| unreachable!("nothing on {port}"))
}

/// Clip `clip` of track `track` in `list`.
fn clip(list: &Value, track: usize, clip: usize) -> Value {
    list["tracks"][track]["clips"][clip].clone()
}

/// The signals a preview surface got, by port.
fn inbox(harness: &Harness<'static, Bench>, lane: usize) -> Vec<String> {
    let key = format!("cut/preview/{lane}");
    harness
        .state()
        .host
        .surface_inbox
        .get(&key)
        .map_or_else(Vec::new, |signals| {
            signals.iter().map(|(port, _)| port.clone()).collect()
        })
}

/// Deliver `value` on the event port `port`.
fn event(harness: &mut Harness<'static, Bench>, port: &str, value: Value) {
    harness.state_mut().view.apply(vec![Update::Port {
        node: "cut".into(),
        port: port.into(),
        signal: Signal::Event(Payload::json(&value)),
    }]);
    harness.run_ok();
}

/// Give the tracks focus without moving the playhead.
fn focus(harness: &mut Harness<'static, Bench>) {
    let at = harness.get_by_label(CUT).rect().left_top() + vec2(10.0, 10.0);
    harness.get_by_label(CUT);
    harness.hover_at(at);
    for pressed in [true, false] {
        harness.event(Event::PointerButton {
            pos: at,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    harness.run_ok();
}

#[test]
fn the_preview_follows_the_playhead_through_every_kind_of_clip() {
    let mut harness = loaded();
    harness.get_by_label("0:00.0 / 0:10.0");
    assert!(harness.state().host.surfaces.contains_key("cut/preview/0"));
    assert_eq!(inbox(&harness, 0), ["seek", "pause"]);
    assert_eq!(inbox(&harness, 1), ["seek", "pause"]);
    // On an item clip: its name, and no sound.
    let at = ruler(&harness, 6.5);
    click_at(&mut harness, at);
    let time = last(&mut harness, "time").as_f64().unwrap();
    assert!((time - 6.5).abs() < 0.1, "{time}");
    harness.get_by_label("scene-3");
    // On a picture: it loads, then shows.
    let at = ruler(&harness, 8.5);
    click_at(&mut harness, at);
    harness.get_by_label("Loading...");
    let ctx = harness.ctx.clone();
    let picture = ColorImage::new([4, 2], vec![Color32::RED; 8]);
    let key = ImageKey::Path("art/p.png".into());
    harness.state_mut().host.images.insert(&ctx, key, picture);
    harness.run_ok();
    assert!(harness.query_by_label("Loading...").is_none());
    // Past the end: nothing.
    let at = ruler(&harness, 9.99);
    click_at(&mut harness, at);
    event(&mut harness, "seek", json!(30));
    event(&mut harness, "seek", json!("soon"));
    harness.get_by_label(crate::editor::timeline::NOTHING);
    // Back on the video: cued again.
    event(&mut harness, "seek", json!(1));
    assert_eq!(&inbox(&harness, 0)[2..], ["seek", "pause"]);
}

#[test]
fn playback_runs_to_the_end_and_answers_its_keys() {
    let mut harness = loaded();
    // Playing asks for frames until it stops, so step rather than settle.
    harness.get_by_label("Play").click();
    for _ in 0..3 {
        harness.step();
    }
    harness.get_by_label("Pause");
    assert!(inbox(&harness, 0).contains(&"play".to_owned()));
    harness.get_by_label("Pause").click();
    harness.step();
    harness.run_ok();
    assert!(last(&mut harness, "time").as_f64().unwrap() > 0.0);
    // From near the end it stops by itself.
    event(&mut harness, "seek", json!(9.9));
    press_button(&mut harness, "Play");
    for _ in 0..8 {
        harness.step();
    }
    harness.run_ok();
    harness.get_by_label("Play");
    assert_eq!(json_on(&raw(&mut harness), "time"), Some(json!(10.0)));
    // At the end, Play starts over.
    harness.get_by_label("Play").click();
    harness.step();
    harness.step();
    harness.get_by_label("Pause").click();
    harness.step();
    harness.run_ok();
    focus(&mut harness);
    press(&mut harness, Modifiers::NONE, Key::Home);
    press(&mut harness, Modifiers::SHIFT, Key::ArrowRight);
    press(&mut harness, Modifiers::NONE, Key::ArrowRight);
    harness.get_by_label("0:01.1 / 0:10.0");
    press(&mut harness, Modifiers::SHIFT, Key::ArrowLeft);
    press(&mut harness, Modifiers::NONE, Key::ArrowLeft);
    harness.get_by_label("0:00.0 / 0:10.0");
    press(&mut harness, Modifiers::NONE, Key::Space);
    press(&mut harness, Modifiers::NONE, Key::Space);
    // Scrubbing on the ruler moves the playhead and says where at the end.
    raw(&mut harness);
    let (from, to) = (ruler(&harness, 1.0), ruler(&harness, 3.0));
    drag(&mut harness, from, to);
    let time = last(&mut harness, "time").as_f64().unwrap();
    assert!((time - 3.0).abs() < 0.1, "{time}");
}

#[test]
fn clips_are_picked_moved_snapped_and_moved_across_tracks() {
    let mut harness = loaded();
    let at = spot(&harness, 10.0, 0, 5.0);
    click_at(&mut harness, at);
    let picked = last(&mut harness, "select");
    assert_eq!(picked["track"], "v1");
    assert_eq!(picked["clip"]["id"], "c2");
    // Moved a second later.
    let (from, to) = (spot(&harness, 10.0, 0, 5.0), spot(&harness, 10.0, 0, 6.0));
    drag(&mut harness, from, to);
    let start = clip(&last(&mut harness, "change"), 0, 1)["start"]
        .as_f64()
        .unwrap();
    assert!((start - 5.0).abs() < 0.05, "{start}");
    // Its end near the picture's start snaps onto it.
    let (from, to) = (spot(&harness, 10.0, 0, 6.0), spot(&harness, 10.0, 0, 7.04));
    drag(&mut harness, from, to);
    assert_eq!(clip(&last(&mut harness, "change"), 0, 1)["start"], 6.0);
    // Without snapping it lands where it is let go.
    press_button(&mut harness, "Snap");
    let (from, to) = (spot(&harness, 10.0, 0, 7.0), spot(&harness, 10.0, 0, 7.5));
    drag(&mut harness, from, to);
    let start = clip(&last(&mut harness, "change"), 0, 1)["start"]
        .as_f64()
        .unwrap();
    assert!((start - 6.5).abs() < 0.05, "{start}");
    press_button(&mut harness, "Snap");
    // A video clip can't go on the audio track, but can on the any track.
    let (from, to) = (spot(&harness, 10.0, 0, 1.0), spot(&harness, 10.0, 1, 1.0));
    drag(&mut harness, from, to);
    raw(&mut harness);
    let (from, to) = (spot(&harness, 10.0, 0, 1.0), spot(&harness, 10.0, 3, 1.0));
    drag(&mut harness, from, to);
    let moved = last(&mut harness, "change");
    assert_eq!(moved["tracks"][3]["clips"][0]["id"], "c1");
    assert_eq!(moved["project"], "kept");
    // Dragging the empty lane scrubs; clicking it lets the clip go.
    let at = spot(&harness, 10.0, 2, 2.0);
    click_at(&mut harness, at);
    assert_eq!(json_on(&raw(&mut harness), "select"), Some(Value::Null));
}

#[test]
fn clips_are_trimmed_split_and_deleted() {
    let mut harness = loaded();
    // The first clip's end, a little earlier.
    let edge = spot(&harness, 10.0, 0, 4.0) - vec2(2.0, 0.0);
    drag(&mut harness, edge, edge - vec2(30.0, 0.0));
    let c1 = clip(&last(&mut harness, "change"), 0, 0);
    assert!(c1["out"].as_f64().unwrap() < 4.0, "{c1}");
    // The second clip's start, a little later: its source starts later too.
    let edge = spot(&harness, 10.0, 0, 4.0) + vec2(2.0, 0.0);
    drag(&mut harness, edge, edge + vec2(30.0, 0.0));
    let c2 = clip(&last(&mut harness, "change"), 0, 1);
    assert!(c2["in"].as_f64().unwrap() > 1.0, "{c2}");
    // Split the music at the playhead with S, then with the button.
    event(&mut harness, "seek", json!(2));
    let at = spot(&harness, 10.0, 1, 1.0);
    click_at(&mut harness, at);
    raw(&mut harness);
    press(&mut harness, Modifiers::NONE, Key::S);
    let split = last(&mut harness, "change");
    assert_eq!(split["tracks"][1]["clips"].as_array().unwrap().len(), 2);
    assert_eq!(clip(&split, 1, 0)["out"], 2.0);
    event(&mut harness, "seek", json!(4));
    press_button(&mut harness, "Split");
    assert_eq!(
        last(&mut harness, "change")["tracks"][1]["clips"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    // At a clip's very edge there is nothing to cut.
    press_button(&mut harness, "Split");
    assert!(json_on(&raw(&mut harness), "change").is_none());
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert_eq!(
        last(&mut harness, "change")["tracks"][1]["clips"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let at = spot(&harness, 10.0, 1, 1.0);
    click_at(&mut harness, at);
    press_button(&mut harness, crate::editor::timeline::DELETE);
    assert_eq!(
        last(&mut harness, "change")["tracks"][1]["clips"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let at = spot(&harness, 10.0, 0, 1.0);
    click_at(&mut harness, at);
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert_eq!(json_on(&raw(&mut harness), "select"), Some(Value::Null));
    press(&mut harness, Modifiers::NONE, Key::Backspace);
    assert!(json_on(&raw(&mut harness), "change").is_none());
}

#[test]
fn history_zoom_and_scrolling() {
    let mut harness = loaded();
    event(&mut harness, "seek", json!(1));
    press_button(&mut harness, "Split");
    raw(&mut harness);
    press_button(&mut harness, "Undo");
    assert_eq!(
        last(&mut harness, "change")["tracks"][0]["clips"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    press_button(&mut harness, "Redo");
    assert_eq!(
        last(&mut harness, "change")["tracks"][0]["clips"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    press(&mut harness, Modifiers::COMMAND, Key::S);
    let events = raw(&mut harness);
    assert_eq!(json_on(&events, "dirty"), Some(json!(false)));
    assert!(json_on(&events, "save").is_some());
    press_button(&mut harness, "Save");
    for name in ["Zoom in", "Zoom out", "Fit"] {
        press_button(&mut harness, name);
    }
    focus(&mut harness);
    for key in [Key::Plus, Key::Minus, Key::Num0] {
        press(&mut harness, Modifiers::NONE, key);
    }
    let center = harness.get_by_label(CUT).rect().center();
    harness.hover_at(center);
    harness.event(Event::Zoom(2.0));
    harness.run_ok();
    harness.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(-80.0, 0.0),
        phase: TouchPhase::Move,
        source: MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    harness.run_ok();
    // Panning with the right button is the page's, not the timeline's.
    drag_with(
        &mut harness,
        PointerButton::Secondary,
        center,
        center + vec2(10.0, 0.0),
    );
}

#[test]
fn added_clips_land_on_a_track_of_their_kind() {
    let mut harness = harness(
        json!({"kind": "timeline", "id": "cut", "label": CUT, "preview": false, "snap": false}),
    );
    harness.get_by_label("Video");
    event(
        &mut harness,
        "add",
        json!({"src": "media/a.mp4", "duration": 3}),
    );
    event(
        &mut harness,
        "add",
        json!({"src": "media/b.mp4", "name": "Second"}),
    );
    event(
        &mut harness,
        "add",
        json!({"src": "art/p.png", "kind": "image", "in": 1, "out": 2}),
    );
    event(&mut harness, "add", json!({"name": "no source"}));
    let list = last(&mut harness, "change");
    assert_eq!(clip(&list, 0, 1)["start"], 3.0);
    assert_eq!(clip(&list, 0, 1)["name"], "Second");
    assert_eq!(list["tracks"][2]["name"], "Pictures");
    assert_eq!(clip(&list, 2, 0)["in"], 1.0);
    assert!(harness.state().host.surfaces.is_empty());
}

#[test]
fn a_list_loads_offers_reloads_and_knows_its_own_saves() {
    let mut harness = loaded();
    event(&mut harness, "seek", json!(1));
    press_button(&mut harness, "Split");
    let changed = last(&mut harness, "change");
    apply(
        &mut harness,
        vec![value("cut", "value", Payload::json(&changed))],
    );
    assert!(harness.query_by_label("Reload").is_none());
    let other = json!({"tracks": [{"kind": "audio", "clips": [{"src": "x.wav", "out": 3}]}]});
    apply(
        &mut harness,
        vec![value("cut", "value", Payload::json(&other))],
    );
    press_button(&mut harness, "Reload");
    harness.get_by_label("0:01.0 / 0:03.0");
    apply(
        &mut harness,
        vec![value("cut", "value", Payload::json(&list()))],
    );
    harness.get_by_label("0:01.0 / 0:10.0");
    apply(
        &mut harness,
        vec![value("cut", "value", Payload::json(&json!({"tracks": 3})))],
    );
    harness.get_by_label("0:01.0 / 0:10.0");
    let mut view = PanelView::new(&compiled(json!({"kind": "timeline", "id": "t"})));
    view.apply(vec![value("t", "value", Payload::json(&json!([])))]);
    let broken = bench(view, StandaloneHost::default());
    broken.get_by_label_contains("Not an edit list");
}

#[test]
fn the_edit_list_model_stays_whole() {
    let list = EditList::read(&json!({"tracks": [
        {"id": "a", "kind": "film", "clips": [{"src": "x.mp4", "out": 0}, {"id": "c1", "src": "y.mp4"}]},
        {"id": "a", "name": "", "clips": [{"id": "c1", "src": "z", "in": -1, "start": -2, "out": 1}]}
    ]}))
    .unwrap();
    assert_eq!(list.tracks[0].kind, "any");
    assert_eq!(list.tracks[1].id, "t2");
    assert_eq!(list.tracks[1].name, "t2");
    let ids: Vec<&str> = list.clips().map(|clip| clip.id.as_str()).collect();
    assert_eq!(ids, ["c2", "c1", "c3"]);
    assert_eq!(list.tracks[0].clips[0].out, 5.0);
    assert_eq!(list.tracks[1].clips[0].start, 0.0);
    assert_eq!(list.tracks[0].clips[0].label(), "x.mp4");
    for (src, kind) in [
        ("a.MOV", "video"),
        ("b.flac", "audio"),
        ("c.webp", "image"),
        ("d", "any"),
    ] {
        assert_eq!(kind_of(src), kind);
    }
    assert!(fits("any", "video") && fits("video", "any") && !fits("audio", "video"));
    assert_eq!(snap(1.04, &[1.0, 2.0], 0.1), 1.0);
    assert_eq!(snap(1.5, &[1.0, 2.0], 0.1), 1.5);
    assert_eq!(clock(83.25), "1:23.3");
    assert_eq!(crate::editor::timeline::tick_label(1.25, 0.5), "0:01.3");
    assert_eq!(crate::editor::timeline::tick_label(61.0, 5.0), "1:01");
    let mut edits = list.clone();
    edits.move_clip("nobody", 0, 1.0);
    edits.trim_in("nobody", 1.0);
    edits.trim_out("nobody", 1.0);
    edits.remove("nobody");
    assert_eq!(edits.split("nobody", 1.0), None);
    assert_eq!(edits, list);
    edits.trim_in("c2", -5.0);
    assert_eq!(edits.clip("c2").unwrap().start, 0.0);
    edits.trim_out("c2", -5.0);
    assert!((edits.clip("c2").unwrap().length() - 0.1).abs() < 1e-9);
    // Adding to a list with no track of the clip's kind makes one.
    let mut sounds = EditList::read(&json!({"tracks": [{"kind": "audio"}]})).unwrap();
    sounds.add(&json!({"src": "v.mp4"}));
    sounds.add(&json!({"src": "v.mp4", "kind": "nonsense"}));
    assert_eq!(sounds.tracks[1].name, "Video");
    let mut pictures = EditList::read(&json!({"tracks": [{"kind": "image"}]})).unwrap();
    pictures.add(&json!({"src": "s.ogg"}));
    assert_eq!(pictures.tracks[1].name, "Audio");
    assert!(EditList::blank().json()["tracks"].is_array());
    let _: Rect = Rect::NOTHING;
}
