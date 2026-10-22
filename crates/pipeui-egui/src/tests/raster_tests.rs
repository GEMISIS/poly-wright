//! `raster`: the tool it is given painting natively, its ops, history,
//! frames, view, loading, reloading and saving.

use egui::{Color32, ColorImage, Key, Modifiers, PointerButton, vec2};
use egui_kittest::kittest::Queryable;
use pipeui_core::payload::Payload;
use pipeui_core::wellknown::FILE_REF;
use serde_json::{Value, json};

use super::editing::{
    cell, drag, drag_with, json_on, piped, png, press, press_button, raw, rect_of, secondary_click,
    send, set, until,
};
use super::*;
use crate::editor::raster::NAME;
use crate::host::{ImageKey, Picture};

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const CLEAR: [u8; 4] = [0, 0, 0, 0];
const BLUE: [u8; 4] = [0, 0, 255, 255];

/// A 4x3 blank raster painting red, its pointer piped.
fn blank() -> Harness<'static, Bench> {
    piped(
        json!({"kind": "raster", "id": "art", "size": "4x3", "color": "#ff0000", "label": "Art"}),
        &["art.pointer"],
    )
}

/// The center of pixel `at` of the 4x3 raster.
fn at(harness: &Harness<'static, Bench>, at: [usize; 2]) -> egui::Pos2 {
    cell(harness, "Art", [4, 3], at)
}

/// Click pixel `at`.
fn tap(harness: &mut Harness<'static, Bench>, pixel: [usize; 2]) {
    let pos = at(harness, pixel);
    click_at(harness, pos);
}

/// Drag from pixel `from` to `to`.
fn stroke(harness: &mut Harness<'static, Bench>, from: [usize; 2], to: [usize; 2]) {
    let (from, to) = (at(harness, from), at(harness, to));
    drag(harness, from, to);
}

/// The pixel at `[x, y]` of the PNG next emitted on `port`.
fn emitted(harness: &mut Harness<'static, Bench>, port: &str, [x, y]: [u32; 2]) -> [u8; 4] {
    png(&until(harness, port), port).get_pixel(x, y).0
}

/// Give the raster `tool`.
fn tool(harness: &mut Harness<'static, Bench>, tool: Value) {
    set(harness, "art", "tool", tool);
}

#[test]
fn the_pencil_and_eraser_paint_and_say_where() {
    let mut harness = blank();
    let first = raw(&mut harness);
    assert_eq!(json_on(&first, "dirty"), Some(json!(false)));
    assert_eq!(json_on(&first, "can_undo"), Some(json!(false)));
    tap(&mut harness, [1, 1]);
    let events = until(&mut harness, "change");
    assert_eq!(json_on(&events, "dirty"), Some(json!(true)));
    assert_eq!(json_on(&events, "can_undo"), Some(json!(true)));
    let down = events.iter().find(|e| e.port == "pointer").unwrap();
    let down = down.signal.as_json().unwrap();
    assert_eq!(down["type"], "down");
    assert_eq!(
        down["hit"],
        json!({"x": 1, "y": 1, "frame": 0, "button": "primary"})
    );
    let picture = png(&events, "change");
    assert_eq!(picture.dimensions(), (4, 3));
    assert_eq!(picture.get_pixel(1, 1).0, RED);
    stroke(&mut harness, [0, 0], [3, 0]);
    let events = until(&mut harness, "change");
    let kinds: Vec<Value> = events
        .iter()
        .filter(|e| e.port == "pointer")
        .map(|e| e.signal.as_json().unwrap()["type"].clone())
        .collect();
    assert!(kinds.contains(&json!("drag")) && kinds.contains(&json!("up")));
    assert_eq!(png(&events, "change").get_pixel(3, 0).0, RED);
    tool(&mut harness, json!("eraser"));
    stroke(&mut harness, [3, 0], [2, 0]);
    let picture = png(&until(&mut harness, "change"), "change");
    assert_eq!(picture.get_pixel(2, 0).0, CLEAR);
    assert_eq!(picture.get_pixel(1, 0).0, RED);
    // A color given hands the pencil back; a drag off the canvas paints to
    // its edge.
    set(&mut harness, "art", "color", json!("#00ff00"));
    let outside = rect_of(&harness, "Art").right_bottom() + vec2(40.0, 40.0);
    let from = at(&harness, [2, 2]);
    drag(&mut harness, from, outside);
    assert_eq!(emitted(&mut harness, "change", [3, 2]), GREEN);
    // A secondary click says where, and draws nothing.
    let pos = at(&harness, [0, 2]);
    secondary_click(&mut harness, pos);
    let events = raw(&mut harness);
    let click = json_on(&events, "pointer").unwrap();
    assert_eq!(
        (click["type"].clone(), click["hit"]["button"].clone()),
        (json!("click"), json!("secondary"))
    );
    assert!(json_on(&events, "change").is_none());
}

