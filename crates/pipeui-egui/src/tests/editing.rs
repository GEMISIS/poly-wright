//! What the editing primitives share, the documents they edit and the ops
//! they apply, tested on their own; and the helpers their element tests
//! draw with.

use std::time::Duration;

use egui::{Color32, Key, Modifiers, PointerButton, Pos2, Rect, pos2, vec2};
use egui_kittest::kittest::Queryable;
use pipeui_core::engine::{ElementEvent, Update};
use pipeui_core::payload::{Payload, Signal};
use serde_json::{Value, json};

use super::*;
use crate::editor::raster_ops::{self, Brush, Cursor, Tool, brush};
use crate::editor::sheet::{Sheet, hex, near, parse_hex};
use crate::editor::spans::{Lanes, fits, kind_of, snap};
use crate::editor::tilemap::{EMPTY, TileMap};
use crate::editor::view::{View, line_between};
use crate::editor::{Arrival, HISTORY, History, arrival};

/// The rect of the widget called `name`.
pub(crate) fn rect_of(harness: &Harness<'static, Bench>, name: &str) -> Rect {
    harness.get_by_label(name).rect()
}

/// The center of cell `at` of a grid of `size` cells fitted to the canvas
/// called `name`.
pub(crate) fn cell(
    harness: &Harness<'static, Bench>,
    name: &str,
    size: [usize; 2],
    at: [usize; 2],
) -> Pos2 {
    let rect = rect_of(harness, name);
    let view = View::fit(rect, vec2(size[0] as f32, size[1] as f32));
    view.screen(rect, pos2(at[0] as f32 + 0.5, at[1] as f32 + 0.5))
}

/// Every event so far, raw; the list is emptied.
pub(crate) fn raw(harness: &mut Harness<'static, Bench>) -> Vec<ElementEvent> {
    std::mem::take(&mut harness.state_mut().events)
}

/// Draw frames until something is emitted on `port` (PNGs are encoded off
/// the UI thread); every event by then.
pub(crate) fn until(harness: &mut Harness<'static, Bench>, port: &str) -> Vec<ElementEvent> {
    let mut seen = Vec::new();
    for _ in 0..1000 {
        harness.run_ok();
        seen.extend(raw(harness));
        if seen.iter().any(|event| event.port == port) {
            return seen;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    unreachable!("nothing on {port}: {seen:?}")
}

/// The last PNG emitted on `port` in `events`, decoded.
pub(crate) fn png(events: &[ElementEvent], port: &str) -> image::RgbaImage {
    let event = events.iter().rev().find(|e| e.port == port).unwrap();
    assert_eq!(event.signal.mime.essence(), "image/png");
    image::load_from_memory(&event.signal.data)
        .unwrap()
        .to_rgba8()
}

/// The last JSON emitted on `port` in `events`.
pub(crate) fn json_on(events: &[ElementEvent], port: &str) -> Option<Value> {
    events
        .iter()
        .rev()
        .find(|event| event.port == port)
        .map(|event| event.signal.as_json().unwrap())
}

/// Drag with `button` from `from` to `to`.
pub(crate) fn drag_with(
    harness: &mut Harness<'static, Bench>,
    button: PointerButton,
    from: Pos2,
    to: Pos2,
) {
    harness.hover_at(from);
    harness.run_ok();
    let press = |pressed, pos| egui::Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    };
    harness.event(press(true, from));
    harness.run_ok();
    for step in 1..=4 {
        harness.hover_at(from + (to - from) * (step as f32 / 4.0));
        harness.run_ok();
    }
    harness.event(press(false, to));
    harness.run_ok();
}

/// Drag with the primary button.
pub(crate) fn drag(harness: &mut Harness<'static, Bench>, from: Pos2, to: Pos2) {
    drag_with(harness, PointerButton::Primary, from, to);
}

/// Click with the secondary button at `pos`.
pub(crate) fn secondary_click(harness: &mut Harness<'static, Bench>, pos: Pos2) {
    harness.hover_at(pos);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    harness.run_ok();
}

/// Press a key with `modifiers` and settle.
pub(crate) fn press(harness: &mut Harness<'static, Bench>, modifiers: Modifiers, key: Key) {
    harness.key_press_modifiers(modifiers, key);
    harness.run_ok();
}

/// Click the node called `name` and settle.
pub(crate) fn press_button(harness: &mut Harness<'static, Bench>, name: &str) {
    harness.get_by_label(name).click();
    harness.run_ok();
}

/// Send `value` as an event on `node.port`, and settle.
pub(crate) fn send(harness: &mut Harness<'static, Bench>, node: &str, port: &str, value: Value) {
    harness.state_mut().view.apply(vec![Update::Port {
        node: node.into(),
        port: port.into(),
        signal: Signal::Event(Payload::json(&value)),
    }]);
    harness.run_ok();
}

/// Set `value` on `node.port`, and settle.
pub(crate) fn set(harness: &mut Harness<'static, Bench>, node: &str, port: &str, value: Value) {
    apply(
        harness,
        vec![super::value(node, port, Payload::json(&value))],
    );
}

/// A panel of `ui` whose `piped` ports (`node.port`) are piped somewhere.
pub(crate) fn piped(ui: Value, piped: &[&str]) -> Harness<'static, Bench> {
    let mut compiled = compiled(ui);
    compiled.edges = piped
        .iter()
        .map(|from| {
            let (node, port) = from.split_once('.').unwrap();
            pipeui_core::compile::Edge {
                from: pipeui_core::doc::PortRef::new(node, port),
                to: pipeui_core::doc::PortRef::new("sink", "in"),
                collect: false,
                debounce_ms: None,
                min_interval_ms: None,
                pointer: String::new(),
                fast: false,
            }
        })
        .collect();
    bench(PanelView::new(&compiled), StandaloneHost::default())
}

