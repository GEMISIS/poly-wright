//! `lanes`: playback and its cue, moving, trimming, splitting and deleting
//! spans, snapping, ops, history, view, loading and saving.

use egui::{
    Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2, pos2, vec2,
};
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};

use super::editing::{drag, drag_with, json_on, piped, press, raw, secondary_click, send, set};
use super::*;
use crate::editor::lanes::{HEADER, LANE, MIN_SCALE, RULER, clock, tick_label};

/// What screen readers call the lanes.
const CUT: &str = "Cut";

/// A document with a video, an audio, a picture and an any lane.
fn doc() -> Value {
    json!({"lanes": [
        {"id": "v1", "name": "Video", "kind": "video", "spans": [
            {"id": "c1", "src": "media/a.mp4", "start": 0, "duration": 4},
            {"id": "c2", "src": "media/b.mp4", "name": "B roll", "start": 4, "in": 1, "duration": 2}
        ]},
        {"id": "a1", "name": "Music", "kind": "audio", "spans": [
            {"id": "s1", "src": "media/m.mp3", "start": 0, "duration": 6}
        ]},
        {"id": "p1", "name": "Stills", "kind": "image", "spans": [
            {"id": "i1", "src": "art/p.png", "start": 8, "duration": 2}
        ]},
        {"id": "x1", "name": "Tasks", "kind": "any", "spans": [
            {"id": "k1", "name": "Review", "start": 6, "duration": 2}
        ]}
    ], "project": "kept"})
}

/// Lanes holding [`doc`], their cue piped.
fn loaded() -> Harness<'static, Bench> {
    let mut harness = piped(
        json!({"kind": "lanes", "id": "cut", "label": CUT}),
        &["cut.cue"],
    );
    set(&mut harness, "cut", "value", doc());
    harness
}

/// Where `time` is on lane `lane` of a document `duration` long, fitted.
fn spot(harness: &Harness<'static, Bench>, duration: f64, lane: usize, time: f64) -> Pos2 {
    let rect = harness.get_by_label(CUT).rect();
    let scale = ((rect.width() - HEADER - 16.0) / duration.max(10.0) as f32).max(MIN_SCALE);
    let y = rect.top() + RULER + lane as f32 * LANE + LANE / 2.0;
    pos2(rect.left() + HEADER + time as f32 * scale, y)
}

/// Where `time` is on the ruler.
fn ruler(harness: &Harness<'static, Bench>, time: f64) -> Pos2 {
    let rect = harness.get_by_label(CUT).rect();
    pos2(spot(harness, 10.0, 0, time).x, rect.top() + RULER / 2.0)
}

/// What was last emitted on `port`.
fn last(harness: &mut Harness<'static, Bench>, port: &str) -> Value {
    json_on(&raw(harness), port).unwrap_or_else(|| unreachable!("nothing on {port}"))
}

/// Span `span` of lane `lane` in `doc`.
fn span(doc: &Value, lane: usize, span: usize) -> Value {
    doc["lanes"][lane]["spans"][span].clone()
}

/// How many spans lane `lane` of `doc` holds.
fn count(doc: &Value, lane: usize) -> usize {
    doc["lanes"][lane]["spans"].as_array().unwrap().len()
}

/// Deliver an event on `port` without drawing.
fn queue(harness: &mut Harness<'static, Bench>, port: &str) {
    harness
        .state_mut()
        .view
        .apply(vec![pipeui_core::engine::Update::Port {
            node: "cut".into(),
            port: port.into(),
            signal: pipeui_core::payload::Signal::Event(pipeui_core::payload::Payload::json(
                &json!(null),
            )),
        }]);
}

/// Give the lanes focus without moving the playhead.
fn focus(harness: &mut Harness<'static, Bench>) {
    let at = harness.get_by_label(CUT).rect().left_top() + vec2(10.0, 10.0);
    secondary_click(harness, at);
}