#[test]
fn fill_picker_line_rectangles_and_none_draw_what_they_say() {
    let mut harness = blank();
    tool(&mut harness, json!("fill"));
    tap(&mut harness, [0, 0]);
    assert_eq!(emitted(&mut harness, "change", [3, 2]), RED);
    // Filling with the color already there changes nothing.
    tap(&mut harness, [0, 0]);
    assert!(json_on(&raw(&mut harness), "change").is_none());
    tool(&mut harness, json!({"tool": "line", "color": "#00ff00"}));
    stroke(&mut harness, [0, 2], [3, 2]);
    let picture = png(&until(&mut harness, "change"), "change");
    assert_eq!(
        (picture.get_pixel(0, 2).0, picture.get_pixel(3, 2).0),
        (GREEN, GREEN)
    );
    tool(&mut harness, json!("picker"));
    tap(&mut harness, [0, 2]);
    assert_eq!(json_on(&raw(&mut harness), "color"), Some(json!("#00ff00")));
    tool(&mut harness, json!("rect"));
    stroke(&mut harness, [0, 0], [3, 1]);
    let picture = png(&until(&mut harness, "change"), "change");
    assert_eq!(
        (picture.get_pixel(0, 1).0, picture.get_pixel(0, 0).0),
        (GREEN, GREEN)
    );
    tool(
        &mut harness,
        json!({"tool": "rect", "fill": true, "color": "#0000ff"}),
    );
    stroke(&mut harness, [1, 1], [2, 2]);
    let picture = png(&until(&mut harness, "change"), "change");
    assert_eq!(picture.get_pixel(2, 2).0, BLUE);
    tool(&mut harness, json!("none"));
    stroke(&mut harness, [0, 0], [3, 2]);
    let events = raw(&mut harness);
    assert!(json_on(&events, "change").is_none());
    assert!(json_on(&events, "pointer").is_some());
}

#[test]
fn a_selection_is_emitted_cleared_and_dropped() {
    let mut harness = blank();
    tool(&mut harness, json!("fill"));
    tap(&mut harness, [0, 0]);
    until(&mut harness, "change");
    tool(&mut harness, json!("select"));
    stroke(&mut harness, [2, 2], [1, 1]);
    let area = json!({"x": 1, "y": 1, "width": 2, "height": 2, "frame": 0});
    assert_eq!(json_on(&raw(&mut harness), "selection"), Some(area));
    harness.get_by_label_contains("selection 2 x 2");
    press(&mut harness, Modifiers::NONE, Key::Delete);
    let picture = png(&until(&mut harness, "change"), "change");
    assert_eq!(
        (picture.get_pixel(1, 1).0, picture.get_pixel(0, 0).0),
        (CLEAR, RED)
    );
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert_eq!(json_on(&raw(&mut harness), "selection"), Some(Value::Null));
    // Clearing with nothing selected does nothing.
    press(&mut harness, Modifiers::NONE, Key::Backspace);
    assert!(json_on(&raw(&mut harness), "change").is_none());
}

