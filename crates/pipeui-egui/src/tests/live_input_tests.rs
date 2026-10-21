//! The live_view element's input: pointer and wheel mapped into frame
//! pixels, the fast path, focus and reserved keys, `size`, view-only
//! mirrors, and visibility.

use egui::{
    Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, Pos2, Rect, TouchPhase, pos2, vec2,
};
use egui_kittest::kittest::Queryable;
use pipeui_core::engine::Update;
use pipeui_core::payload::{Payload, Signal};
use pipeui_core::wellknown::SurfaceInput;
use serde_json::{Value, json};

use super::live_view_tests::{
    AppBench, FakeFrame, app_harness, descriptor, drain, element, on, show, src,
};
use super::*;
use crate::live_view::fit::{self, Fit};

/// The frame's size in the tests.
const SIZE: egui::Vec2 = egui::vec2(200.0, 100.0);

/// A live view `view` with a 200×100 frame, and its box; everything so
/// far drained.
fn live(extra: Value) -> (Harness<'static, AppBench>, Rect) {
    live_in(element(extra))
}

/// [`live`] for a view inside `ui`.
fn live_in(ui: Value) -> (Harness<'static, AppBench>, Rect) {
    let mut harness = app_harness(ui);
    src(&mut harness, descriptor("live", json!({})));
    show(&mut harness, FakeFrame::filled([200, 100], [0, 0, 0, 255]));
    drain(&mut harness);
    let content = harness.get_by_label("Game: Live").rect();
    (harness, content)
}

/// The screen point over frame pixel (`x`, `y`) in `content`.
fn at(content: Rect, x: f32, y: f32) -> Pos2 {
    let dest = fit::place(Fit::Contain, SIZE, content, 1.0);
    fit::to_screen(pos2(x, y), dest, SIZE)
}

/// A button event.
fn button(pos: Pos2, pressed: bool, modifiers: Modifiers) -> Event {
    Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers,
    }
}

/// Queue `events` for one frame and run it.
fn frame(harness: &mut Harness<'static, AppBench>, events: Vec<Event>) {
    harness.input_mut().events.extend(events);
    harness.step();
    harness.run_ok();
}

/// The input messages so far.
fn inputs(harness: &mut Harness<'static, AppBench>) -> Vec<Value> {
    on(harness, "input")
}

/// A pointer message as the protocol writes it.
fn pointer(kind: &str, x: f64, y: f64, extra: Value) -> Value {
    let mut event = json!({"t": "pointer", "kind": kind, "x": x, "y": y, "mods": []});
    for (key, value) in extra.as_object().into_iter().flatten() {
        event[key] = value.clone();
    }
    event
}