#[test]
fn the_cue_follows_the_playhead_only_when_what_is_under_it_changes() {
    let mut harness = loaded();
    let first = last(&mut harness, "cue");
    assert_eq!(first["time"], 0.0);
    assert_eq!(first["playing"], false);
    let spans = first["spans"].as_array().unwrap();
    assert_eq!(spans.len(), 2);
    assert_eq!(spans[0]["kind"], "video");
    assert_eq!(spans[1]["lane"], "a1");
    // A jump inside the same spans cues again, with its offset.
    send(&mut harness, "cut", "seek", json!(1));
    assert_eq!(last(&mut harness, "cue")["spans"][0]["offset"], 1.0);
    send(&mut harness, "cut", "seek", json!(4.5));
    let cue = last(&mut harness, "cue");
    assert_eq!(cue["spans"][0]["span"]["id"], "c2");
    assert_eq!(cue["spans"][0]["offset"], 1.5);
    harness.get_by_label_contains("0:04.5 / 0:10.0");
    // Nothing new: no cue.
    harness.run_ok();
    assert!(json_on(&raw(&mut harness), "cue").is_none());
    send(&mut harness, "cut", "seek", json!("soon"));
    send(&mut harness, "cut", "seek", json!(30));
    assert_eq!(last(&mut harness, "cue")["spans"], json!([]));
    // A scrub cues only when it crosses into other spans, then at its end.
    let (from, to) = (ruler(&harness, 0.5), ruler(&harness, 1.5));
    drag(&mut harness, from, to);
    let events = raw(&mut harness);
    let cues = events.iter().filter(|e| e.port == "cue").count();
    assert!((1..=3).contains(&cues), "{cues}");
    assert!(json_on(&events, "time").unwrap().as_f64().is_some());
}

#[test]
fn playback_runs_to_the_end_and_answers_its_keys() {
    let mut harness = loaded();
    // Played to the end, it cues each span it enters, playing, then stops.
    send(&mut harness, "cut", "play", json!(null));
    let events = raw(&mut harness);
    let cues: Vec<Value> = events
        .iter()
        .filter(|e| e.port == "cue")
        .map(|e| e.signal.as_json().unwrap())
        .collect();
    assert!(cues.iter().filter(|cue| cue["playing"] == true).count() >= 3);
    assert_eq!(json_on(&events, "time"), Some(json!(10.0)));
    // At the end, play starts over; paused partway, it says where.
    queue(&mut harness, "play");
    harness.step();
    harness.step();
    queue(&mut harness, "play");
    harness.step();
    let time = last(&mut harness, "time").as_f64().unwrap();
    assert!(time > 0.0 && time < 10.0, "{time}");
    focus(&mut harness);
    press(&mut harness, Modifiers::NONE, Key::Home);
    press(&mut harness, Modifiers::SHIFT, Key::ArrowRight);
    press(&mut harness, Modifiers::NONE, Key::ArrowRight);
    harness.get_by_label_contains("0:01.1 / 0:10.0");
    press(&mut harness, Modifiers::SHIFT, Key::ArrowLeft);
    press(&mut harness, Modifiers::NONE, Key::ArrowLeft);
    harness.get_by_label_contains("0:00.0 / 0:10.0");
    press(&mut harness, Modifiers::NONE, Key::Space);
    press(&mut harness, Modifiers::NONE, Key::Space);
    // Scrubbing on the ruler says where at its end.
    raw(&mut harness);
    let (from, to) = (ruler(&harness, 1.0), ruler(&harness, 3.0));
    drag(&mut harness, from, to);
    let time = last(&mut harness, "time").as_f64().unwrap();
    assert!((time - 3.0).abs() < 0.1, "{time}");
}

