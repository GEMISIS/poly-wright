//! The tile map: painting, layers, objects, the tileset, history, view,
//! loading and saving; and the map model.

use egui::{Color32, ColorImage, Key, Modifiers, PointerButton, vec2};
use egui_kittest::kittest::Queryable;
use pipeui_core::engine::Update;
use pipeui_core::payload::{Payload, Signal};
use pipeui_core::wellknown::FILE_REF;
use serde_json::{Value, json};

use super::pixel_tests::{
    canvas, cell, drag, drag_with, json_on, press, press_button, raw, tap_in,
};
use super::*;
use crate::editor::tilemap::{TileMap, snap};
use crate::host::ImageKey;

/// The map's name for screen readers.
const LEVEL: &str = "Level";
/// Its size in tiles.
const SIZE: [usize; 2] = [4, 3];

/// A blank 4x3 map with two layers and two object types.
fn blank() -> Harness<'static, Bench> {
    harness(json!({
        "kind": "tile_map", "id": "map", "size": "4x3", "tile_size": "8x8",
        "layers": ["ground", "top"], "object_types": ["spawn", "exit"], "label": LEVEL
    }))
}

/// Click cell `at`.
fn tap(harness: &mut Harness<'static, Bench>, at: [usize; 2]) {
    tap_in(harness, LEVEL, SIZE, at);
}

/// Drag from cell `from` to `to`.
fn stroke(harness: &mut Harness<'static, Bench>, from: [usize; 2], to: [usize; 2]) {
    let (from, to) = (
        cell(harness, LEVEL, SIZE, from),
        cell(harness, LEVEL, SIZE, to),
    );
    drag(harness, from, to);
}

/// The map last emitted on `port`.
fn last(harness: &mut Harness<'static, Bench>, port: &str) -> Value {
    json_on(&raw(harness), port).unwrap_or_else(|| unreachable!("nothing on {port}"))
}

/// Layer `layer`'s tiles in `map`.
fn tiles(map: &Value, layer: usize) -> Vec<i64> {
    serde_json::from_value(map["layers"][layer]["tiles"].clone()).unwrap()
}

#[test]
fn painting_erasing_filling_and_rectangles_change_the_layer() {
    let mut harness = blank();
    assert_eq!(json_on(&raw(&mut harness), "dirty"), Some(json!(false)));
    press_button(&mut harness, "Tile 2");
    tap(&mut harness, [1, 1]);
    let events = raw(&mut harness);
    assert_eq!(json_on(&events, "dirty"), Some(json!(true)));
    let map = json_on(&events, "change").unwrap();
    assert_eq!(tiles(&map, 0)[5], 2);
    assert_eq!(map["width"], 4);
    stroke(&mut harness, [0, 0], [3, 0]);
    assert_eq!(&tiles(&last(&mut harness, "change"), 0)[..4], [2, 2, 2, 2]);
    press_button(&mut harness, "Erase");
    stroke(&mut harness, [0, 0], [1, 0]);
    assert_eq!(&tiles(&last(&mut harness, "change"), 0)[..2], [-1, -1]);
    // A tile picked while erasing paints again.
    press_button(&mut harness, "Tile 3");
    harness.get_by_label_contains("tile 3");
    press_button(&mut harness, "Fill");
    tap(&mut harness, [3, 2]);
    assert_eq!(tiles(&last(&mut harness, "change"), 0)[11], 3);
    tap(&mut harness, [3, 2]);
    assert!(raw(&mut harness).is_empty(), "filling with the same tile");
    press_button(&mut harness, "Rectangle");
    press_button(&mut harness, "Tile 5");
    stroke(&mut harness, [2, 1], [3, 2]);
    let rect = tiles(&last(&mut harness, "change"), 0);
    assert_eq!([rect[6], rect[7], rect[10], rect[11]], [5, 5, 5, 5]);
    press_button(&mut harness, "Pick tile");
    tap(&mut harness, [1, 1]);
    harness.get_by_label_contains("tile 2");
    press_button(&mut harness, "Pick tile");
    tap(&mut harness, [0, 0]);
    harness.get_by_label_contains("tile 3");
    // A drag that leaves the map paints up to its edge.
    let outside = canvas(&harness, LEVEL).right_bottom() + vec2(50.0, 50.0);
    let from = cell(&harness, LEVEL, SIZE, [0, 2]);
    drag(&mut harness, from, outside);
    assert_eq!(tiles(&last(&mut harness, "change"), 0)[11], 3);
}