#[test]
fn history_forgets_the_oldest_past_its_limit() {
    let mut history = History::default();
    for n in 0..=HISTORY {
        history.record(n);
    }
    let mut now = usize::MAX;
    let mut steps = 0;
    while history.undo(&mut now) {
        steps += 1;
    }
    assert_eq!((steps, now), (HISTORY, 1));
    assert!(history.can_redo() && !history.can_undo());
    assert_eq!(arrival(false, false, true), Arrival::Keep);
}

#[test]
fn colors_read_both_ways_and_compare_within_a_tolerance() {
    let faint = Color32::from_rgba_unmultiplied(255, 0, 0, 128);
    assert_eq!(hex(faint), "#ff000080");
    assert_eq!(parse_hex("#ff000080"), Some(faint));
    for wrong in [
        "ff0000",
        "#ff00",
        "#gg0000",
        "#00gg00",
        "#0000gg",
        "#000000gg",
    ] {
        assert_eq!(parse_hex(wrong), None, "{wrong}");
    }
    let red = Color32::from_rgb(200, 0, 0);
    assert!(near(red, Color32::from_rgb(210, 5, 0), 10));
    assert!(!near(red, Color32::from_rgb(220, 0, 0), 10));
}

/// A 4x3 sheet of two frames, the first filled `#000000`.
fn sheet() -> Sheet {
    let mut sheet = Sheet::blank([4, 3], 2);
    sheet.paint(0, [0, 0, 4, 3], Color32::BLACK);
    sheet
}

/// Apply `op` to `sheet` with red in hand.
fn op(sheet: &mut Sheet, cursor: &mut Cursor, op: Value) {
    raster_ops::apply(sheet, cursor, &op, Color32::RED);
}