/// A wheel event of `unit` moving content by `delta`.
fn wheel(unit: MouseWheelUnit, delta: egui::Vec2) -> Event {
    Event::MouseWheel {
        unit,
        delta,
        phase: TouchPhase::Move,
        source: MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn pointer_and_wheel_map_into_frame_pixels() {
    let (mut harness, content) = live(json!({}));
    harness.hover_at(at(content, 50.0, 25.0));
    harness.run_ok();
    assert_eq!(
        inputs(&mut harness),
        [
            pointer("enter", 50.0, 25.0, json!({})),
            pointer("move", 50.0, 25.0, json!({}))
        ]
    );
    // Moves in one frame are coalesced to the last.
    let moves = [(60.0, 30.0), (70.0, 35.0), (80.0, 40.0)];
    let moves = moves
        .map(|(x, y)| Event::PointerMoved(at(content, x, y)))
        .to_vec();
    frame(&mut harness, moves);
    assert_eq!(
        inputs(&mut harness),
        [pointer("move", 80.0, 40.0, json!({}))]
    );
    // Down and up carry the button and the modifiers; a drag keeps the
    // pointer, even off the frame.
    frame(
        &mut harness,
        vec![button(at(content, 10.0, 90.0), true, Modifiers::SHIFT)],
    );
    let events = inputs(&mut harness);
    let down = pointer(
        "down",
        10.0,
        90.0,
        json!({"button": "left", "mods": ["shift"]}),
    );
    assert!(events.contains(&down), "{events:?}");
    frame(
        &mut harness,
        vec![Event::PointerMoved(at(content, -20.0, 50.0))],
    );
    let held = json!({"buttons": ["left"]});
    assert_eq!(
        inputs(&mut harness),
        [
            pointer("leave", -20.0, 50.0, json!({})),
            pointer("move", -20.0, 50.0, held)
        ]
    );
    frame(
        &mut harness,
        vec![button(at(content, -20.0, 50.0), false, Modifiers::NONE)],
    );
    let up = pointer("up", -20.0, 50.0, json!({"button": "left"}));
    assert_eq!(inputs(&mut harness), [up]);
    // A release that didn't start over the frame isn't the app's.
    frame(
        &mut harness,
        vec![button(at(content, -20.0, 50.0), false, Modifiers::NONE)],
    );
    assert!(inputs(&mut harness).is_empty());
    // The wheel, in lines, points and pages, scrolling down positive.
    harness.hover_at(at(content, 100.0, 50.0));
    harness.run_ok();
    inputs(&mut harness);
    let dest = fit::place(Fit::Contain, SIZE, content, 1.0);
    let per_point = f64::from(SIZE.x / dest.width());
    let wheels = vec![
        wheel(MouseWheelUnit::Line, vec2(0.0, 3.0)),
        wheel(MouseWheelUnit::Point, vec2(-10.0, 0.0)),
        wheel(MouseWheelUnit::Page, vec2(0.0, -1.0)),
    ];
    frame(&mut harness, wheels);
    let message = |dx: f64, dy: f64, unit: &str| json!({"t": "wheel", "dx": dx, "dy": dy, "unit": unit, "x": 100.0, "y": 50.0, "mods": []});
    let px = (10.0 * per_point * 100.0).round() / 100.0;
    assert_eq!(
        inputs(&mut harness),
        [
            message(0.0, -3.0, "lines"),
            message(px, 0.0, "pixels"),
            message(0.0, 100.0, "pixels")
        ]
    );
    // In the letterbox the pointer has left; a wheel there isn't the app's.
    let letterbox = pos2(content.left() + 4.0, content.center().y);
    frame(
        &mut harness,
        vec![
            Event::PointerMoved(letterbox),
            wheel(MouseWheelUnit::Line, vec2(0.0, 1.0)),
        ],
    );
    let events = inputs(&mut harness);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["kind"], "leave");
}

#[test]
fn a_gone_pointer_cancels_and_leaves() {
    let (mut harness, content) = live(json!({}));
    frame(
        &mut harness,
        vec![
            Event::PointerMoved(at(content, 5.0, 5.0)),
            button(at(content, 5.0, 5.0), true, Modifiers::NONE),
        ],
    );
    inputs(&mut harness);
    frame(&mut harness, vec![Event::PointerGone]);
    let kinds: Vec<Value> = inputs(&mut harness)
        .iter()
        .filter(|event| event["t"] == "pointer")
        .map(|event| event["kind"].clone())
        .collect();
    assert_eq!(kinds, [json!("cancel"), json!("leave")]);
    frame(&mut harness, vec![Event::PointerGone]);
    assert!(inputs(&mut harness).is_empty());
}

#[test]
fn popups_over_the_view_keep_the_pointer() {
    let (mut harness, content) = live(json!({}));
    let over = at(content, 100.0, 50.0);
    harness.state_mut().cover = Some(Rect::from_center_size(over, vec2(40.0, 40.0)));
    harness.run_ok();
    harness.hover_at(over);
    harness.run_ok();
    assert!(inputs(&mut harness).is_empty());
    harness.hover_at(at(content, 10.0, 10.0));
    harness.run_ok();
    assert_eq!(inputs(&mut harness)[0]["kind"], "enter");
}

#[test]
fn the_fast_path_takes_input_before_the_port() {
    let (mut harness, content) = live(json!({}));
    harness.state_mut().host.fake.fast = true;
    harness.hover_at(at(content, 20.0, 20.0));
    harness.run_ok();
    assert!(inputs(&mut harness).is_empty());
    let delivered = std::mem::take(&mut harness.state_mut().host.fake.delivered);
    let kinds: Vec<Value> = delivered
        .iter()
        .map(|event| serde_json::to_value(event).unwrap()["kind"].clone())
        .collect();
    assert_eq!(kinds, [json!("enter"), json!("move")]);
    assert_eq!(harness.state().host.fake.from, ["view", "view"]);
    harness.state_mut().host.fake.fast = false;
    harness.hover_at(at(content, 30.0, 20.0));
    harness.run_ok();
    assert_eq!(inputs(&mut harness).len(), 1);
}

#[test]
fn nothing_reaches_an_app_that_isnt_connected() {
    let mut harness = app_harness(element(json!({})));
    src(&mut harness, descriptor("waiting", json!({})));
    drain(&mut harness);
    let content = harness.get_by_label("Game: Waiting").rect();
    harness.hover_at(at(content, 20.0, 20.0));
    harness.run_ok();
    assert!(inputs(&mut harness).is_empty());
}

/// A key event.
fn key(key: Key, physical: Option<Key>, pressed: bool, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: physical,
        pressed,
        repeat: false,
        modifiers,
    }
}