#[test]
fn ops_edit_as_one_step_and_an_event_brings_its_value() {
    let mut harness = blank();
    send(
        &mut harness,
        "art",
        "ops",
        json!([{"op": "set", "points": [[0, 0], [1, 0]]}, {"op": "select", "x": 0, "y": 0, "width": 2, "height": 1}]),
    );
    let events = until(&mut harness, "change");
    assert_eq!(png(&events, "change").get_pixel(1, 0).0, RED);
    assert_eq!(json_on(&events, "selection").unwrap()["width"], 2);
    send(
        &mut harness,
        "art",
        "ops",
        json!({"type": "click", "value": {"op": "frame_add"}}),
    );
    let picture = png(&until(&mut harness, "change"), "change");
    assert_eq!(picture.dimensions(), (8, 3));
    harness.get_by_label_contains("frame 2 of 2");
    // One undo takes back the whole batch.
    send(&mut harness, "art", "undo", json!(null));
    until(&mut harness, "change");
    send(&mut harness, "art", "undo", json!(null));
    assert_eq!(emitted(&mut harness, "change", [1, 0]), CLEAR);
    send(&mut harness, "art", "redo", json!(null));
    assert_eq!(emitted(&mut harness, "change", [1, 0]), RED);
    // An op that changes nothing is no step.
    send(&mut harness, "art", "ops", json!({"op": "nope"}));
    assert!(json_on(&raw(&mut harness), "change").is_none());
    send(&mut harness, "art", "save", json!({"type": "click"}));
    let events = until(&mut harness, "save");
    assert_eq!(json_on(&events, "dirty"), Some(json!(false)));
}

#[test]
fn undo_redo_and_save_answer_their_keys() {
    let mut harness = blank();
    tap(&mut harness, [0, 0]);
    until(&mut harness, "change");
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(emitted(&mut harness, "change", [0, 0]), CLEAR);
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    assert_eq!(emitted(&mut harness, "change", [0, 0]), RED);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    until(&mut harness, "change");
    press(&mut harness, Modifiers::COMMAND, Key::Y);
    until(&mut harness, "change");
    // Nothing more to redo.
    press(&mut harness, Modifiers::COMMAND, Key::Y);
    assert!(json_on(&raw(&mut harness), "change").is_none());
    press(&mut harness, Modifiers::COMMAND, Key::S);
    until(&mut harness, "save");
}

#[test]
fn frames_step_play_show_a_strip_and_an_onion_skin() {
    let mut harness = harness(
        json!({"kind": "raster", "id": "anim", "size": "2x2", "frames": 3,
        "fps": 4, "strip": true, "onion": true, "grid": false}),
    );
    harness.get_by_label_contains("frame 1 of 3");
    let center = rect_of(&harness, NAME).center();
    secondary_click(&mut harness, center);
    press(&mut harness, Modifiers::NONE, Key::CloseBracket);
    harness.get_by_label_contains("frame 2 of 3");
    press(&mut harness, Modifiers::NONE, Key::OpenBracket);
    press(&mut harness, Modifiers::NONE, Key::OpenBracket);
    harness.get_by_label_contains("frame 3 of 3");
    press_button(&mut harness, "Frame 1");
    harness.get_by_label_contains("frame 1 of 3");
    set(&mut harness, "anim", "onion", json!(false));
    press(&mut harness, Modifiers::NONE, Key::Space);
    for _ in 0..3 {
        harness.step();
    }
    press(&mut harness, Modifiers::NONE, Key::Space);
    send(&mut harness, "anim", "play", json!(null));
    harness.step();
    send(&mut harness, "anim", "play", json!(null));
}

#[test]
fn the_view_zooms_pans_and_fits() {
    let mut harness = blank();
    let before = at(&harness, [0, 0]);
    press_button(&mut harness, "Zoom in");
    harness.run_ok();
    press_button(&mut harness, "Zoom out");
    press_button(&mut harness, "Fit");
    harness.run_ok();
    assert_eq!(at(&harness, [0, 0]), before);
    let rect = rect_of(&harness, "Art");
    tap(&mut harness, [0, 0]);
    for key in [Key::Plus, Key::Equals, Key::Minus, Key::Num0] {
        press(&mut harness, Modifiers::NONE, key);
    }
    let shift = vec2(30.0, 0.0);
    drag_with(
        &mut harness,
        PointerButton::Secondary,
        rect.center(),
        rect.center() + shift,
    );
    drag_with(
        &mut harness,
        PointerButton::Middle,
        rect.center(),
        rect.center() + shift,
    );
    harness.hover_at(rect.center());
    harness.event(egui::Event::Zoom(2.0));
    harness.run_ok();
    harness.hover_at(before);
    harness.run_ok();
    harness.get_by_label_contains("4 x 3 px");
}