#[test]
fn raster_ops_draw_what_they_say_and_leave_cells_off_the_picture() {
    let (mut s, mut c) = (sheet(), Cursor::default());
    let (red, clear) = (Color32::RED, Color32::TRANSPARENT);
    op(
        &mut s,
        &mut c,
        json!({"op": "set", "points": [[0, 0], [9, 9], [-1, 0]]}),
    );
    assert_eq!(s.get(0, [0, 0]), red);
    op(
        &mut s,
        &mut c,
        json!({"op": "set", "x": 1, "y": 0, "color": "#00ff00"}),
    );
    assert_eq!(s.get(0, [1, 0]), Color32::GREEN);
    op(
        &mut s,
        &mut c,
        json!({"op": "erase", "points": [{"x": 0, "y": 0}]}),
    );
    assert_eq!(s.get(0, [0, 0]), clear);
    op(
        &mut s,
        &mut c,
        json!({"op": "line", "from": [-2, 2], "to": [5, 2]}),
    );
    assert_eq!((s.get(0, [0, 2]), s.get(0, [3, 2])), (red, red));
    op(&mut s, &mut c, json!({"op": "line", "from": [0, 0]}));
    op(
        &mut s,
        &mut c,
        json!({"op": "rect", "x": 1, "y": 0, "width": 3, "height": 2, "fill": true, "color": "#0000ff"}),
    );
    assert_eq!(s.get(0, [3, 1]), Color32::BLUE);
    op(
        &mut s,
        &mut c,
        json!({"op": "rect", "x": -1, "y": -1, "width": 3, "height": 3}),
    );
    assert_eq!((s.get(0, [1, 1]), s.get(0, [0, 0])), (red, clear));
    op(
        &mut s,
        &mut c,
        json!({"op": "rect", "x": 0, "y": 0, "width": 0, "height": 3}),
    );
    op(
        &mut s,
        &mut c,
        json!({"op": "rect", "x": 9, "y": 9, "width": 2, "height": 2, "fill": true}),
    );
    op(
        &mut s,
        &mut c,
        json!({"op": "fill", "x": 3, "y": 2, "color": "#ffffff", "tolerance": 255}),
    );
    assert_eq!(s.get(0, [0, 0]), Color32::WHITE);
    op(&mut s, &mut c, json!({"op": "fill", "x": 30, "y": 2}));
    op(
        &mut s,
        &mut c,
        json!({"op": "replace", "from": "#ffffff", "to": "#00000000"}),
    );
    assert_eq!(s.get(0, [2, 2]), clear);
    op(&mut s, &mut c, json!({"op": "replace", "from": "#ffffff"}));
    // Stamps: given pixels, a region copied, and neither.
    op(
        &mut s,
        &mut c,
        json!({"op": "stamp", "x": 2, "y": 1, "width": 2, "pixels": ["#ff0000", 7, "#00ff00", "#0000ff"]}),
    );
    assert_eq!((s.get(0, [2, 1]), s.get(0, [3, 1])), (red, clear));
    assert_eq!(s.get(0, [3, 2]), Color32::BLUE);
    op(
        &mut s,
        &mut c,
        json!({"op": "stamp", "x": 0, "y": 0, "from": {"x": 2, "y": 1, "width": 1, "height": 1, "frame": 0}}),
    );
    assert_eq!(s.get(0, [0, 0]), red);
    op(
        &mut s,
        &mut c,
        json!({"op": "stamp", "x": 0, "y": 0, "from": {"x": 9, "y": 9, "width": 1, "height": 1}}),
    );
    op(&mut s, &mut c, json!({"op": "stamp"}));
    // Clears: an area, the selection, the whole frame.
    op(
        &mut s,
        &mut c,
        json!({"op": "clear", "x": 0, "y": 0, "width": 1, "height": 1}),
    );
    assert_eq!(s.get(0, [0, 0]), clear);
    op(
        &mut s,
        &mut c,
        json!({"op": "clear", "x": 9, "y": 9, "width": 1, "height": 1}),
    );
    op(
        &mut s,
        &mut c,
        json!({"op": "select", "x": 3, "y": 2, "width": 5, "height": 5}),
    );
    assert_eq!((c.selection, c.selected), (Some([3, 2, 1, 1]), true));
    op(&mut s, &mut c, json!({"op": "clear"}));
    assert_eq!(s.get(0, [3, 2]), clear);
    op(&mut s, &mut c, json!({"op": "select"}));
    assert_eq!(c.selection, None);
    op(&mut s, &mut c, json!({"op": "set", "x": 2, "y": 2}));
    op(&mut s, &mut c, json!({"op": "clear"}));
    assert_eq!(s.get(0, [2, 2]), clear);
    // Frames: in another frame, added, picked, deleted.
    op(
        &mut s,
        &mut c,
        json!({"op": "set", "x": 0, "y": 0, "frame": 1}),
    );
    assert_eq!(s.get(1, [0, 0]), red);
    op(&mut s, &mut c, json!({"op": "frame_add"}));
    assert_eq!((s.frames.len(), c.frame), (3, 1));
    op(&mut s, &mut c, json!({"op": "frame_select", "frame": 2}));
    assert_eq!(c.frame, 2);
    op(&mut s, &mut c, json!({"op": "frame_select", "frame": 7}));
    op(&mut s, &mut c, json!({"op": "frame_delete"}));
    assert_eq!((s.frames.len(), c.frame), (2, 1));
    op(&mut s, &mut c, json!({"op": "nope"}));
    op(&mut s, &mut c, json!(3));
    // Points and areas that don't read are skipped.
    let before = s.clone();
    op(
        &mut s,
        &mut c,
        json!({"op": "set", "points": [[], [1], ["a", 1], [1, "b"], {"x": 1}, {"y": 1}]}),
    );
    op(
        &mut s,
        &mut c,
        json!({"op": "rect", "y": 0, "width": 1, "height": 1}),
    );
    op(
        &mut s,
        &mut c,
        json!({"op": "rect", "x": 0, "width": 1, "height": 1}),
    );
    op(
        &mut s,
        &mut c,
        json!({"op": "rect", "x": 0, "y": 0, "height": 1}),
    );
    op(
        &mut s,
        &mut c,
        json!({"op": "rect", "x": 0, "y": 0, "width": 1}),
    );
    op(
        &mut s,
        &mut c,
        json!({"op": "stamp", "x": 0, "y": 0, "from": {}}),
    );
    op(
        &mut s,
        &mut c,
        json!({"op": "stamp", "x": 0, "y": 0, "width": 1}),
    );
    op(
        &mut s,
        &mut c,
        json!({"op": "stamp", "x": 0, "y": 0, "width": 1, "pixels": "#ff0000"}),
    );
    assert_eq!(s, before);
    // A replace leaves the colors that aren't near.
    op(
        &mut s,
        &mut c,
        json!({"op": "set", "x": 0, "y": 0, "color": "#123456"}),
    );
    op(
        &mut s,
        &mut c,
        json!({"op": "replace", "from": "#123456", "to": "#654321"}),
    );
    assert_eq!(s.get(c.frame, [0, 0]), Color32::from_rgb(0x65, 0x43, 0x21));
    // The only frame stays.
    let mut one = Sheet::blank([1, 1], 1);
    assert_eq!(one.remove_frame(0), 0);
    assert_eq!(one.frames.len(), 1);
}