#[test]
fn spans_are_picked_moved_snapped_and_moved_across_lanes() {
    let mut harness = loaded();
    let at = spot(&harness, 10.0, 0, 5.0);
    click_at(&mut harness, at);
    let picked = last(&mut harness, "select");
    assert_eq!(
        (picked["lane"].clone(), picked["span"]["id"].clone()),
        (json!("v1"), json!("c2"))
    );
    harness.get_by_label_contains("B roll: 2 s");
    let (from, to) = (spot(&harness, 10.0, 0, 5.0), spot(&harness, 10.0, 0, 6.0));
    drag(&mut harness, from, to);
    let start = span(&last(&mut harness, "change"), 0, 1)["start"]
        .as_f64()
        .unwrap();
    assert!((start - 5.0).abs() < 0.05, "{start}");
    // Its end near the still's start snaps onto it.
    let (from, to) = (spot(&harness, 10.0, 0, 6.0), spot(&harness, 10.0, 0, 7.04));
    drag(&mut harness, from, to);
    assert_eq!(span(&last(&mut harness, "change"), 0, 1)["start"], 6.0);
    // Without snapping it lands where it is let go.
    set(&mut harness, "cut", "snap", json!(false));
    let (from, to) = (spot(&harness, 10.0, 0, 7.0), spot(&harness, 10.0, 0, 7.5));
    drag(&mut harness, from, to);
    let start = span(&last(&mut harness, "change"), 0, 1)["start"]
        .as_f64()
        .unwrap();
    assert!((start - 6.5).abs() < 0.05, "{start}");
    set(&mut harness, "cut", "snap", json!(true));
    // A video span can't go on the audio lane, but can on the any lane.
    let (from, to) = (spot(&harness, 10.0, 0, 1.0), spot(&harness, 10.0, 1, 1.0));
    drag(&mut harness, from, to);
    raw(&mut harness);
    let (from, to) = (spot(&harness, 10.0, 0, 1.0), spot(&harness, 10.0, 3, 1.0));
    drag(&mut harness, from, to);
    let moved = last(&mut harness, "change");
    assert_eq!(moved["lanes"][3]["spans"][0]["id"], "c1");
    assert_eq!(moved["project"], "kept");
    // Clicking an empty lane lets the span go.
    let at = spot(&harness, 10.0, 2, 2.0);
    click_at(&mut harness, at);
    assert_eq!(json_on(&raw(&mut harness), "select"), Some(Value::Null));
}

#[test]
fn spans_are_trimmed_split_and_deleted() {
    let mut harness = loaded();
    let edge = spot(&harness, 10.0, 0, 4.0) - vec2(2.0, 0.0);
    drag(&mut harness, edge, edge - vec2(30.0, 0.0));
    let c1 = span(&last(&mut harness, "change"), 0, 0);
    assert!(c1["duration"].as_f64().unwrap() < 4.0, "{c1}");
    let edge = spot(&harness, 10.0, 0, 4.0) + vec2(2.0, 0.0);
    drag(&mut harness, edge, edge + vec2(30.0, 0.0));
    let c2 = span(&last(&mut harness, "change"), 0, 1);
    assert!(c2["in"].as_f64().unwrap() > 1.0, "{c2}");
    // Split the music at the playhead with S, then from the port.
    send(&mut harness, "cut", "seek", json!(2));
    let at = spot(&harness, 10.0, 1, 1.0);
    click_at(&mut harness, at);
    raw(&mut harness);
    press(&mut harness, Modifiers::NONE, Key::S);
    let split = last(&mut harness, "change");
    assert_eq!(count(&split, 1), 2);
    assert_eq!(span(&split, 1, 0)["duration"], 2.0);
    send(&mut harness, "cut", "seek", json!(4));
    send(&mut harness, "cut", "split", json!({"type": "click"}));
    assert_eq!(count(&last(&mut harness, "change"), 1), 3);
    // At a span's very edge there is nothing to cut.
    send(&mut harness, "cut", "split", json!(null));
    assert!(json_on(&raw(&mut harness), "change").is_none());
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert_eq!(count(&last(&mut harness, "change"), 1), 2);
    let at = spot(&harness, 10.0, 1, 1.0);
    click_at(&mut harness, at);
    send(&mut harness, "cut", "delete", json!(null));
    assert_eq!(count(&last(&mut harness, "change"), 1), 1);
    let at = spot(&harness, 10.0, 0, 1.0);
    click_at(&mut harness, at);
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert_eq!(json_on(&raw(&mut harness), "select"), Some(Value::Null));
    press(&mut harness, Modifiers::NONE, Key::Backspace);
    assert!(json_on(&raw(&mut harness), "change").is_none());
    // Nothing under the playhead and nothing picked: nothing to split.
    send(&mut harness, "cut", "seek", json!(30));
    send(&mut harness, "cut", "split", json!(null));
    assert!(json_on(&raw(&mut harness), "change").is_none());
}