#[test]
fn layers_are_picked_hidden_shown_and_added() {
    let mut harness = blank();
    harness.get_by_label(crate::editor::tiles::LAYER).click();
    harness.run_ok();
    harness.get_by_label("top").click();
    harness.run_ok();
    tap(&mut harness, [0, 0]);
    let map = last(&mut harness, "change");
    assert_eq!(tiles(&map, 1)[0], 0);
    assert_eq!(tiles(&map, 0)[0], -1);
    // Picking empty ground keeps the tile in hand.
    press_button(&mut harness, "Tile 4");
    press_button(&mut harness, "Pick tile");
    tap(&mut harness, [3, 2]);
    harness.get_by_label_contains("tile 4");
    press_button(&mut harness, "Hide layer");
    assert_eq!(last(&mut harness, "change")["layers"][1]["visible"], false);
    press_button(&mut harness, "Show layer");
    assert_eq!(last(&mut harness, "change")["layers"][1]["visible"], true);
    press_button(&mut harness, "Add layer");
    let map = last(&mut harness, "change");
    assert_eq!(map["layers"][2]["name"], "layer 3");
    assert_eq!(tiles(&map, 2).len(), 12);
    harness.get_by_label_contains("layer layer 3");
}

#[test]
fn objects_are_placed_picked_moved_updated_and_deleted() {
    let mut harness = blank();
    press_button(&mut harness, "Objects");
    harness
        .get_by_label(crate::editor::tiles::OBJECT_TYPE)
        .click();
    harness.run_ok();
    harness.get_by_label("exit").click();
    harness.run_ok();
    tap(&mut harness, [2, 1]);
    let events = raw(&mut harness);
    let placed = json!({"id": "o1", "type": "exit", "x": 2.5, "y": 1.5, "properties": {}});
    assert_eq!(json_on(&events, "select"), Some(placed.clone()));
    assert_eq!(
        json_on(&events, "change").unwrap()["objects"],
        json!([placed])
    );
    // Clicking it again picks it without placing another.
    tap(&mut harness, [2, 1]);
    let events = raw(&mut harness);
    assert!(json_on(&events, "change").is_none());
    stroke(&mut harness, [2, 1], [0, 0]);
    let map = last(&mut harness, "change");
    assert_eq!(
        (
            map["objects"][0]["x"].clone(),
            map["objects"][0]["y"].clone()
        ),
        (json!(0.5), json!(0.5))
    );
    // A form edits it through the object port.
    let patch = json!({"id": "o1", "type": "spawn", "x": 1, "y": 2, "properties": {"hp": 3}, "note": "kept"});
    for signal in [
        json!({"id": "nobody"}),
        json!([1]),
        json!({"id": "o1", "x": "far"}),
        patch,
    ] {
        harness.state_mut().view.apply(vec![Update::Port {
            node: "map".into(),
            port: "object".into(),
            signal: Signal::Event(Payload::json(&signal)),
        }]);
    }
    harness.run_ok();
    let map = last(&mut harness, "change");
    assert_eq!(map["objects"][0]["properties"]["hp"], 3);
    assert_eq!(map["objects"][0]["note"], "kept");
    assert_eq!(map["objects"][0]["type"], "spawn");
    press_button(&mut harness, crate::editor::tiles::DELETE_OBJECT);
    let events = raw(&mut harness);
    assert_eq!(json_on(&events, "select"), Some(Value::Null));
    assert_eq!(json_on(&events, "change").unwrap()["objects"], json!([]));
    // Keys: place two, delete one with Delete and the other with Backspace;
    // Escape lets go.
    tap(&mut harness, [1, 1]);
    press(&mut harness, Modifiers::NONE, Key::Delete);
    tap(&mut harness, [3, 2]);
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert_eq!(json_on(&raw(&mut harness), "select"), Some(Value::Null));
    tap(&mut harness, [3, 2]);
    press(&mut harness, Modifiers::NONE, Key::Backspace);
    assert_eq!(last(&mut harness, "change")["objects"], json!([]));
}

#[test]
fn history_view_and_keys() {
    let mut harness = blank();
    tap(&mut harness, [0, 0]);
    raw(&mut harness);
    press_button(&mut harness, "Undo");
    assert_eq!(tiles(&last(&mut harness, "change"), 0)[0], -1);
    press_button(&mut harness, "Redo");
    assert_eq!(tiles(&last(&mut harness, "change"), 0)[0], 0);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    press(&mut harness, Modifiers::COMMAND, Key::S);
    let events = raw(&mut harness);
    assert_eq!(tiles(&json_on(&events, "save").unwrap(), 0)[0], 0);
    assert_eq!(json_on(&events, "dirty"), Some(json!(false)));
    press_button(&mut harness, "Save");
    assert!(json_on(&raw(&mut harness), "save").is_some());
    for key in [
        Key::E,
        Key::G,
        Key::R,
        Key::I,
        Key::O,
        Key::B,
        Key::Plus,
        Key::Minus,
        Key::Num0,
    ] {
        press(&mut harness, Modifiers::NONE, key);
    }
    for name in ["Zoom in", "Zoom out", "Fit"] {
        press_button(&mut harness, name);
    }
    let rect = canvas(&harness, LEVEL);
    drag_with(
        &mut harness,
        PointerButton::Secondary,
        rect.center(),
        rect.center() + vec2(20.0, 10.0),
    );
    harness.hover_at(rect.center());
    harness.event(egui::Event::Zoom(3.0));
    harness.run_ok();
    harness.get_by_label_contains("4 x 3 tiles");
}

