//! `tile_grid`: the tool it is given, layers locked and picked, objects,
//! ops, the tileset, history, view, loading and saving.

use egui::{Color32, ColorImage, Key, Modifiers, PointerButton, vec2};
use egui_kittest::kittest::Queryable;
use pipeui_core::payload::Payload;
use pipeui_core::wellknown::FILE_REF;
use serde_json::{Value, json};

use super::editing::{
    cell, drag, drag_with, json_on, piped, press, press_button, raw, rect_of, secondary_click,
    send, set,
};
use super::*;
use crate::editor::tile_grid::NAME;
use crate::editor::tilemap::{TileMap, snap};
use crate::host::ImageKey;

/// The grid's name for screen readers.
const LEVEL: &str = "Level";
/// Its size in cells.
const SIZE: [usize; 2] = [4, 3];

/// A blank 4x3 grid with two layers, its pointer piped.
fn blank() -> Harness<'static, Bench> {
    piped(
        json!({"kind": "tile_grid", "id": "map", "size": "4x3", "tile_size": "8x8",
            "layers": ["ground", "top"], "tool": "paint", "label": LEVEL}),
        &["map.pointer"],
    )
}

/// Click cell `at`.
fn tap(harness: &mut Harness<'static, Bench>, at: [usize; 2]) {
    let pos = cell(harness, LEVEL, SIZE, at);
    click_at(harness, pos);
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
fn the_tool_given_paints_erases_fills_and_picks() {
    let mut harness = blank();
    let first = raw(&mut harness);
    assert_eq!(json_on(&first, "dirty"), Some(json!(false)));
    assert_eq!(
        json_on(&first, "layers"),
        Some(json!([{"name": "ground", "visible": true, "locked": false},
            {"name": "top", "visible": true, "locked": false}]))
    );
    set(&mut harness, "map", "tile", json!(2));
    tap(&mut harness, [1, 1]);
    let events = raw(&mut harness);
    let down = json_on(&events, "pointer").unwrap();
    assert_eq!(
        (down["hit"]["x"].clone(), down["hit"]["layer"].clone()),
        (json!(1), json!(0))
    );
    assert_eq!(tiles(&json_on(&events, "change").unwrap(), 0)[5], 2);
    stroke(&mut harness, [0, 0], [3, 0]);
    assert_eq!(&tiles(&last(&mut harness, "change"), 0)[..4], [2, 2, 2, 2]);
    set(&mut harness, "map", "tool", json!("erase"));
    stroke(&mut harness, [0, 0], [1, 0]);
    assert_eq!(&tiles(&last(&mut harness, "change"), 0)[..2], [-1, -1]);
    set(
        &mut harness,
        "map",
        "tool",
        json!({"tool": "fill", "tile": 3}),
    );
    tap(&mut harness, [3, 2]);
    assert_eq!(tiles(&last(&mut harness, "change"), 0)[11], 3);
    tap(&mut harness, [3, 2]);
    assert!(
        json_on(&raw(&mut harness), "change").is_none(),
        "the same tile"
    );
    set(&mut harness, "map", "tool", json!("rect"));
    stroke(&mut harness, [0, 1], [1, 2]);
    assert_eq!(tiles(&last(&mut harness, "change"), 0)[9], 2);
    set(&mut harness, "map", "tool", json!("pick"));
    tap(&mut harness, [3, 2]);
    assert_eq!(json_on(&raw(&mut harness), "tile"), Some(json!(3)));
    harness.get_by_label_contains("tile 3");
    // An empty cell picks nothing.
    set(&mut harness, "map", "layer", json!(1));
    tap(&mut harness, [0, 0]);
    assert!(json_on(&raw(&mut harness), "tile").is_none());
    set(&mut harness, "map", "tool", json!("lasso"));
    stroke(&mut harness, [0, 0], [3, 2]);
    assert!(json_on(&raw(&mut harness), "change").is_none());
    let pos = cell(&harness, LEVEL, SIZE, [2, 2]);
    secondary_click(&mut harness, pos);
    assert_eq!(last(&mut harness, "pointer")["type"], "click");
}

#[test]
fn layers_are_picked_locked_and_edited_by_ops() {
    let mut harness = blank();
    set(&mut harness, "map", "layer", json!("top"));
    harness.get_by_label_contains("layer top");
    tap(&mut harness, [0, 0]);
    assert_eq!(tiles(&last(&mut harness, "change"), 1)[0], 0);
    set(&mut harness, "map", "layer", json!({"index": 0}));
    send(
        &mut harness,
        "map",
        "ops",
        json!({"op": "layer_set", "index": 0, "locked": true}),
    );
    let events = raw(&mut harness);
    assert_eq!(json_on(&events, "layers").unwrap()[0]["locked"], true);
    // A locked layer keeps its tiles from gestures and ops.
    tap(&mut harness, [2, 2]);
    set(&mut harness, "map", "tool", json!("fill"));
    tap(&mut harness, [2, 2]);
    set(&mut harness, "map", "tool", json!("rect"));
    stroke(&mut harness, [0, 0], [1, 1]);
    send(
        &mut harness,
        "map",
        "ops",
        json!([{"op": "set", "cells": [[1, 1]]}, {"op": "fill", "x": 0, "y": 0},
        {"op": "rect", "x": 0, "y": 0, "width": 2, "height": 2}, {"op": "erase", "cells": [[0, 0]]}]),
    );
    assert!(json_on(&raw(&mut harness), "change").is_none());
    send(
        &mut harness,
        "map",
        "ops",
        json!([{"op": "layer_set", "locked": false, "name": "floor"},
        {"op": "set", "cells": [[1, 1], [9, 9]], "tile": 4, "layer": "top"},
        {"op": "fill", "x": 3, "y": 0, "tile": 5}, {"op": "fill", "x": 9, "y": 9},
        {"op": "rect", "x": 2, "y": 2, "width": 9, "height": 9, "tile": 6},
        {"op": "rect", "x": 9, "y": 9, "width": 1, "height": 1},
        {"op": "erase", "cells": [[3, 2]]}]),
    );
    let map = last(&mut harness, "change");
    assert_eq!(tiles(&map, 1)[5], 4);
    assert_eq!(tiles(&map, 0)[0], 5);
    assert_eq!(tiles(&map, 0)[11], -1);
    assert_eq!(map["layers"][0]["name"], "floor");
    send(
        &mut harness,
        "map",
        "ops",
        json!([{"op": "layer_add", "name": "sky"},
        {"op": "layer_move", "from": 2, "to": 0}, {"op": "layer_move", "from": 1, "to": 2},
        {"op": "layer_move", "from": 0},
        {"op": "layer_remove", "index": 1}, {"op": "layer_remove"}]),
    );
    let layers = last(&mut harness, "layers");
    assert_eq!(layers.as_array().unwrap().len(), 1);
    harness.get_by_label_contains("layer ");
}

#[test]
fn objects_are_placed_picked_moved_updated_and_deleted() {
    let mut harness = blank();
    set(
        &mut harness,
        "map",
        "tool",
        json!({"tool": "object", "type": "spawn"}),
    );
    tap(&mut harness, [1, 1]);
    let events = raw(&mut harness);
    let picked = json_on(&events, "select").unwrap();
    assert_eq!(
        (picked["id"].clone(), picked["type"].clone()),
        (json!("o1"), json!("spawn"))
    );
    assert_eq!(json_on(&events, "change").unwrap()["objects"][0]["x"], 1.5);
    // Dragging it moves it; a typeless object tool places a plain object.
    stroke(&mut harness, [1, 1], [3, 2]);
    assert_eq!(last(&mut harness, "change")["objects"][0]["x"], 3.5);
    set(&mut harness, "map", "tool", json!("object"));
    tap(&mut harness, [0, 0]);
    assert_eq!(last(&mut harness, "select")["type"], "object");
    send(
        &mut harness,
        "map",
        "object",
        json!({"id": "o1", "type": "exit", "properties": {"to": "2"}}),
    );
    let map = last(&mut harness, "change");
    assert_eq!(map["objects"][0]["properties"]["to"], "2");
    send(
        &mut harness,
        "map",
        "object",
        json!({"id": "nope", "type": "exit"}),
    );
    assert!(json_on(&raw(&mut harness), "change").is_none());
    send(
        &mut harness,
        "map",
        "ops",
        json!([
            {"op": "object_add", "type": "chest", "x": 2, "y": 1, "properties": {"gold": 5}},
            {"op": "object_add"},
            {"op": "object_move", "id": "o1", "x": 0.5},
            {"op": "object_move", "id": "nope"},
            {"op": "select", "id": "o2"}
        ]),
    );
    let events = raw(&mut harness);
    assert_eq!(json_on(&events, "select").unwrap()["id"], "o2");
    let map = json_on(&events, "change").unwrap();
    assert_eq!(map["objects"][2]["properties"]["gold"], 5);
    assert_eq!(map["objects"][0]["x"], 0.5);
    send(
        &mut harness,
        "map",
        "ops",
        json!([{"op": "object_delete", "id": "o2"}, {"op": "object_delete", "id": "nope"}]),
    );
    assert_eq!(last(&mut harness, "select"), Value::Null);
    // Delete removes the picked one; Escape lets it go.
    set(&mut harness, "map", "tool", json!("object"));
    tap(&mut harness, [0, 0]);
    press(&mut harness, Modifiers::NONE, Key::Delete);
    tap(&mut harness, [3, 2]);
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert_eq!(json_on(&raw(&mut harness), "select"), Some(Value::Null));
    press(&mut harness, Modifiers::NONE, Key::Backspace);
    tap(&mut harness, [2, 0]);
    let before = last(&mut harness, "change")["objects"]
        .as_array()
        .unwrap()
        .len();
    press(&mut harness, Modifiers::NONE, Key::Backspace);
    let after = last(&mut harness, "change")["objects"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(after + 1, before);
}

#[test]
fn history_view_and_keys() {
    let mut harness = blank();
    tap(&mut harness, [0, 0]);
    raw(&mut harness);
    send(&mut harness, "map", "undo", json!(null));
    assert_eq!(tiles(&last(&mut harness, "change"), 0)[0], -1);
    send(&mut harness, "map", "redo", json!(null));
    assert_eq!(tiles(&last(&mut harness, "change"), 0)[0], 0);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    press(&mut harness, Modifiers::COMMAND, Key::S);
    let events = raw(&mut harness);
    assert_eq!(tiles(&json_on(&events, "save").unwrap(), 0)[0], 0);
    assert_eq!(json_on(&events, "dirty"), Some(json!(false)));
    send(&mut harness, "map", "save", json!(null));
    assert!(json_on(&raw(&mut harness), "save").is_some());
    for key in [Key::Plus, Key::Minus, Key::Num0] {
        press(&mut harness, Modifiers::NONE, key);
    }
    for name in ["Zoom in", "Zoom out", "Fit"] {
        press_button(&mut harness, name);
        harness.run_ok();
    }
    let rect = rect_of(&harness, LEVEL);
    drag_with(
        &mut harness,
        PointerButton::Secondary,
        rect.center(),
        rect.center() + vec2(20.0, 10.0),
    );
    harness.hover_at(rect.center());
    harness.event(egui::Event::Zoom(3.0));
    harness.run_ok();
    harness.get_by_label_contains("4 x 3 cells");
}

#[test]
fn a_map_loads_offers_reloads_and_knows_its_own_saves() {
    let mut harness = blank();
    let map = json!({"width": 2, "height": 1, "tile_width": 8, "tile_height": 8,
        "layers": [{"name": "floor", "tiles": [1, 2], "z": 3}], "objects": [], "author": "kept"});
    set(&mut harness, "map", "value", map.clone());
    let pos = cell(&harness, LEVEL, [2, 1], [0, 0]);
    click_at(&mut harness, pos);
    let changed = last(&mut harness, "change");
    assert_eq!(
        (changed["author"].clone(), changed["layers"][0]["z"].clone()),
        (json!("kept"), json!(3))
    );
    set(&mut harness, "map", "value", changed);
    assert!(harness.query_by_label("Reload").is_none());
    let other = json!({"width": 3, "height": 1, "layers": [{"tiles": [4, 4, 4]}]});
    set(&mut harness, "map", "value", other);
    press_button(&mut harness, "Reload");
    harness.get_by_label_contains("3 x 1 cells");
    assert_eq!(json_on(&raw(&mut harness), "dirty"), Some(json!(false)));
    set(&mut harness, "map", "value", map);
    harness.get_by_label_contains("2 x 1 cells");
    set(&mut harness, "map", "value", json!({"width": "x"}));
    harness.get_by_label_contains("2 x 1 cells");
    let mut view = PanelView::new(&compiled(json!({"kind": "tile_grid", "id": "m"})));
    view.apply(vec![value("m", "value", typed("application/json", "{"))]);
    let broken = bench(view, StandaloneHost::default());
    broken.get_by_label_contains("not the JSON expected");
}

#[test]
fn a_tileset_picture_draws_the_cells() {
    let mut harness = harness(
        json!({"kind": "tile_grid", "id": "map", "tileset": "art/tiles.png", "tile_size": "8x8"}),
    );
    let ctx = harness.ctx.clone();
    let sheet = ColorImage::new([32, 16], vec![Color32::BLUE; 32 * 16]);
    let key = ImageKey::Path("art/tiles.png".into());
    harness.state_mut().host.images.insert(&ctx, key, sheet);
    harness.run_ok();
    set(&mut harness, "map", "tile", json!(6));
    let pos = cell(&harness, NAME, [16, 12], [3, 3]);
    click_at(&mut harness, pos);
    assert_eq!(tiles(&last(&mut harness, "change"), 0)[3 * 16 + 3], 6);
    let file = Payload::json_as(decode::mime(FILE_REF), &json!({"path": "art/other.png"}));
    apply(&mut harness, vec![value("map", "tileset", file)]);
    harness.get_by_label(NAME);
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
    let ids: Vec<&str> = map.objects.iter().map(|o| o.id.as_str()).collect();
    assert_eq!(ids, ["o2", "o1", "o3"]);
    assert_eq!(map.object_at([0.09, 0.09]), Some(2));
    assert_eq!(map.object_at([0.5, 900.0]), None);
    assert!(
        TileMap::read(&json!([]))
            .unwrap_err()
            .starts_with("Not a tile map")
    );
    assert_eq!(
        TileMap::read(&json!({"width": 2, "height": 2}))
            .unwrap()
            .layers[0]
            .name,
        "ground"
    );
    assert_eq!(snap([1.2, 1.3]), [1.0, 1.5]);
}

#[test]
fn a_press_off_the_grid_does_nothing() {
    let mut harness = blank();
    let rect = rect_of(&harness, LEVEL);
    let off = rect.left_center() + vec2(2.0, 0.0);
    click_at(&mut harness, off);
    drag(&mut harness, off, rect.center());
    assert!(json_on(&raw(&mut harness), "change").is_none());
}

#[test]
fn a_huge_map_draws_zoomed_out_and_a_new_one_has_one_layer() {
    let mut harness =
        harness(json!({"kind": "tile_grid", "id": "map", "size": "1024x1024", "label": "Huge"}));
    let pos = cell(&harness, "Huge", [1024, 1024], [512, 512]);
    click_at(&mut harness, pos);
    assert!(json_on(&raw(&mut harness), "change").is_some());
    harness.get_by_label_contains("layer ground");
}
