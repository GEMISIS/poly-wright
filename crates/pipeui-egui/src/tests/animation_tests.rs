//! `animation`: states and frames edited by its buttons and ops, frames
//! painted on its embedded raster, one history for both, the preview,
//! loading, reloading, the bundle it saves, and each record's own edits.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use egui::{Color32, ColorImage, Key, Modifiers, Pos2, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use pipeui_core::compile::Edge;
use pipeui_core::doc::PortRef;
use pipeui_core::engine::ElementEvent;
use pipeui_core::wellknown::{SUBJECT, SUBJECT_PARAM};
use serde_json::{Value, json};

use super::editing::{
    cell, drag, json_on, piped, press, press_button, raw, rect_of, send, set, until,
};
use super::*;
use crate::editor::anim_doc::{
    Animation, Blank, MAX_FRAMES, MAX_STATES, Pick, Pictures, Plan, sanitize,
};
use crate::editor::animation::{
    ADD_FRAME, ADD_STATE, CANCEL, DONE, DUPLICATE, EARLIER, KEY_POSE, LATER, NAME_FIELD, PAUSE,
    PLAY, REFUSED, REMOVE_FRAME, REMOVE_STATE, RENAME, SPEED,
};
use crate::host::{ImageKey, Picture};
use crate::media::LOADING;
use crate::view::ElemState;

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const CLEAR: [u8; 4] = [0, 0, 0, 0];

/// A blank animation of 4x3 frames, idle and walk at 10 fps, painting red,
/// its pointer piped.
fn blank() -> Harness<'static, Bench> {
    piped(
        json!({"kind": "animation", "id": "a", "label": "Anim", "frame_size": "4x3",
               "fps": 10, "states": ["idle", "walk"], "color": "#ff0000"}),
        &["a.pointer"],
    )
}

/// The center of pixel `pixel` of the 4x3 canvas.
fn at(harness: &Harness<'static, Bench>, pixel: [usize; 2]) -> Pos2 {
    cell(harness, "Anim", [4, 3], pixel)
}

/// Click pixel `pixel`.
fn tap(harness: &mut Harness<'static, Bench>, pixel: [usize; 2]) {
    let pos = at(harness, pixel);
    click_at(harness, pos);
}

/// The last bundle on `port` in `events`: its fields but the sheet, and
/// the sheet decoded.
fn bundle(events: &[ElementEvent], port: &str) -> (Value, image::RgbaImage) {
    let mut value = json_on(events, port).unwrap();
    let sheet = value.as_object_mut().unwrap().remove("sheet").unwrap();
    let png = STANDARD.decode(sheet.as_str().unwrap()).unwrap();
    (value, image::load_from_memory(&png).unwrap().to_rgba8())
}

/// The next bundle emitted on `port`.
fn next(harness: &mut Harness<'static, Bench>, port: &str) -> (Value, image::RgbaImage) {
    bundle(&until(harness, port), port)
}

/// The states' names a bundle lists.
fn names(meta: &Value) -> Vec<String> {
    meta["states"]
        .as_array()
        .unwrap()
        .iter()
        .map(|state| state["name"].as_str().unwrap().to_owned())
        .collect()
}

/// What the element last said is shown.
fn shown(harness: &mut Harness<'static, Bench>) -> Option<Value> {
    json_on(&raw(harness), "state")
}

/// A `width` x `height` picture of one color.
fn plain([width, height]: [usize; 2], [r, g, b, a]: [u8; 4]) -> ColorImage {
    let color = Color32::from_rgba_unmultiplied(r, g, b, a);
    ColorImage::new([width, height], vec![color; width * height])
}

/// Put `image` in the host's cache as `path`, as a host does once decoded.
fn decoded(harness: &mut Harness<'static, Bench>, path: &str, image: ColorImage) {
    let ctx = harness.ctx.clone();
    let key = ImageKey::Path(path.to_owned());
    harness.state_mut().host.images.insert(&ctx, key, image);
    harness.run_ok();
}

/// Whether the control called `label` can't be pressed.
fn disabled(harness: &Harness<'static, Bench>, label: &str) -> bool {
    harness.get_by_label(label).accesskit_node().is_disabled()
}