#[test]
fn a_map_loads_offers_reloads_and_knows_its_own_saves() {
    let mut harness = blank();
    let map = json!({"width": 2, "height": 1, "tile_width": 8, "tile_height": 8,
        "layers": [{"name": "floor", "tiles": [1, 2], "z": 3}], "objects": [], "author": "kept"});
    apply(
        &mut harness,
        vec![value("map", "value", Payload::json(&map))],
    );
    let size = [2, 1];
    tap_in(&mut harness, LEVEL, size, [0, 0]);
    let changed = last(&mut harness, "change");
    assert_eq!(changed["author"], "kept");
    assert_eq!(changed["layers"][0]["z"], 3);
    // The edit itself coming back changes nothing.
    apply(
        &mut harness,
        vec![value("map", "value", Payload::json(&changed))],
    );
    assert!(harness.query_by_label("Reload").is_none());
    // Something else, while edited: offered.
    let other = json!({"width": 3, "height": 1, "layers": [{"tiles": [4, 4, 4]}]});
    apply(
        &mut harness,
        vec![value("map", "value", Payload::json(&other))],
    );
    press_button(&mut harness, "Reload");
    harness.get_by_label_contains("3 x 1 tiles");
    assert_eq!(json_on(&raw(&mut harness), "dirty"), Some(json!(false)));
    // Not edited: a new map simply loads; one that isn't a map is ignored.
    apply(
        &mut harness,
        vec![value("map", "value", Payload::json(&map))],
    );
    harness.get_by_label_contains("2 x 1 tiles");
    apply(
        &mut harness,
        vec![value("map", "value", Payload::json(&json!({"width": "x"})))],
    );
    harness.get_by_label_contains("2 x 1 tiles");
    // A value that isn't JSON, before anything was drawn, says so.
    let mut view = PanelView::new(&compiled(json!({"kind": "tile_map", "id": "m"})));
    view.apply(vec![value("m", "value", typed("application/json", "{"))]);
    let broken = bench(view, StandaloneHost::default());
    broken.get_by_label_contains("not the JSON expected");
}

#[test]
fn a_tileset_picture_gives_the_tiles() {
    let mut harness = harness(
        json!({"kind": "tile_map", "id": "map", "tileset": "art/tiles.png", "tile_size": "8x8"}),
    );
    harness.get_by_label("Tile 15");
    let ctx = harness.ctx.clone();
    let sheet = ColorImage::new([32, 16], vec![Color32::BLUE; 32 * 16]);
    let key = ImageKey::Path("art/tiles.png".into());
    harness.state_mut().host.images.insert(&ctx, key, sheet);
    harness.run_ok();
    harness.get_by_label("Tile 7");
    assert!(harness.query_by_label("Tile 8").is_none());
    press_button(&mut harness, "Tile 6");
    tap_in(&mut harness, crate::editor::tiles::NAME, [16, 12], [3, 3]);
    let map = last(&mut harness, "change");
    assert_eq!(tiles(&map, 0)[3 * 16 + 3], 6);
    // A tileset on the port wins over the prop.
    let file = Payload::json_as(decode::mime(FILE_REF), &json!({"path": "art/other.png"}));
    apply(&mut harness, vec![value("map", "tileset", file)]);
    harness.get_by_label("Tile 15");
}

#[test]
fn the_map_model_reads_whole_maps() {
    let map = TileMap::read(&json!({"width": 0, "height": 2000, "tile_width": 0,
        "layers": [{"name": "a", "tiles": [1, 2, 3, 4, 5]}],
        "objects": [{"type": "x"}, {"id": "o1", "type": "y"}, {"type": "z", "x": 0.1, "y": 0.1}]}))
    .unwrap();
    assert_eq!(
        [map.width, map.height, map.tile_width, map.tile_height],
        [1, 1024, 1, 16]
    );
    assert_eq!(map.layers[0].tiles.len(), 1024);
    assert!(map.layers[0].visible);
    let ids: Vec<&str> = map.objects.iter().map(|o| o.id.as_str()).collect();
    assert_eq!(ids, ["o2", "o1", "o3"]);
    // The nearest of two close objects is picked.
    assert_eq!(map.object_at([0.09, 0.09]), Some(2));
    assert_eq!(map.object_at([0.5, 900.0]), None);
    assert!(
        TileMap::read(&json!([]))
            .unwrap_err()
            .starts_with("Not a tile map")
    );
    let empty = TileMap::read(&json!({"width": 2, "height": 2})).unwrap();
    assert_eq!(empty.layers[0].name, "ground");
    assert_eq!(snap([1.2, 1.3]), [1.0, 1.5]);
    let mut blank = TileMap::blank([2, 2], [8, 8], &["a".to_owned()]);
    blank.fill(0, [0, 0], 1);
    assert_eq!(blank.layers[0].tiles, [1, 1, 1, 1]);
    assert_eq!(blank.update_object(&json!({"id": "o9"})), None);
}
