//! Parts held to their contracts, as the host hands them to views: live
//! run 14's pond level and tile set converted to `tile_map@1` and
//! `tile_sheet@1`, and its hero sprite as `sprite_animation@1`, each with
//! its kind's [`SliceSpec`].

use panel_spec::contract::{Contract, ContractError, ContractRef};
use panel_spec::slice::{SliceItem, SlicePart, SliceSpec};
use serde_json::{Value, json};

use super::item;

/// Run 14's tile set's tiles, in its sheet's order.
pub(crate) const POND_TILES: [&str; 8] = [
    "grass-top",
    "dirt",
    "stone",
    "wood-platform",
    "water-top",
    "water",
    "leaf",
    "flower",
];

/// The set's key.
pub(crate) const SET: &str = "tile-set/pond";
/// The level's key.
pub(crate) const LEVEL: &str = "level/one";
/// The level's map part.
pub(crate) const LAYOUT: &str = "layout";
/// The set's sheet part.
pub(crate) const SHEET: &str = "sheet";

/// A complete spec of `contract`.
pub(crate) fn spec(contract: Contract, spec: Value) -> SliceSpec {
    SliceSpec {
        contract: ContractRef::current(contract),
        spec,
        problems: Vec::new(),
        unmet: Vec::new(),
    }
}

/// A spec of `contract` that isn't complete: no spec, and why.
pub(crate) fn incomplete(contract: Contract, missing: &str) -> SliceSpec {
    SliceSpec {
        contract: ContractRef::current(contract),
        spec: Value::Null,
        problems: vec![
            ContractError::new(&format!("/{missing}"), format!("its {missing}"), "nothing")
                .fix(format!("give the part's spec its {missing}")),
        ],
        unmet: Vec::new(),
    }
}

/// Run 14's sheet spec: eight 16 px tiles in one row, 128 x 16.
pub(crate) fn sheet_spec() -> Value {
    let tiles: Vec<Value> = POND_TILES
        .iter()
        .map(|name| {
            let shape = if *name == "leaf" { "subject" } else { "fill" };
            json!({"name": name, "shape": shape})
        })
        .collect();
    json!({"tile_size": 16, "columns": 8, "tiles": tiles, "alpha": true, "pixel_art": true})
}

/// Run 14's tile set: its sheet made (its picture `pond.png`).
pub(crate) fn tile_set() -> SliceItem {
    let mut set = item("tile-set", "pond", json!({"title": "Pond"}));
    set.parts
        .push(SlicePart::made(SHEET, "art/tiles/pond.png", "image/png"));
    set.specs
        .insert(SHEET.into(), spec(Contract::TileSheet, sheet_spec()));
    set
}

/// The level's map spec, `width` x `height` cells on the `tileset` ref.
pub(crate) fn map_spec(width: u32, height: u32) -> SliceSpec {
    spec(
        Contract::TileMap,
        json!({"width": width, "height": height, "tileset": "tileset",
               "entities": [{"name": "start"}, {"name": "fly"}, {"name": "goal"}]}),
    )
}

/// Run 14's level as `tile_map@1`: 4 x 3 cells of its tiles, its start,
/// a fly and its goal on them.
pub(crate) fn pond_map() -> Value {
    json!({
        "width": 4, "height": 3, "tileset": "pond",
        "grid": [
            [null, null, "flower", null],
            ["grass-top", "grass-top", "water-top", "grass-top"],
            ["dirt", "dirt", "water", "dirt"]
        ],
        "entities": [
            {"kind": "start", "x": 0, "y": 0},
            {"kind": "fly", "x": 2, "y": 0, "props": {"buzz": true}},
            {"kind": "goal", "x": 3, "y": 0}
        ]
    })
}

/// Run 14's map as it was written, before its contract: its own tile
/// size and things placed as members of their own.
pub(crate) fn old_pond_map() -> Value {
    json!({
        "width": 4, "height": 3, "tile_size": 16, "tileset": "pond",
        "grid": [[null, null, null, null], [1, 1, 1, 1], [2, 2, 2, 2]],
        "spawn": {"x": 0, "y": 0},
        "flies": [{"x": 2, "y": 0}]
    })
}

/// The level with `map` in its layout part (`None`: not made yet),
/// linked to the set by its `tileset` ref.
pub(crate) fn level(map: Option<Value>) -> SliceItem {
    let mut level = item("level", "one", json!({"title": "Level 1"}));
    if let Some(map) = map {
        let mut part = SlicePart::made(LAYOUT, "levels/one.json", "application/json");
        part.value = Some(map);
        level.parts.push(part);
    }
    level.specs.insert(LAYOUT.into(), map_spec(4, 3));
    level.refs.insert("tileset".into(), vec![SET.into()]);
    level
}

/// The hero's sprite spec: 32 px frames, idle (4) and hop (2).
pub(crate) fn sprite_spec() -> Value {
    json!({"frame_size": "32x32", "fps": 8, "facing": "right", "alpha": true,
           "pixel_art": true, "storage": "sheet",
           "states": [{"name": "idle", "frames": 4, "loop": true},
                      {"name": "hop", "frames": 2, "loop": false}]})
}

/// The hero's index as its contract has it: a row per state.
pub(crate) fn sprite_index() -> Value {
    let row = |y: u32, count: u32| -> Vec<Value> {
        (0..count).map(|n| json!({"x": n * 32, "y": y})).collect()
    };
    json!({"frame_size": "32x32", "fps": 8, "storage": "sheet", "sheet": "hero.png",
           "key": "hero-key.png",
           "states": [{"name": "idle", "loop": true, "frames": row(0, 4)},
                      {"name": "hop", "loop": false, "fps": 12, "frames": row(32, 2)}]})
}

/// The hero with `index` beside its key pose and its 128 x 64 sheet, in
/// its `sprite` slot held to `sprite_animation@1`.
pub(crate) fn hero(index: Value) -> SliceItem {
    let mut hero = item("character", "hero", json!({"title": "Hero"}));
    let mut json = SlicePart::made("sprite", "art/hero/hero.json", "application/json");
    json.value = Some(index);
    hero.parts.push(json);
    hero.parts.push(SlicePart::made(
        "sprite",
        "art/hero/hero-key.png",
        "image/png",
    ));
    hero.parts
        .push(SlicePart::made("sprite", "art/hero/hero.png", "image/png"));
    hero.specs.insert(
        "sprite".into(),
        spec(Contract::SpriteAnimation, sprite_spec()),
    );
    hero
}