/// Replace what the focused field holds with `text`.
fn retype(harness: &mut Harness<'static, Bench>, text: &str) {
    press(harness, Modifiers::COMMAND, Key::A);
    harness.get_by_label(NAME_FIELD).type_text(text);
    harness.run_ok();
}

#[test]
fn a_blank_animation_paints_its_frame_with_one_history() {
    let mut harness = blank();
    let first = raw(&mut harness);
    assert_eq!(json_on(&first, "dirty"), Some(json!(false)));
    assert_eq!(
        json_on(&first, "state"),
        Some(json!({"state": "idle", "frame": 0}))
    );
    // Nothing to undo yet.
    send(&mut harness, "a", "undo", json!(null));
    assert!(json_on(&raw(&mut harness), "change").is_none());
    tap(&mut harness, [1, 1]);
    let events = until(&mut harness, "change");
    assert_eq!(json_on(&events, "dirty"), Some(json!(true)));
    assert_eq!(json_on(&events, "can_undo"), Some(json!(true)));
    let down = json_on(&events, "pointer").unwrap();
    assert_eq!(down["hit"]["frame"], 0);
    let (meta, sheet) = bundle(&events, "change");
    let state = |name: &str| json!({"name": name, "fps": 10, "loop": true, "frames": 1});
    assert_eq!(
        meta,
        json!({"frame_size": "4x3", "fps": 10, "states": [state("idle"), state("walk")]})
    );
    assert_eq!(sheet.dimensions(), (4, 6));
    assert_eq!(sheet.get_pixel(1, 1).0, RED);
    assert_eq!(sheet.get_pixel(1, 4).0, CLEAR);
    // A stroke is one step, emitted once when it ends.
    let (from, to) = (at(&harness, [0, 0]), at(&harness, [3, 0]));
    drag(&mut harness, from, to);
    let events = until(&mut harness, "change");
    assert_eq!(events.iter().filter(|e| e.port == "change").count(), 1);
    assert_eq!(bundle(&events, "change").1.get_pixel(3, 0).0, RED);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    let (_, sheet) = next(&mut harness, "change");
    assert_eq!(
        (sheet.get_pixel(3, 0).0, sheet.get_pixel(1, 1).0),
        (CLEAR, RED)
    );
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    assert_eq!(next(&mut harness, "change").1.get_pixel(3, 0).0, RED);
    send(&mut harness, "a", "undo", json!(null));
    let events = until(&mut harness, "change");
    assert_eq!(json_on(&events, "can_redo"), Some(json!(true)));
    send(&mut harness, "a", "redo", json!(null));
    until(&mut harness, "change");
    press(&mut harness, Modifiers::COMMAND, Key::S);
    let events = until(&mut harness, "save");
    assert_eq!(json_on(&events, "dirty"), Some(json!(false)));
    let (meta, sheet) = bundle(&events, "save");
    assert_eq!(names(&meta), ["idle", "walk"]);
    assert_eq!(sheet.get_pixel(0, 0).0, RED);
}

#[test]
fn states_are_added_picked_renamed_and_removed() {
    let mut harness = blank();
    raw(&mut harness);
    press_button(&mut harness, ADD_STATE);
    let (meta, sheet) = next(&mut harness, "change");
    assert_eq!(names(&meta), ["idle", "walk", "state-3"]);
    assert_eq!(sheet.dimensions(), (4, 9));
    assert_eq!(
        shown(&mut harness),
        None,
        "said with the change, already taken"
    );
    // A row lights when hovered, and shows its state when pressed.
    harness.get_by_label("walk").hover();
    harness.run_ok();
    press_button(&mut harness, "idle");
    assert_eq!(
        shown(&mut harness),
        Some(json!({"state": "idle", "frame": 0}))
    );
    // Renamed with Enter: a usable name is kept, cleaned.
    press_button(&mut harness, RENAME);
    retype(&mut harness, "Idle Hop!");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert_eq!(
        names(&next(&mut harness, "change").0),
        ["idle-hop", "walk", "state-3"]
    );
    assert!(harness.query_by_label(NAME_FIELD).is_none());
    // A name taken, or none, is refused: the field stays with a note.
    press_button(&mut harness, RENAME);
    retype(&mut harness, "Walk");
    press_button(&mut harness, DONE);
    harness.get_by_label(REFUSED);
    harness.get_by_label(NAME_FIELD).focus();
    harness.run_ok();
    retype(&mut harness, "");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    harness.get_by_label(REFUSED);
    // Escape, or Cancel, drops it.
    harness.get_by_label(NAME_FIELD).focus();
    harness.run_ok();
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert!(harness.query_by_label(NAME_FIELD).is_none());
    press_button(&mut harness, RENAME);
    press_button(&mut harness, CANCEL);
    assert!(harness.query_by_label(NAME_FIELD).is_none());
    assert!(json_on(&raw(&mut harness), "change").is_none());
    // Removed: the shown state goes; the last one stays.
    press_button(&mut harness, REMOVE_STATE);
    assert_eq!(names(&next(&mut harness, "change").0), ["walk", "state-3"]);
    press_button(&mut harness, REMOVE_STATE);
    until(&mut harness, "change");
    assert!(disabled(&harness, REMOVE_STATE));
}