#[test]
fn tools_are_named_or_described() {
    assert_eq!(brush(&json!("fill")).tool, Tool::Fill);
    assert_eq!(brush(&json!("lasso")).tool, Tool::None);
    let described =
        brush(&json!({"tool": "rect", "fill": true, "color": "#ff0000", "tolerance": 400}));
    assert_eq!(
        described,
        Brush {
            tool: Tool::Rect,
            color: Some(Color32::RED),
            filled: true,
            tolerance: 255,
        }
    );
    assert_eq!(line_between([0, 0], [-2, 1]).len(), 3);
}

#[test]
fn a_map_takes_layer_and_object_edits() {
    let mut map = TileMap::blank([3, 2], [8, 8], &["ground".to_owned()]);
    assert_eq!(map.cell([3, 0]), None);
    assert_eq!(map.cell([0, 9]), None);
    map.put(0, [-1, 0], 4);
    map.put(0, [2, 1], 4);
    assert_eq!(map.get(0, [2, 1]), 4);
    assert_eq!(map.clip([-1, -1, 2, 2]), Some([0, 0, 1, 1]));
    assert_eq!(map.clip([5, 5, 1, 1]), None);
    let top = map.add_layer(None, None);
    assert_eq!((top, map.layers[1].name.as_str()), (1, "layer 2"));
    map.add_layer(Some("under"), Some(0));
    assert_eq!(map.layer_named(&json!("under")), Some(0));
    assert_eq!(map.layer_named(&json!({"index": 2})), Some(2));
    assert_eq!(map.layer_named(&json!(9)), None);
    map.move_layer(0, 9);
    assert_eq!(map.layers[2].name, "under");
    map.move_layer(9, 0);
    map.set_layer(
        0,
        &json!({"name": "base", "visible": false, "locked": true}),
    );
    map.set_layer(9, &json!({"name": "x"}));
    assert_eq!(
        map.layer_list()[0],
        json!({"name": "base", "visible": false, "locked": true})
    );
    let json = map.json();
    assert_eq!(json["layers"][0]["locked"], json!(true));
    assert!(json["layers"][1].get("locked").is_none());
    map.remove_layer(0);
    map.remove_layer(0);
    map.remove_layer(0);
    map.remove_layer(5);
    assert_eq!(map.layers.len(), 1);
    assert_eq!(map.layers[0].tiles, vec![EMPTY; 6]);
    let at = map.add_object("spawn", [1.0, 1.0]);
    assert_eq!(map.object("o1"), Some(at));
    assert_eq!(map.update_object(&json!({"id": "nope"})), None);
    assert_eq!(map.update_object(&json!({"type": "x"})), None);
    assert_eq!(map.update_object(&json!({"id": "o1", "x": "far"})), None);
    assert_eq!(
        map.update_object(&json!({"id": "o1", "x": 2, "y": 0.5})),
        Some(at)
    );
    assert_eq!(
        (
            map.objects[at].x,
            map.objects[at].y,
            map.objects[at].kind.as_str()
        ),
        (2.0, 0.5, "spawn")
    );
}