/// A key message.
fn key_message(kind: &str, code: &str, mods: Value) -> Value {
    json!({"t": "key", "kind": kind, "code": code, "repeat": false, "mods": mods})
}

/// The keys and text the panel left in the input, emptied.
fn leftover(harness: &mut Harness<'static, AppBench>) -> Vec<Event> {
    std::mem::take(&mut harness.state_mut().leftover)
}

#[test]
fn a_click_focuses_and_the_app_gets_its_keys() {
    let panel = json!({"kind": "column", "children": [
        element(json!({})),
        {"kind": "button", "id": "ok", "label": "OK"}
    ]});
    let (mut harness, content) = live_in(panel);
    harness.state_mut().host.fake.reserved =
        vec![egui::KeyboardShortcut::new(Modifiers::COMMAND, Key::K)];
    // Keys before focus aren't the app's.
    frame(
        &mut harness,
        vec![
            key(Key::W, None, true, Modifiers::NONE),
            key(Key::W, None, false, Modifiers::NONE),
        ],
    );
    assert!(inputs(&mut harness).is_empty());
    leftover(&mut harness);
    harness.hover_at(at(content, 50.0, 50.0));
    frame(
        &mut harness,
        vec![
            button(at(content, 50.0, 50.0), true, Modifiers::NONE),
            button(at(content, 50.0, 50.0), false, Modifiers::NONE),
        ],
    );
    assert_eq!(on(&mut harness, "focus"), [json!(true)]);
    let events = inputs(&mut harness);
    assert!(
        events.contains(&json!({"t": "focus", "focused": true})),
        "{events:?}"
    );
    let typed = vec![
        key(Key::W, None, true, Modifiers::NONE),
        key(Key::Z, Some(Key::Y), false, Modifiers::ALT),
        Event::Text("é".into()),
        key(Key::W, None, true, Modifiers::COMMAND),
        key(Key::K, None, true, Modifiers::COMMAND),
        key(Key::Tab, None, true, Modifiers::CTRL),
        key(Key::Escape, None, true, Modifiers::NONE),
        key(Key::ArrowLeft, None, true, Modifiers::NONE),
        Event::PointerMoved(at(content, 50.0, 50.0)),
    ];
    frame(&mut harness, typed);
    assert_eq!(
        inputs(&mut harness),
        [
            pointer("move", 50.0, 50.0, json!({})),
            key_message("down", "KeyW", json!([])),
            key_message("up", "KeyY", json!(["alt"])),
            json!({"t": "text", "text": "é"}),
            key_message("down", "Tab", json!(["ctrl"])),
            key_message("down", "Escape", json!([])),
            key_message("down", "ArrowLeft", json!([])),
        ]
    );
    // What the app took is gone from the input; the reserved shortcuts stay.
    let left: Vec<(Key, Modifiers)> = leftover(&mut harness)
        .into_iter()
        .filter_map(|event| match event {
            Event::Key { key, modifiers, .. } => Some((key, modifiers)),
            _ => None,
        })
        .collect();
    assert!(left.contains(&(Key::W, Modifiers::COMMAND)), "{left:?}");
    assert!(left.contains(&(Key::K, Modifiers::COMMAND)), "{left:?}");
    assert!(!left.contains(&(Key::W, Modifiers::NONE)), "{left:?}");
    assert!(
        on(&mut harness, "focus").is_empty(),
        "Escape and arrows keep focus"
    );
    // Tab moves focus out, and isn't the app's.
    frame(
        &mut harness,
        vec![key(Key::Tab, None, true, Modifiers::NONE)],
    );
    harness.run_ok();
    assert_eq!(on(&mut harness, "focus"), [json!(false)]);
    assert_eq!(
        inputs(&mut harness),
        [json!({"t": "focus", "focused": false})]
    );
    // The focus port gives it back; a click elsewhere takes it away.
    let focus = Update::Port {
        node: "view".into(),
        port: "focus".into(),
        signal: Signal::Event(Payload::json(&json!(true))),
    };
    harness.state_mut().view.apply(vec![focus]);
    harness.run_ok();
    assert_eq!(on(&mut harness, "focus"), [json!(true)]);
    let elsewhere = pos2(content.left() + 4.0, content.top() + 4.0);
    frame(&mut harness, vec![button(elsewhere, true, Modifiers::NONE)]);
    assert_eq!(on(&mut harness, "focus"), [json!(false)]);
}