#[test]
fn frames_are_added_copied_moved_picked_and_removed() {
    let mut harness = blank();
    tap(&mut harness, [0, 0]);
    until(&mut harness, "change");
    press_button(&mut harness, DUPLICATE);
    let (meta, sheet) = next(&mut harness, "change");
    assert_eq!(meta["states"][0]["frames"], 2);
    assert_eq!(
        (sheet.get_pixel(0, 0).0, sheet.get_pixel(4, 0).0),
        (RED, RED)
    );
    // The walk row is as long, its cells past its one frame transparent.
    assert_eq!(sheet.dimensions(), (8, 6));
    press_button(&mut harness, ADD_FRAME);
    let (_, sheet) = next(&mut harness, "change");
    assert_eq!(sheet.get_pixel(8, 0).0, CLEAR);
    assert_eq!(
        shown(&mut harness),
        None,
        "said with the change, already taken"
    );
    tap(&mut harness, [1, 0]);
    until(&mut harness, "change");
    // The third frame moves earlier, and back.
    press_button(&mut harness, EARLIER);
    let (_, sheet) = next(&mut harness, "change");
    let row = |sheet: &image::RgbaImage| [0, 4, 5, 8, 9].map(|x| sheet.get_pixel(x, 0).0);
    assert_eq!(row(&sheet), [RED, CLEAR, RED, RED, CLEAR]);
    press_button(&mut harness, LATER);
    let (_, sheet) = next(&mut harness, "change");
    assert_eq!(row(&sheet), [RED, RED, CLEAR, CLEAR, RED]);
    assert!(disabled(&harness, LATER));
    // A thumbnail shows its frame; the keys step through them.
    harness.get_by_label("Frame 2").hover();
    harness.run_ok();
    press_button(&mut harness, "Frame 1");
    assert_eq!(
        shown(&mut harness),
        Some(json!({"state": "idle", "frame": 0}))
    );
    assert!(disabled(&harness, EARLIER));
    press(&mut harness, Modifiers::NONE, Key::CloseBracket);
    assert_eq!(shown(&mut harness).unwrap()["frame"], 1);
    press(&mut harness, Modifiers::NONE, Key::OpenBracket);
    press(&mut harness, Modifiers::NONE, Key::OpenBracket);
    assert_eq!(shown(&mut harness).unwrap()["frame"], 2);
    press_button(&mut harness, REMOVE_FRAME);
    until(&mut harness, "change");
    press_button(&mut harness, REMOVE_FRAME);
    let (meta, _) = next(&mut harness, "change");
    assert_eq!(meta["states"][0]["frames"], 1);
    assert!(disabled(&harness, REMOVE_FRAME));
}