#[test]
fn ops_add_move_trim_split_and_pick() {
    let mut harness = piped(
        json!({"kind": "lanes", "id": "cut", "label": CUT, "snap": false}),
        &[],
    );
    harness.get_by_label("Lane 1");
    send(
        &mut harness,
        "cut",
        "ops",
        json!([
            {"op": "lane_add", "name": "Video", "kind": "video"},
            {"op": "lane_add"},
            {"op": "add", "src": "media/a.mp4", "duration": 3, "lane": "l2"},
            {"op": "add", "src": "media/b.mp4", "name": "Second", "lane": 1}
        ]),
    );
    let events = raw(&mut harness);
    let doc = json_on(&events, "change").unwrap();
    assert_eq!(span(&doc, 1, 1)["start"], 3.0);
    assert_eq!(
        json_on(&events, "select").unwrap()["span"]["name"],
        "Second"
    );
    let id = span(&doc, 1, 0)["id"].as_str().unwrap().to_owned();
    send(
        &mut harness,
        "cut",
        "ops",
        json!([
            {"op": "move", "span": id, "start": 5},
            {"op": "move", "span": "nope"},
            {"op": "trim", "span": id, "start": 5.5, "end": 7},
        {"op": "trim", "span": id, "start": 5.5},
        {"op": "trim", "span": id, "end": 7},
        {"op": "trim", "span": id},
            {"op": "split", "span": id, "at": 6},
            {"op": "split", "span": id},
            {"op": "select", "span": id},
            {"op": "lane_remove", "index": 2},
            {"op": "lane_remove", "index": 9},
            {"op": "nope"}
        ]),
    );
    let doc = last(&mut harness, "change");
    assert_eq!(count(&doc, 1), 3);
    assert_eq!(doc["lanes"].as_array().unwrap().len(), 2);
    send(
        &mut harness,
        "cut",
        "ops",
        json!({"op": "delete", "span": id}),
    );
    assert_eq!(count(&last(&mut harness, "change"), 1), 2);
    send(&mut harness, "cut", "ops", json!({"op": "lane_remove"}));
    send(
        &mut harness,
        "cut",
        "ops",
        json!([{"op": "lane_remove", "index": 0}, {"op": "lane_remove", "index": 0}]),
    );
    assert_eq!(
        last(&mut harness, "change")["lanes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn history_zoom_and_scrolling() {
    let mut harness = loaded();
    send(&mut harness, "cut", "seek", json!(1));
    send(&mut harness, "cut", "split", json!(null));
    raw(&mut harness);
    send(&mut harness, "cut", "undo", json!(null));
    assert_eq!(count(&last(&mut harness, "change"), 0), 2);
    send(&mut harness, "cut", "redo", json!(null));
    assert_eq!(count(&last(&mut harness, "change"), 0), 3);
    focus(&mut harness);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    press(&mut harness, Modifiers::COMMAND, Key::S);
    let events = raw(&mut harness);
    assert_eq!(json_on(&events, "dirty"), Some(json!(false)));
    assert!(json_on(&events, "save").is_some());
    for name in ["Zoom in", "Zoom out", "Fit"] {
        harness.get_by_label(name).click();
        harness.run_ok();
        harness.run_ok();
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
        phase: egui::TouchPhase::Move,
        source: MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    harness.run_ok();
    drag_with(
        &mut harness,
        PointerButton::Secondary,
        center,
        center + vec2(10.0, 0.0),
    );
}

#[test]
fn a_document_loads_offers_reloads_and_knows_its_own_saves() {
    let mut harness = loaded();
    send(&mut harness, "cut", "seek", json!(1));
    send(&mut harness, "cut", "split", json!(null));
    let changed = last(&mut harness, "change");
    set(&mut harness, "cut", "value", changed);
    assert!(harness.query_by_label("Reload").is_none());
    let other = json!({"lanes": [{"kind": "audio", "spans": [{"src": "x.wav", "duration": 3}]}]});
    set(&mut harness, "cut", "value", other);
    harness.get_by_label("Reload").click();
    harness.run_ok();
    harness.get_by_label_contains("0:01.0 / 0:03.0");
    set(&mut harness, "cut", "value", doc());
    harness.get_by_label_contains("0:01.0 / 0:10.0");
    set(&mut harness, "cut", "value", json!({"lanes": 3}));
    harness.get_by_label_contains("0:01.0 / 0:10.0");
    let mut view = PanelView::new(&compiled(json!({"kind": "lanes", "id": "t"})));
    view.apply(vec![value("t", "value", typed("application/json", "{"))]);
    let broken = bench(view, StandaloneHost::default());
    broken.get_by_label_contains("not the JSON expected");
}

#[test]
fn clocks_read_whole_seconds_once_ticks_are_that_far_apart() {
    assert_eq!(clock(61.25), "1:01.3");
    assert_eq!(tick_label(61.0, 5.0), "1:01");
    assert_eq!(tick_label(1.5, 0.5), "0:01.5");
}