#[test]
fn hover_focus_follows_the_pointer() {
    let (mut harness, content) = live(json!({"focus_on": "hover"}));
    harness.hover_at(at(content, 50.0, 50.0));
    harness.run_ok();
    assert_eq!(on(&mut harness, "focus"), [json!(true)]);
    harness.hover_at(pos2(content.left() + 2.0, content.center().y));
    harness.run_ok();
    assert_eq!(on(&mut harness, "focus"), [json!(false)]);
}

#[test]
fn an_app_that_reconnects_hears_it_has_focus() {
    let (mut harness, content) = live(json!({}));
    harness.hover_at(at(content, 50.0, 50.0));
    frame(
        &mut harness,
        vec![button(at(content, 50.0, 50.0), true, Modifiers::NONE)],
    );
    drain(&mut harness);
    src(&mut harness, descriptor("waiting", json!({})));
    src(&mut harness, descriptor("live", json!({})));
    let events = inputs(&mut harness);
    assert_eq!(events, [json!({"t": "focus", "focused": true})]);
}

/// The sizes offered so far.
fn sizes(harness: &mut Harness<'static, AppBench>) -> Vec<Value> {
    on(harness, "size")
}

#[test]
fn size_is_offered_at_once_then_once_it_settles() {
    let mut harness = app_harness(element(json!({})));
    let first = sizes(&mut harness);
    assert_eq!(first.len(), 1);
    let content = harness
        .get_by_label(&format!("{}: Not running", crate::UNTITLED))
        .rect();
    assert_eq!(
        first[0],
        json!({"width": content.width().round() as u64, "height": content.height().round() as u64, "scale": 1.0})
    );
    harness.set_size(vec2(600.0, 600.0));
    harness.step();
    harness.set_size(vec2(500.0, 600.0));
    harness.step();
    harness.step();
    assert!(
        sizes(&mut harness).is_empty(),
        "it waits for the box to settle"
    );
    for _ in 0..4 {
        harness.step();
    }
    let settled = sizes(&mut harness);
    assert_eq!(settled.len(), 1);
    assert!(settled[0]["width"].as_f64().unwrap() < 500.0);
    harness.run_ok();
    assert!(sizes(&mut harness).is_empty());
}

#[test]
fn a_fixed_resolution_is_offered_as_is() {
    let mut harness = app_harness(element(json!({"resolution": "640x360"})));
    assert_eq!(
        sizes(&mut harness),
        [json!({"width": 640, "height": 360, "scale": 1.0})]
    );
    harness.set_size(vec2(500.0, 600.0));
    harness.run_ok();
    for _ in 0..5 {
        harness.step();
    }
    assert!(sizes(&mut harness).is_empty());
    for bad in ["big", "0x10", "10x9000", "10x"] {
        let mut harness = app_harness(element(json!({"resolution": bad})));
        let offered = sizes(&mut harness);
        assert_ne!(offered[0]["width"], 0, "{bad}");
        assert_ne!(offered[0], json!({"width": 10}), "{bad}");
    }
}