#[test]
fn ops_edit_structure_and_pixels_as_one_step() {
    let mut harness = blank();
    raw(&mut harness);
    let batch = json!([
        {"op": "state_add", "name": "Run Fast"},
        {"op": "set", "x": 0, "y": 0},
        {"op": "frame_duplicate"},
        {"op": "fps", "fps": 12}
    ]);
    send(&mut harness, "a", "ops", batch);
    let (meta, sheet) = next(&mut harness, "change");
    assert_eq!(names(&meta), ["idle", "walk", "run-fast"]);
    assert_eq!(
        meta["states"][2],
        json!({"name": "run-fast", "fps": 12, "loop": true, "frames": 2})
    );
    assert_eq!(
        (sheet.get_pixel(0, 6).0, sheet.get_pixel(4, 6).0),
        (RED, RED)
    );
    send(&mut harness, "a", "undo", json!(null));
    assert_eq!(names(&next(&mut harness, "change").0), ["idle", "walk"]);
    // States by name or index; a selection only says what is shown.
    send(
        &mut harness,
        "a",
        "ops",
        json!({"op": "state_select", "state": "idle"}),
    );
    let events = raw(&mut harness);
    assert!(json_on(&events, "change").is_none());
    assert_eq!(json_on(&events, "state").unwrap()["state"], "idle");
    let rename = json!([
        {"op": "state_rename", "state": "walk", "name": "Stroll"},
        {"op": "fps", "state": 1, "fps": 100},
        {"op": "state_select", "state": "nope"},
        {"op": "state_select", "state": true},
        {"op": "state_select", "state": 9},
        {"op": "state_add"}
    ]);
    send(&mut harness, "a", "ops", rename);
    let (meta, _) = next(&mut harness, "change");
    assert_eq!(names(&meta), ["idle", "stroll", "state-3"]);
    assert_eq!(meta["states"][1]["fps"], 60);
    // Removing a state before the one shown keeps it shown; after it, too.
    send(
        &mut harness,
        "a",
        "ops",
        json!({"op": "state_remove", "state": 0}),
    );
    assert_eq!(
        names(&next(&mut harness, "change").0),
        ["stroll", "state-3"]
    );
    let lit = |harness: &Harness<'static, Bench>, name: &str| {
        harness.get_by_label(name).accesskit_node().toggled()
    };
    assert_eq!(
        lit(&harness, "state-3"),
        Some(egui::accesskit::Toggled::True)
    );
    let frames = json!([
        {"op": "state_select", "state": 0},
        {"op": "state_remove", "state": 1},
        {"op": "frame_add"},
        {"op": "frame_add"},
        {"op": "frame_select", "frame": 7},
        {"op": "frame_move", "to": 0},
        {"op": "frame_move"},
        {"op": "set", "x": 1, "y": 1, "color": "#00ff00"},
        {"op": "frame_delete"},
        {"op": "select", "x": 0, "y": 0, "width": 2, "height": 1}
    ]);
    send(&mut harness, "a", "ops", frames);
    let events = until(&mut harness, "change");
    assert_eq!(json_on(&events, "selection").unwrap()["width"], 2);
    let (meta, sheet) = bundle(&events, "change");
    assert_eq!(names(&meta), ["stroll"]);
    assert_eq!(meta["states"][0]["frames"], 2);
    assert_eq!(sheet.get_pixel(1, 1).0, CLEAR);
    // Ops that change nothing are no step.
    send(&mut harness, "a", "ops", json!({"op": "nope"}));
    assert!(json_on(&raw(&mut harness), "change").is_none());
}

#[test]
fn the_preview_plays_at_the_state_s_speed() {
    let mut harness = harness(json!({"kind": "animation", "id": "a", "label": "Anim",
        "tool": "none"}));
    // With no states named, a new document has one idle state.
    harness.get_by_label("idle");
    let doc = json!({"frame_size": "2x2", "fps": 30, "states": [
        {"name": "idle", "frames": 4},
        {"name": "once", "frames": 3, "fps": 60, "loop": false}
    ]});
    set(&mut harness, "a", "value", doc);
    harness.get_by_label("Frame 1 of 4");
    press_button(&mut harness, PLAY);
    harness.get_by_label(PAUSE);
    for _ in 0..8 {
        harness.step();
    }
    assert!(harness.query_by_label("Frame 1 of 4").is_none());
    press_button(&mut harness, PAUSE);
    harness.get_by_label("Frame 1 of 4");
    // The play port, and Space on the canvas.
    send(&mut harness, "a", "play", json!(null));
    harness.get_by_label(PAUSE);
    send(&mut harness, "a", "play", json!(null));
    let center = rect_of(&harness, "Anim").center();
    click_at(&mut harness, center);
    press(&mut harness, Modifiers::NONE, Key::Space);
    harness.get_by_label(PAUSE);
    press(&mut harness, Modifiers::NONE, Key::Space);
    harness.get_by_label(PLAY);
    // A state that doesn't loop plays once.
    press_button(&mut harness, "once");
    press_button(&mut harness, PLAY);
    for _ in 0..30 {
        harness.step();
    }
    harness.run_ok();
    harness.get_by_label(PLAY);
    assert!(json_on(&raw(&mut harness), "change").is_none());
}