/// A 2x1 picture of `colors`.
fn picture(colors: [[u8; 4]; 2]) -> ColorImage {
    let pixels = colors
        .iter()
        .map(|[r, g, b, a]| Color32::from_rgba_unmultiplied(*r, *g, *b, *a))
        .collect();
    ColorImage::new([2, 1], pixels)
}

/// Put `image` in the host's cache as `path`, as a host does once decoded.
fn decoded(harness: &mut Harness<'static, Bench>, path: &str, image: ColorImage) {
    let ctx = harness.ctx.clone();
    let key = ImageKey::Path(path.to_owned());
    let images = &mut harness.state_mut().host.images;
    images.forget(&key);
    images.insert(&ctx, key, image);
    harness.run_ok();
}

#[test]
fn a_picture_loads_offers_reloads_and_knows_its_own_saves() {
    let mut harness = harness(json!({"kind": "raster", "id": "p", "src": "art/a.png",
        "tool": "pencil", "color": "#00ff00"}));
    harness.get_by_label("Loading...");
    let wanted = harness.state_mut().host.images.take_wanted();
    assert_eq!(wanted[0].key, ImageKey::Path("art/a.png".into()));
    decoded(&mut harness, "art/a.png", picture([RED, GREEN]));
    let size = [2, 1];
    let pos = cell(&harness, NAME, size, [0, 0]);
    click_at(&mut harness, pos);
    until(&mut harness, "change");
    // Changed on disk while edited: offered, not taken.
    decoded(&mut harness, "art/a.png", picture([RED, RED]));
    harness.get_by_label_contains("Changed outside this editor");
    press_button(&mut harness, "Reload");
    assert!(harness.query_by_label("Reload").is_none());
    assert_eq!(json_on(&raw(&mut harness), "dirty"), Some(json!(false)));
    let pos = cell(&harness, NAME, size, [1, 0]);
    click_at(&mut harness, pos);
    until(&mut harness, "change");
    press(&mut harness, Modifiers::COMMAND, Key::S);
    let saved = png(&until(&mut harness, "save"), "save");
    // The saved file read back is the raster's own: nothing to reload.
    let back = ColorImage::from_rgba_unmultiplied([2, 1], saved.as_raw());
    decoded(&mut harness, "art/a.png", back);
    assert!(harness.query_by_label("Reload").is_none());
    // Not dirty: a changed file simply loads.
    decoded(&mut harness, "art/a.png", picture([BLUE, BLUE]));
    // Edited, then the edit itself comes back: still nothing to reload.
    let pos = cell(&harness, NAME, size, [0, 0]);
    click_at(&mut harness, pos);
    let changed = png(&until(&mut harness, "change"), "change");
    let back = ColorImage::from_rgba_unmultiplied([2, 1], changed.as_raw());
    decoded(&mut harness, "art/a.png", back);
    assert!(harness.query_by_label("Reload").is_none());
}

#[test]
fn a_missing_file_starts_blank_and_a_broken_one_says_why() {
    // Tall, so every canvas has the room it asks for.
    let ui = json!({"kind": "column", "children": [
        {"kind": "raster", "id": "new", "src": "art/new.png", "size": "3x2", "label": "New"},
        {"kind": "raster", "id": "bad", "src": "art/bad.png", "label": "Bad"},
        {"kind": "raster", "id": "odd", "size": "ax3", "height": 200, "label": "Odd"},
        {"kind": "raster", "id": "odder", "size": "3xb", "label": "Odder"}
    ]});
    let tall = egui::vec2(800.0, 1800.0);
    let mut harness = sized(
        PanelView::new(&compiled(ui)),
        StandaloneHost::default(),
        tall,
    );
    let images = &mut harness.state_mut().host.images;
    images.fail(ImageKey::Path("art/new.png".into()), Picture::Missing);
    images.fail(
        ImageKey::Path("art/bad.png".into()),
        Picture::Failed("Broken".into()),
    );
    harness.run_ok();
    harness.get_by_label_contains("3 x 2 px");
    harness.get_by_label("Broken");
    assert_eq!(rect_of(&harness, "Odd").height(), 200.0);
    assert_eq!(harness.get_all_by_label_contains("32 x 32 px").count(), 2);
}