#[test]
fn a_view_only_mirror_sends_nothing() {
    let (mut harness, content) = live(json!({"interactive": false}));
    harness.hover_at(at(content, 50.0, 50.0));
    frame(
        &mut harness,
        vec![button(at(content, 50.0, 50.0), true, Modifiers::NONE)],
    );
    harness.key_press(Key::W);
    let focus = Update::Port {
        node: "view".into(),
        port: "focus".into(),
        signal: Signal::Event(Payload::json(&json!(true))),
    };
    let other = Update::Port {
        node: "view".into(),
        port: "other".into(),
        signal: Signal::Event(Payload::json(&json!(true))),
    };
    harness.state_mut().view.apply(vec![focus, other]);
    harness.run_ok();
    let ports: Vec<String> = drain(&mut harness)
        .into_iter()
        .map(|(port, _)| port)
        .collect();
    assert!(ports.iter().all(|port| port == "state"), "{ports:?}");
    src(&mut harness, descriptor("stalled", json!({})));
    let ports: Vec<String> = drain(&mut harness)
        .into_iter()
        .map(|(port, _)| port)
        .collect();
    assert_eq!(ports, ["state"]);
    // Only the host hears it hidden, on the fast path; the port never.
    harness.state_mut().host.fake.fast = true;
    let bench = harness.state_mut();
    assert!(bench.view.hidden(&mut bench.host).is_empty());
    let delivered = std::mem::take(&mut harness.state_mut().host.fake.delivered);
    assert_eq!(delivered, [SurfaceInput::Visible { visible: false }]);
    harness.state_mut().host.fake.fast = false;
    harness.run_ok();
    assert!(drain(&mut harness).iter().all(|(port, _)| port == "state"));
}

#[test]
fn hidden_views_tell_the_app() {
    let tabs = json!({"kind": "tabs", "id": "t", "labels": ["View", "Other"], "children": [
        element(json!({})),
        {"kind": "text", "text": "Elsewhere"}
    ]});
    let (mut harness, content) = live_in(tabs);
    harness.hover_at(at(content, 50.0, 50.0));
    frame(
        &mut harness,
        vec![button(at(content, 50.0, 50.0), true, Modifiers::NONE)],
    );
    drain(&mut harness);
    let pick = |tab: u64| value("t", "selected", Payload::json(&json!(tab)));
    harness.state_mut().view.apply(vec![pick(1)]);
    harness.run_ok();
    let events = drain(&mut harness);
    let input: Vec<&Value> = events
        .iter()
        .filter(|(port, _)| port == "input")
        .map(|(_, value)| value)
        .collect();
    assert_eq!(
        input,
        [
            &json!({"t": "pointer", "kind": "cancel", "x": 50.0, "y": 50.0, "mods": []}),
            &json!({"t": "pointer", "kind": "leave", "x": 50.0, "y": 50.0, "mods": []}),
            &json!({"t": "focus", "focused": false}),
            &json!({"t": "visible", "visible": false}),
        ]
    );
    assert!(events.contains(&("focus".to_owned(), json!(false))));
    harness.state_mut().view.apply(vec![pick(0)]);
    harness.run_ok();
    assert_eq!(
        inputs(&mut harness),
        [json!({"t": "visible", "visible": true})]
    );
    // A host that stops drawing the panel says so.
    let bench = harness.state_mut();
    let events = bench.view.hidden(&mut bench.host);
    let hidden: Vec<Value> = events
        .iter()
        .map(|event| event.signal.as_json().unwrap())
        .collect();
    assert_eq!(hidden, [json!({"t": "visible", "visible": false})]);
    let bench = harness.state_mut();
    assert!(bench.view.hidden(&mut bench.host).is_empty());
    harness.run_ok();
    assert_eq!(
        inputs(&mut harness),
        [json!({"t": "visible", "visible": true})]
    );
}

#[test]
fn a_view_with_no_room_is_hidden() {
    let mut harness = app_harness(element(json!({"height": 10})));
    src(&mut harness, descriptor("live", json!({})));
    let events = inputs(&mut harness);
    assert_eq!(events, [json!({"t": "visible", "visible": false})]);
    harness.run_ok();
    assert!(inputs(&mut harness).is_empty());
}