#[test]
fn the_speed_field_edits_the_shown_state_once_let_go() {
    let mut harness = blank();
    raw(&mut harness);
    let field = rect_of(&harness, SPEED);
    drag(
        &mut harness,
        field.center(),
        field.center() + vec2(30.0, 0.0),
    );
    let (meta, _) = next(&mut harness, "change");
    let fps = meta["states"][0]["fps"].as_u64().unwrap();
    assert!(fps > 10, "{fps}");
    assert_eq!(meta["states"][1]["fps"], 10);
    // Focused to type, nothing is taken until it lets go.
    harness.get_by_label(SPEED).click();
    harness.run_ok();
    harness.get_by_label(SPEED).type_text("2");
    harness.run_ok();
    press(&mut harness, Modifiers::NONE, Key::Enter);
    harness.run_ok();
    assert!(raw(&mut harness).iter().all(|e| e.port != "save"));
}

#[test]
fn a_document_loads_cells_pictures_and_blanks() {
    let mut harness = harness(json!({"kind": "animation", "id": "a", "label": "Anim"}));
    let doc = json!({"frame_size": "2x2", "sheet": "art/sheet.png", "key": "art/key.png",
    "states": [
        {"name": "idle", "frames": [{"x": 0, "y": 0}, {"x": 2, "y": 0},
            {"file": "art/f.png"}, null, {"file": "art/gone.png"}, {"x": 9, "y": 9},
            {"file": "art/bad.png"}]},
        {"name": "walk", "frames": 2}
    ]});
    set(&mut harness, "a", "value", doc);
    harness.get_by_label(LOADING);
    let mut sheet = plain([4, 2], RED);
    for y in 0..2 {
        for x in 2..4 {
            sheet.pixels[y * 4 + x] = Color32::GREEN;
        }
    }
    decoded(&mut harness, "art/sheet.png", sheet);
    decoded(&mut harness, "art/f.png", plain([3, 3], BLUE));
    let images = &mut harness.state_mut().host.images;
    images.fail(ImageKey::Path("art/gone.png".into()), Picture::Missing);
    images.fail(
        ImageKey::Path("art/bad.png".into()),
        Picture::Failed("Broken".into()),
    );
    harness.run_ok();
    // The key pose shows once it is decoded.
    assert!(harness.query_by_label(KEY_POSE).is_none());
    decoded(&mut harness, "art/key.png", plain([2, 2], GREEN));
    harness.get_by_label(KEY_POSE);
    harness.get_by_label("Frame 7");
    send(&mut harness, "a", "save", json!(null));
    let (meta, sheet) = next(&mut harness, "save");
    assert_eq!(meta["fps"], 8);
    assert_eq!(meta["states"][0]["frames"], 7);
    assert_eq!(meta["states"][1]["frames"], 2);
    assert_eq!(sheet.dimensions(), (14, 4));
    let row = [0, 2, 4, 5, 6, 8, 10, 12].map(|x| sheet.get_pixel(x, 1).0);
    assert_eq!(row, [RED, GREEN, BLUE, BLUE, CLEAR, CLEAR, CLEAR, CLEAR]);
    assert_eq!(sheet.get_pixel(0, 2).0, CLEAR);
    // Another document's pictures loading: this one stays meanwhile.
    let doc = json!({"frame_size": "2x2", "states": [{"name": "run", "frames": [
        {"file": "art/run.png"}]}]});
    set(&mut harness, "a", "value", doc);
    harness.get_by_label("Frame 7");
    decoded(&mut harness, "art/run.png", plain([2, 2], RED));
    harness.get_by_label("run");
}