#[test]
fn a_picture_on_its_port_is_used_and_an_odd_width_is_one_frame() {
    let mut harness = harness(json!({"kind": "raster", "id": "p", "frames": 2}));
    let bytes = Payload::new(decode::mime("image/png"), std::sync::Arc::from(&b"png"[..]));
    let key = ImageKey::Hash(bytes.hash());
    apply(&mut harness, vec![value("p", "src", bytes)]);
    let ctx = harness.ctx.clone();
    let odd = ColorImage::new([3, 1], vec![Color32::BLUE; 3]);
    harness.state_mut().host.images.insert(&ctx, key, odd);
    harness.run_ok();
    harness.get_by_label_contains("3 x 1 px");
}

#[test]
fn another_file_is_edited_afresh_and_an_empty_path_is_a_picture_not_made_yet() {
    let mut harness = harness(json!({"kind": "raster", "id": "p", "size": "4x3",
        "tool": "pencil", "color": "#00ff00"}));
    let file = |path: &str| typed(FILE_REF, &format!(r#"{{"path": "{path}"}}"#));
    apply(&mut harness, vec![value("p", "src", file("art/a.png"))]);
    decoded(&mut harness, "art/a.png", picture([RED, GREEN]));
    let pos = cell(&harness, NAME, [2, 1], [0, 0]);
    click_at(&mut harness, pos);
    until(&mut harness, "change");
    // Another item's picture: its own pixels, never the last one's edits.
    apply(&mut harness, vec![value("p", "src", file("art/b.png"))]);
    harness.get_by_label("Loading...");
    decoded(
        &mut harness,
        "art/b.png",
        ColorImage::new([3, 1], vec![Color32::BLUE; 3]),
    );
    harness.get_by_label_contains("3 x 1 px");
    assert!(harness.query_by_label("Reload").is_none());
    // An item with no picture yet: a blank one of the raster's size.
    apply(&mut harness, vec![value("p", "src", file(""))]);
    harness.get_by_label_contains("4 x 3 px");
    let pos = cell(&harness, NAME, [4, 3], [1, 1]);
    click_at(&mut harness, pos);
    until(&mut harness, "change");
    // Saved, it gets a file: the edits stay, nothing to reload.
    press(&mut harness, Modifiers::COMMAND, Key::S);
    let saved = png(&until(&mut harness, "save"), "save");
    let back = ColorImage::from_rgba_unmultiplied([4, 3], saved.as_raw());
    apply(&mut harness, vec![value("p", "src", file("art/c.png"))]);
    decoded(&mut harness, "art/c.png", back);
    harness.get_by_label_contains("4 x 3 px");
    assert!(harness.query_by_label("Reload").is_none());
}

#[test]
fn a_press_off_the_picture_does_nothing() {
    let mut harness = blank();
    let rect = rect_of(&harness, "Art");
    let off = rect.left_center() + vec2(2.0, 0.0);
    click_at(&mut harness, off);
    drag(&mut harness, off, rect.center());
    assert!(json_on(&raw(&mut harness), "change").is_none());
}

#[test]
fn a_canvas_shrinks_to_leave_its_footer_in_view() {
    let ui = json!({"kind": "raster", "id": "r", "size": "4x4", "height": 700, "label": "Tall"});
    let short = sized(
        PanelView::new(&compiled(ui.clone())),
        StandaloneHost::default(),
        egui::vec2(800.0, 500.0),
    );
    let canvas = rect_of(&short, "Tall");
    let zoom = short.get_by_label("Zoom in").rect();
    // Asked for 700 in 500: the canvas gives way and the zoom row shows.
    assert!(canvas.height() < 500.0, "{canvas:?}");
    assert!(zoom.bottom() <= 500.0, "{zoom:?}");
    let tall = sized(
        PanelView::new(&compiled(ui)),
        StandaloneHost::default(),
        egui::vec2(800.0, 1000.0),
    );
    assert_eq!(rect_of(&tall, "Tall").height(), 700.0);
}
