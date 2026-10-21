//! The pixel canvas: its tools, palette, frames, history, view, loading,
//! reloading and saving.

use std::time::Duration;

use egui::{Color32, ColorImage, Key, Modifiers, PointerButton, Pos2, Rect, pos2, vec2};
use egui_kittest::kittest::Queryable;
use pipeui_core::engine::ElementEvent;
use pipeui_core::payload::Payload;
use serde_json::{Value, json};

use super::*;
use crate::editor::pixel::NAME;
use crate::editor::view::View;
use crate::host::{ImageKey, Picture};

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const CLEAR: [u8; 4] = [0, 0, 0, 0];
const BLUE: [u8; 4] = [0, 0, 255, 255];

/// The canvas's rect.
pub(crate) fn canvas(harness: &Harness<'static, Bench>, name: &str) -> Rect {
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
    let rect = canvas(harness, name);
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
fn png(events: &[ElementEvent], port: &str) -> image::RgbaImage {
    let event = events
        .iter()
        .rev()
        .find(|event| event.port == port)
        .unwrap();
    assert_eq!(event.signal.mime.essence(), "image/png");
    image::load_from_memory(&event.signal.data)
        .unwrap()
        .to_rgba8()
}

/// The pixel at `[x, y]` of the PNG last emitted on `port`, waiting for it.
fn emitted(harness: &mut Harness<'static, Bench>, port: &str, at: [u32; 2]) -> [u8; 4] {
    png(&until(harness, port), port).get_pixel(at[0], at[1]).0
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

/// A 4x3 blank canvas with a red and a green.
fn blank() -> Harness<'static, Bench> {
    harness(
        json!({"kind": "pixel_canvas", "id": "art", "size": "4x3", "palette": ["#ff0000", "#00ff00"], "label": "Art"}),
    )
}

/// The center of pixel `at` of the 4x3 canvas.
fn at(harness: &Harness<'static, Bench>, at: [usize; 2]) -> Pos2 {
    cell(harness, "Art", [4, 3], at)
}

/// Click pixel `at` of the 4x3 canvas.
fn tap(harness: &mut Harness<'static, Bench>, pixel: [usize; 2]) {
    let pos = at(harness, pixel);
    click_at(harness, pos);
}

/// Drag from pixel `from` to `to` of the 4x3 canvas.
fn stroke(harness: &mut Harness<'static, Bench>, from: [usize; 2], to: [usize; 2]) {
    let (from, to) = (at(harness, from), at(harness, to));
    drag(harness, from, to);
}

/// Click cell `at` of a grid of `size` on the canvas called `name`.
pub(crate) fn tap_in(
    harness: &mut Harness<'static, Bench>,
    name: &str,
    size: [usize; 2],
    at: [usize; 2],
) {
    let pos = cell(harness, name, size, at);
    click_at(harness, pos);
}

#[test]
fn the_pencil_and_eraser_paint_and_each_edit_is_emitted_as_png() {
    let mut harness = blank();
    assert_eq!(json_on(&raw(&mut harness), "dirty"), Some(json!(false)));
    tap(&mut harness, [1, 1]);
    let events = until(&mut harness, "change");
    assert_eq!(json_on(&events, "dirty"), Some(json!(true)));
    let picture = png(&events, "change");
    assert_eq!(picture.dimensions(), (4, 3));
    assert_eq!(picture.get_pixel(1, 1).0, RED);
    assert_eq!(picture.get_pixel(0, 0).0, CLEAR);
    stroke(&mut harness, [0, 0], [3, 0]);
    assert_eq!(emitted(&mut harness, "change", [3, 0]), RED);
    press_button(&mut harness, "Eraser");
    stroke(&mut harness, [3, 0], [2, 0]);
    let picture = png(&until(&mut harness, "change"), "change");
    assert_eq!(picture.get_pixel(2, 0).0, CLEAR);
    assert_eq!(picture.get_pixel(1, 0).0, RED);
    // A drag that leaves the canvas paints up to its edge.
    press_button(&mut harness, "Pencil");
    let outside = canvas(&harness, "Art").right_bottom() + vec2(40.0, 40.0);
    let from = at(&harness, [2, 2]);
    drag(&mut harness, from, outside);
    assert_eq!(emitted(&mut harness, "change", [3, 2]), RED);
}

#[test]
fn fill_picker_line_and_rectangle_draw_what_they_say() {
    let mut harness = blank();
    press_button(&mut harness, "Fill");
    tap(&mut harness, [0, 0]);
    assert_eq!(emitted(&mut harness, "change", [3, 2]), RED);
    // Filling with the color already there changes nothing.
    tap(&mut harness, [0, 0]);
    harness.run_ok();
    press_button(&mut harness, "Color #00ff00");
    press_button(&mut harness, "Line");
    stroke(&mut harness, [0, 2], [3, 2]);
    let picture = png(&until(&mut harness, "change"), "change");
    assert_eq!(picture.get_pixel(0, 2).0, GREEN);
    assert_eq!(picture.get_pixel(3, 2).0, GREEN);
    assert_eq!(picture.get_pixel(1, 1).0, RED);
    press_button(&mut harness, "Picker");
    tap(&mut harness, [1, 1]);
    press_button(&mut harness, "Rectangle");
    stroke(&mut harness, [0, 0], [3, 2]);
    let picture = png(&until(&mut harness, "change"), "change");
    assert_eq!(picture.get_pixel(3, 2).0, RED);
    assert_eq!(picture.get_pixel(0, 1).0, RED);
    // The picker took red and handed back the pencil.
    harness.get_by_label("Pencil");
}

#[test]
fn a_selection_is_emitted_cleared_and_dropped() {
    let mut harness = blank();
    press_button(&mut harness, "Fill");
    tap(&mut harness, [0, 0]);
    until(&mut harness, "change");
    press_button(&mut harness, "Select");
    stroke(&mut harness, [2, 2], [1, 1]);
    let events = raw(&mut harness);
    let area = json!({"x": 1, "y": 1, "width": 2, "height": 2, "frame": 0});
    assert_eq!(json_on(&events, "selection"), Some(area));
    harness.get_by_label_contains("selection 2 x 2");
    press(&mut harness, Modifiers::NONE, Key::Delete);
    let picture = png(&until(&mut harness, "change"), "change");
    assert_eq!(picture.get_pixel(1, 1).0, CLEAR);
    assert_eq!(picture.get_pixel(0, 0).0, RED);
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert_eq!(json_on(&raw(&mut harness), "selection"), Some(Value::Null));
    // Clearing with nothing selected does nothing.
    press(&mut harness, Modifiers::NONE, Key::Backspace);
    assert!(raw(&mut harness).is_empty());
    // A new selection drops the old one first.
    stroke(&mut harness, [0, 0], [1, 0]);
    let events = raw(&mut harness);
    let selections: Vec<_> = events.iter().filter(|e| e.port == "selection").collect();
    assert_eq!(selections.len(), 2);
}

#[test]
fn undo_redo_and_save_work_from_buttons_and_keys() {
    let mut harness = blank();
    tap(&mut harness, [0, 0]);
    until(&mut harness, "change");
    press_button(&mut harness, "Undo");
    assert_eq!(emitted(&mut harness, "change", [0, 0]), CLEAR);
    press_button(&mut harness, "Redo");
    assert_eq!(emitted(&mut harness, "change", [0, 0]), RED);
    tap(&mut harness, [1, 0]);
    until(&mut harness, "change");
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(emitted(&mut harness, "change", [1, 0]), CLEAR);
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    assert_eq!(emitted(&mut harness, "change", [1, 0]), RED);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    until(&mut harness, "change");
    press(&mut harness, Modifiers::COMMAND, Key::Y);
    until(&mut harness, "change");
    // Nothing more to redo, or (after two) to undo.
    press(&mut harness, Modifiers::COMMAND, Key::Y);
    for _ in 0..3 {
        press(&mut harness, Modifiers::COMMAND, Key::Z);
    }
    let events = until(&mut harness, "change");
    assert!(events.iter().filter(|e| e.port == "change").count() <= 2);
    press(&mut harness, Modifiers::COMMAND, Key::S);
    let events = until(&mut harness, "save");
    assert_eq!(json_on(&events, "dirty"), Some(json!(false)));
    press_button(&mut harness, "Save");
    until(&mut harness, "save");
}

#[test]
fn tools_zoom_and_frames_answer_their_keys() {
    let mut harness = harness(
        json!({"kind": "pixel_canvas", "id": "anim", "size": "2x2", "frames": 3, "fps": 4, "palette": ["#ff0000"]}),
    );
    harness.get_by_label("Frame 1 of 3");
    // A right-click gives the canvas focus without drawing.
    let center = canvas(&harness, NAME).center();
    harness.hover_at(center);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: center,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    harness.run_ok();
    for key in [Key::E, Key::G, Key::I, Key::L, Key::R, Key::M, Key::B] {
        press(&mut harness, Modifiers::NONE, key);
    }
    press(&mut harness, Modifiers::NONE, Key::CloseBracket);
    harness.get_by_label("Frame 2 of 3");
    press(&mut harness, Modifiers::NONE, Key::OpenBracket);
    press(&mut harness, Modifiers::NONE, Key::OpenBracket);
    harness.get_by_label("Frame 3 of 3");
    press(&mut harness, Modifiers::NONE, Key::Plus);
    press(&mut harness, Modifiers::NONE, Key::Equals);
    press(&mut harness, Modifiers::NONE, Key::Minus);
    press(&mut harness, Modifiers::NONE, Key::Num0);
    press(&mut harness, Modifiers::NONE, Key::Space);
    harness.get_by_label("Stop");
    for _ in 0..3 {
        harness.step();
    }
    press(&mut harness, Modifiers::NONE, Key::Space);
    harness.get_by_label("Play");
}

#[test]
fn frames_step_add_delete_onion_and_play() {
    let mut harness = harness(
        json!({"kind": "pixel_canvas", "id": "anim", "size": "2x2", "frames": 2, "palette": ["#ff0000"]}),
    );
    let size = [2, 2];
    press_button(&mut harness, "Next frame");
    harness.get_by_label("Frame 2 of 2");
    press_button(&mut harness, "Onion skin");
    tap_in(&mut harness, NAME, size, [1, 1]);
    let picture = png(&until(&mut harness, "change"), "change");
    assert_eq!(picture.dimensions(), (4, 2));
    assert_eq!(picture.get_pixel(3, 1).0, RED);
    press_button(&mut harness, "Previous frame");
    harness.get_by_label("Frame 1 of 2");
    press_button(&mut harness, "Add frame");
    harness.get_by_label("Frame 2 of 3");
    assert_eq!(
        png(&until(&mut harness, "change"), "change").dimensions(),
        (6, 2)
    );
    press_button(&mut harness, "Delete frame");
    until(&mut harness, "change");
    press_button(&mut harness, "Delete frame");
    until(&mut harness, "change");
    // One frame left: it stays, and the frame controls give way to Add.
    harness.get_by_label("Add frame").click();
    harness.run_ok();
    harness.get_by_label("Frame 2 of 2");
    press_button(&mut harness, "Play");
    harness.step();
    harness.step();
    press_button(&mut harness, "Stop");
    // Delete the last two frames one by one.
    press_button(&mut harness, "Delete frame");
    until(&mut harness, "change");
    harness.get_by_label("Add frame");
}

#[test]
fn the_view_zooms_pans_and_shows_the_grid_on_request() {
    let mut harness = blank();
    let before = at(&harness, [0, 0]);
    press_button(&mut harness, "Zoom in");
    press_button(&mut harness, "Zoom out");
    press_button(&mut harness, "Zoom out");
    press_button(&mut harness, "Fit");
    assert_eq!(at(&harness, [0, 0]), before);
    let rect = canvas(&harness, "Art");
    drag_with(
        &mut harness,
        PointerButton::Secondary,
        rect.center(),
        rect.center() + vec2(30.0, 0.0),
    );
    drag_with(
        &mut harness,
        PointerButton::Middle,
        rect.center(),
        rect.center() + vec2(0.0, 20.0),
    );
    harness.hover_at(rect.center());
    harness.event(egui::Event::Zoom(2.0));
    harness.run_ok();
    press_button(&mut harness, "Grid");
    press_button(&mut harness, "Grid");
    harness.hover_at(before);
    harness.run_ok();
    harness.get_by_label_contains("4 x 3 px");
}

#[test]
fn the_color_field_takes_a_typed_color() {
    let mut harness = blank();
    let field = harness.get_by_label("Color");
    field.focus();
    harness.run_ok();
    press(&mut harness, Modifiers::COMMAND, Key::A);
    harness.get_by_label("Color").type_text("#00ff00");
    harness.run_ok();
    press(&mut harness, Modifiers::NONE, Key::Enter);
    tap(&mut harness, [0, 0]);
    assert_eq!(emitted(&mut harness, "change", [0, 0]), GREEN);
    // Not a color: the color in hand stays.
    harness.get_by_label("Color").focus();
    harness.run_ok();
    press(&mut harness, Modifiers::COMMAND, Key::A);
    harness.get_by_label("Color").type_text("zz");
    harness.run_ok();
    press(&mut harness, Modifiers::NONE, Key::Enter);
    tap(&mut harness, [1, 0]);
    assert_eq!(emitted(&mut harness, "change", [1, 0]), GREEN);
    // The eraser gives way to the pencil when a color is picked.
    press_button(&mut harness, "Eraser");
    press_button(&mut harness, "Color #ff0000");
    tap(&mut harness, [2, 0]);
    assert_eq!(emitted(&mut harness, "change", [2, 0]), RED);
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
fn a_picture_loads_from_its_file_offers_reloads_and_knows_its_own_saves() {
    let mut harness = harness(json!({"kind": "pixel_canvas", "id": "p", "src": "art/a.png"}));
    harness.get_by_label("Loading...");
    let wanted = harness.state_mut().host.images.take_wanted();
    assert_eq!(wanted[0].key, ImageKey::Path("art/a.png".into()));
    decoded(&mut harness, "art/a.png", picture([RED, GREEN]));
    // Its own colors make the palette.
    harness.get_by_label("Color #00ff00");
    press_button(&mut harness, "Color #00ff00");
    tap_in(&mut harness, NAME, [2, 1], [0, 0]);
    until(&mut harness, "change");
    // Changed on disk while edited: offered, not taken.
    decoded(&mut harness, "art/a.png", picture([RED, RED]));
    harness.get_by_label_contains("Changed outside this editor");
    press_button(&mut harness, "Reload");
    assert!(harness.query_by_label("Reload").is_none());
    harness.get_by_label("Color #ff0000");
    assert_eq!(json_on(&raw(&mut harness), "dirty"), Some(json!(false)));
    tap_in(&mut harness, NAME, [2, 1], [1, 0]);
    until(&mut harness, "change");
    press_button(&mut harness, "Save");
    let saved = png(&until(&mut harness, "save"), "save");
    // The saved file read back is the canvas's own: nothing to reload.
    let back = ColorImage::from_rgba_unmultiplied([2, 1], saved.as_raw());
    decoded(&mut harness, "art/a.png", back);
    assert!(harness.query_by_label("Reload").is_none());
    // Not dirty: a changed file simply loads.
    decoded(&mut harness, "art/a.png", picture([BLUE, BLUE]));
    harness.get_by_label("Color #0000ff");
    // Edited, then the edit itself comes back: still nothing to reload.
    tap_in(&mut harness, NAME, [2, 1], [0, 0]);
    let changed = png(&until(&mut harness, "change"), "change");
    let back = ColorImage::from_rgba_unmultiplied([2, 1], changed.as_raw());
    decoded(&mut harness, "art/a.png", back);
    assert!(harness.query_by_label("Reload").is_none());
}

#[test]
fn a_missing_file_starts_blank_and_a_broken_one_says_why() {
    let mut harness = harness(json!({"kind": "column", "children": [
        {"kind": "pixel_canvas", "id": "new", "src": "art/new.png", "size": "3x2", "label": "New"},
        {"kind": "pixel_canvas", "id": "bad", "src": "art/bad.png", "label": "Bad"}
    ]}));
    let images = &mut harness.state_mut().host.images;
    images.fail(ImageKey::Path("art/new.png".into()), Picture::Missing);
    images.fail(
        ImageKey::Path("art/bad.png".into()),
        Picture::Failed("Broken".into()),
    );
    harness.run_ok();
    harness.get_by_label("New");
    harness.get_by_label_contains("3 x 2 px");
    harness.get_by_label("Broken");
}

#[test]
fn a_palette_port_and_a_picture_on_a_port_are_used() {
    let mut harness = harness(json!({"kind": "pixel_canvas", "id": "p", "frames": 2}));
    apply(
        &mut harness,
        vec![value(
            "p",
            "palette",
            Payload::json(&json!(["#0000ff", 3, "nope"])),
        )],
    );
    harness.get_by_label("Color #0000ff");
    let bytes = Payload::new(decode::mime("image/png"), std::sync::Arc::from(&b"png"[..]));
    let key = ImageKey::Hash(bytes.hash());
    apply(&mut harness, vec![value("p", "src", bytes)]);
    let ctx = harness.ctx.clone();
    // An odd width can't be two frames: it is one.
    let odd = ColorImage::new([3, 1], vec![Color32::BLUE; 3]);
    harness.state_mut().host.images.insert(&ctx, key, odd);
    harness.run_ok();
    harness.get_by_label("Add frame");
    harness.get_by_label_contains("3 x 1 px");
}