#[test]
fn a_landed_sprite_sheet_loads_with_its_null_speeds_and_saves_whole() {
    // As PolyWright sent a part whose sheet and key landed beside its
    // index: project paths, and each state's own speed null (it has none).
    let mut harness = harness(json!({"kind": "animation", "id": "a", "label": "Anim",
        "frame_size": "2x2", "fps": 8, "states": ["idle", "walk", "cast", "hurt"]}));
    let cells = |y: usize, n: usize| -> Vec<Value> {
        (0..n).map(|x| json!({"x": x * 2, "y": y * 2})).collect()
    };
    let doc = json!({"frame_size": "2x2", "fps": 8, "sheet": "characters/hero-sprite.png",
        "key": "characters/hero-sprite-key.png", "states": [
        {"name": "idle", "fps": null, "loop": true, "frames": cells(0, 4)},
        {"name": "walk", "fps": null, "loop": true, "frames": cells(1, 6)},
        {"name": "cast", "fps": null, "loop": false, "frames": cells(2, 4)},
        {"name": "hurt", "fps": null, "loop": false, "frames": cells(3, 2)}]});
    set(&mut harness, "a", "value", doc);
    harness.get_by_label(LOADING);
    // A sheet of 6 columns and 4 rows, each cell its own color.
    let mut sheet = plain([12, 8], CLEAR);
    for (at, pixel) in sheet.pixels.iter_mut().enumerate() {
        let (column, row) = (at % 12 / 2, at / 12 / 2);
        *pixel = Color32::from_rgb(column as u8 * 40, row as u8 * 60, 255);
    }
    decoded(&mut harness, "characters/hero-sprite.png", sheet);
    let key = plain([2, 2], GREEN);
    decoded(&mut harness, "characters/hero-sprite-key.png", key);
    harness.get_by_label(KEY_POSE);
    harness.get_by_label("Frame 4");
    send(&mut harness, "a", "save", json!(null));
    let (meta, saved) = next(&mut harness, "save");
    let counts: Vec<u64> = meta["states"]
        .as_array()
        .unwrap()
        .iter()
        .map(|state| state["frames"].as_u64().unwrap())
        .collect();
    assert_eq!(counts, [4, 6, 4, 2]);
    assert_eq!(meta["states"][0]["fps"], 8);
    assert_eq!(meta["states"][2]["loop"], false);
    // The frames saved are the sheet's cells, where they were.
    assert_eq!(saved.dimensions(), (12, 8));
    assert_eq!(saved.get_pixel(11, 3).0, [200, 60, 255, 255]);
    assert_eq!(saved.get_pixel(3, 7).0, [40, 180, 255, 255]);
    assert_eq!(saved.get_pixel(5, 7).0, CLEAR);
}

#[test]
fn a_document_that_does_not_read_says_why() {
    let mut harness = harness(json!({"kind": "animation", "id": "a", "label": "Anim"}));
    set(&mut harness, "a", "value", json!([1]));
    harness.get_by_label("An animation is a JSON object.");
    let broken = typed("application/json", "{oops");
    apply(&mut harness, vec![value("a", "value", broken)]);
    harness.get_by_label_contains("line 1");
    // With unsaved edits, the edits stay.
    set(&mut harness, "a", "value", json!({"frame_size": "4x3"}));
    let pos = at(&harness, [0, 0]);
    click_at(&mut harness, pos);
    until(&mut harness, "change");
    set(&mut harness, "a", "value", json!([2]));
    harness.get_by_label("Anim");
    // Each way a document can be wrong.
    let blank = Blank {
        size: [2, 2],
        fps: 8,
        names: vec!["idle".to_owned()],
    };
    let state = |frames: Value| json!({"states": [{"name": "a", "frames": frames}]});
    let many: Vec<Value> = (0..=MAX_STATES).map(|_| json!({"name": "a"})).collect();
    for (doc, why) in [
        (json!({"frame_size": "0x3"}), "frame_size is"),
        (json!({"frame_size": 3}), "frame_size is"),
        (json!({"fps": "fast"}), "fps is a number."),
        (json!({"states": 3}), "states is a list."),
        (json!({"states": many}), "More than"),
        (json!({"states": [{"frames": 1}]}), "State 1 has no name."),
        (
            json!({"states": [{"name": "a", "fps": "x"}]}),
            "a: fps is a number.",
        ),
        (state(json!([1])), "a: frames is"),
        (state(json!([{"x": 1}])), "a: frames is"),
        (state(json!("two")), "a: frames is"),
        (state(json!(MAX_FRAMES + 1)), "a: more than"),
        (state(json!([{"x": 0, "y": 0}])), "no sheet is named"),
    ] {
        let read = Plan::read(&doc, &blank).unwrap_err();
        assert!(read.starts_with(why) || read.contains(why), "{doc}: {read}");
    }
    // A state with no frames, or none listed, has one blank frame.
    let doc = json!({"states": [{"name": "a", "frames": 0}, {"name": "b", "frames": []},
        {"name": "c"}]});
    let built = Plan::read(&doc, &blank).unwrap().build(&Pictures::new());
    let counts: Vec<usize> = built
        .clips
        .iter()
        .map(|clip| clip.sheet.frames.len())
        .collect();
    assert_eq!(counts, [1, 1, 1]);
}