#[test]
fn spans_move_trim_split_and_add_by_their_kind() {
    let mut doc = Lanes::read(&json!({"lanes": [
        {"id": "v", "name": "Video", "kind": "video", "spans": [
            {"id": "a", "src": "a.mp4", "start": 0, "duration": 4, "in": 1}]},
        {"id": "x", "kind": "", "spans": [{"id": "a", "start": 1, "duration": 0}]},
        {"id": "x", "name": "Music", "kind": "audio"}
    ]}))
    .unwrap();
    // Duplicate and empty ids are fixed; a span with no length gets one.
    assert_eq!(doc.lanes[1].kind, "any");
    assert_eq!(doc.lanes[2].id, "l3");
    assert_eq!(doc.lanes[1].spans[0].id, "s1");
    assert_eq!(doc.lanes[1].spans[0].duration, 5.0);
    assert_eq!(doc.lane_named(&json!("l3")), Some(2));
    assert_eq!(doc.lane_named(&json!(1)), Some(1));
    assert_eq!(doc.lane_named(&json!(true)), None);
    // A video span stays out of the audio lane.
    doc.move_span("a", 2, 2.0);
    assert_eq!(doc.find("a"), Some((0, 0)));
    doc.move_span("a", 1, 2.0);
    assert_eq!(doc.find("a"), Some((1, 1)));
    doc.move_span("nope", 0, 1.0);
    // A span with a source can't start before it does.
    doc.trim_in("a", 0.0);
    assert_eq!(
        (doc.span("a").unwrap().start, doc.span("a").unwrap().from),
        (1.0, 0.0)
    );
    doc.trim_in("s1", 0.5);
    assert_eq!(doc.span("s1").unwrap().from, 0.0);
    doc.trim_out("a", 0.0);
    assert_eq!(doc.span("a").unwrap().duration, 0.1);
    doc.trim_out("a", 5.0);
    assert_eq!(doc.split("a", 1.05), None);
    let second = doc.split("a", 3.0).unwrap();
    assert_eq!(doc.span(&second).unwrap().from, 2.0);
    let plain = doc.split("s1", 2.0).unwrap();
    assert_eq!(doc.span(&plain).unwrap().from, 0.0);
    assert_eq!(doc.split("nope", 1.0), None);
    doc.remove(&second);
    doc.remove("nope");
    doc.trim_in("nope", 1.0);
    doc.trim_out("nope", 1.0);
    // Added: on a lane given, else the first that takes it, else a new one.
    let music = doc.add(&json!({"op": "add", "src": "m.wav", "lane": 2}), Some(2));
    assert_eq!(doc.find(&music).unwrap().0, 2);
    let still = doc.add(&json!({"src": "t.png", "start": 3, "id": "a"}), Some(2));
    assert_eq!(doc.find(&still).unwrap().0, 1);
    assert_eq!(
        doc.add(&json!({"id": "fresh", "duration": 1}), None),
        "fresh"
    );
    let mut typed = Lanes::read(&json!({"lanes": [{"kind": "video"}]})).unwrap();
    let new = typed.add(&json!({"kind": "subtitle", "duration": 0}), None);
    assert_eq!(typed.lanes[1].name, "Subtitle");
    assert_eq!(typed.span(&new).unwrap().duration, 5.0);
    let broken = typed.add(&json!({"start": "soon"}), None);
    assert_eq!(typed.span(&broken).unwrap().label(), broken);
    assert_eq!(typed.span(&new).unwrap().label(), new);
    assert_eq!(kind_of("a/b.MOV"), "video");
    assert_eq!(kind_of("noext"), "any");
    assert!(fits("any", "video") && !fits("audio", "video"));
    assert_eq!(snap(1.02, &[1.0, 2.0], 0.05), 1.0);
    assert!(Lanes::read(&json!({"lanes": 3})).is_err());
    assert_eq!(Lanes::blank().lanes.len(), 1);
}