/// A 2x2 document of one state of `frames` blank frames, plus `extra`.
fn small(frames: usize, extra: Value) -> Value {
    let mut doc = json!({"frame_size": "2x2", "states": [{"name": "idle", "frames": frames}]});
    doc.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    doc
}

#[test]
fn a_new_document_while_edited_is_offered_and_its_own_save_is_known() {
    let mut harness = harness(json!({"kind": "animation", "id": "a", "label": "Anim",
        "color": "#ff0000"}));
    set(&mut harness, "a", "value", small(2, json!({})));
    let pixel = |harness: &Harness<'static, Bench>| cell(harness, "Anim", [2, 2], [0, 0]);
    // The same document written another way changes nothing.
    set(
        &mut harness,
        "a",
        "value",
        small(2, json!({"note": "same"})),
    );
    let pos = pixel(&harness);
    click_at(&mut harness, pos);
    until(&mut harness, "change");
    // Changed outside while edited: offered, not taken.
    set(&mut harness, "a", "value", small(3, json!({})));
    harness.get_by_label_contains("Changed outside this editor");
    press_button(&mut harness, "Reload");
    assert!(harness.query_by_label("Reload").is_none());
    assert_eq!(json_on(&raw(&mut harness), "dirty"), Some(json!(false)));
    harness.get_by_label("Frame 3");
    // Saved, and read back from its sheet: its own, nothing to reload.
    let pos = pixel(&harness);
    click_at(&mut harness, pos);
    until(&mut harness, "change");
    send(&mut harness, "a", "save", json!(null));
    let (_, saved) = next(&mut harness, "save");
    let back = ColorImage::from_rgba_unmultiplied([6, 2], saved.as_raw());
    let pos = cell(&harness, "Anim", [2, 2], [1, 1]);
    click_at(&mut harness, pos);
    until(&mut harness, "change");
    send(&mut harness, "a", "undo", json!(null));
    until(&mut harness, "change");
    let frames = json!([{"x": 0, "y": 0}, {"x": 2, "y": 0}, {"x": 4, "y": 0}]);
    let read_back = json!({"frame_size": "2x2", "sheet": "art/s.png",
        "states": [{"name": "idle", "frames": frames}]});
    set(&mut harness, "a", "value", read_back);
    decoded(&mut harness, "art/s.png", back);
    assert!(harness.query_by_label("Reload").is_none());
    // Not dirty: a changed document simply loads.
    send(&mut harness, "a", "save", json!(null));
    until(&mut harness, "save");
    set(&mut harness, "a", "value", small(1, json!({})));
    assert!(harness.query_by_label("Frame 2").is_none());
}

/// An animation whose subject comes from a selection.
fn bound() -> Harness<'static, Bench> {
    let mut compiled = compiled(json!({"kind": "animation", "id": "a", "label": "Anim",
        "frame_size": "4x3", "color": "#ff0000"}));
    compiled.edges.push(Edge {
        from: PortRef::new("sel", "subject"),
        to: PortRef::new("a", "subject"),
        collect: false,
        debounce_ms: None,
        min_interval_ms: None,
        pointer: "/pipes/0".to_owned(),
        fast: false,
    });
    bench(PanelView::new(&compiled), StandaloneHost::default())
}

/// Open the record `key`.
fn open(harness: &mut Harness<'static, Bench>, key: &str) {
    let subject = json!({"key": key, "item": {"key": key}}).to_string();
    apply(
        harness,
        vec![value("a", "subject", typed(SUBJECT, &subject))],
    );
}

#[test]
fn each_record_keeps_its_own_animation_and_saves_to_it() {
    let mut harness = bound();
    open(&mut harness, "sprite/a");
    raw(&mut harness);
    tap(&mut harness, [0, 0]);
    until(&mut harness, "change");
    // Another record: its own, untouched.
    open(&mut harness, "sprite/b");
    let events = raw(&mut harness);
    assert_eq!(json_on(&events, "dirty"), Some(json!(false)));
    assert_eq!(json_on(&events, "state").unwrap()["state"], "idle");
    // Back: its edits and history are as they were, said again.
    open(&mut harness, "sprite/a");
    let events = raw(&mut harness);
    assert_eq!(json_on(&events, "dirty"), Some(json!(true)));
    assert_eq!(json_on(&events, "can_undo"), Some(json!(true)));
    assert!(json_on(&events, "state").is_some());
    send(&mut harness, "a", "save", json!(null));
    let events = until(&mut harness, "save");
    let save = events.iter().find(|event| event.port == "save").unwrap();
    assert_eq!(save.signal.mime.param(SUBJECT_PARAM), Some("sprite/a"));
    // Parked, a record with unsaved edits says so.
    let mut state = ElemState::default();
    state.rebind(Some("sprite/a".to_owned()));
    state.animation = Some(Box::default());
    state.rebind(Some("sprite/b".to_owned()));
    assert!(!state.parked[0].1.dirty());
    state.rebind(Some("sprite/a".to_owned()));
    assert!(state.animation.is_some());
}

#[test]
fn in_a_narrow_pane_the_parts_stack() {
    let ui = json!({"kind": "animation", "id": "a", "label": "Anim", "frame_size": "8x8",
        "states": ["idle", "walk"], "height": 300});
    let mut harness = sized(
        PanelView::new(&compiled(ui)),
        StandaloneHost::default(),
        egui::vec2(480.0, 1100.0),
    );
    let canvas = rect_of(&harness, "Anim");
    let row = harness.get_by_label("walk").rect();
    let preview = harness.get_by_label("Preview: idle").rect();
    assert!(row.bottom() < preview.top() && preview.bottom() < canvas.top());
    assert!(canvas.width() > 400.0, "{canvas:?}");
    let strip = harness.get_by_label(ADD_FRAME).rect();
    assert!(strip.top() > canvas.bottom());
    harness.run_ok();
}

#[test]
fn the_document_model_keeps_its_limits() {
    assert_eq!(sanitize("  Walk Left! 2_x "), "walk-left-2_x");
    let blank = Blank {
        size: [1, 1],
        fps: 8,
        names: vec!["idle".to_owned()],
    };
    let full: Vec<Value> = (0..MAX_STATES)
        .map(|at| json!({"name": format!("s{at}"), "frames": MAX_FRAMES}))
        .collect();
    let plan = Plan::read(&json!({"states": full}), &blank).unwrap();
    let mut doc: Animation = plan.build(&Pictures::new());
    let before = doc.clone();
    let mut pick = Pick::default();
    for op in [
        json!({"op": "state_add"}),
        json!({"op": "frame_add"}),
        json!({"op": "frame_duplicate"}),
        json!({"op": "state_rename", "name": "s1"}),
        json!({"op": "fps", "fps": "fast"}),
    ] {
        assert!(doc.apply(&mut pick, &op), "{op}");
    }
    assert_eq!(doc, before);
    assert!(!doc.apply(&mut pick, &json!({"op": "set"})));
    assert_eq!(doc.usable("s1", 1), Some("s1".to_owned()));
    assert_eq!(doc.usable("s1", 0), None);
    assert_eq!(doc.clip_named(&json!(MAX_STATES)), None);
    let lone = Plan::blank(&blank).build(&Pictures::new());
    let mut one = lone.clone();
    assert!(one.apply(&mut pick, &json!({"op": "state_remove"})));
    assert_eq!(one, lone);
}
