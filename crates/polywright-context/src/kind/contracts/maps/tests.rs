use panel_spec::contract::{Contract, ContractRef};
use serde_json::{Value, json};

use super::*;
use crate::kind::{ItemFilter, KindId, PartSlot, RefDef};

fn slot(name: &str, contract: Contract, spec: Value) -> PartSlot {
    PartSlot {
        name: name.to_owned(),
        accepts: contract.accepts().iter().map(|t| (*t).to_owned()).collect(),
        many: false,
        description: String::new(),
        purpose: None,
        contract: Some(ContractRef::current(contract)),
        spec: spec.as_object().cloned().unwrap_or_default(),
    }
}

fn link(name: &str, kind: Option<&str>, many: bool) -> RefDef {
    RefDef {
        name: name.to_owned(),
        kind: kind.map(|kind| KindId::new(kind).unwrap()),
        many,
        description: String::new(),
        filter: ItemFilter::default(),
    }
}

fn tileset() -> KindDef {
    KindDef {
        parts: vec![slot("sheet", Contract::TileSheet, json!({"tile_size": 16}))],
        ..KindDef::new(KindId::new("tileset").unwrap(), "Tile set")
    }
}

/// The schema live run 2026-11-24's level gave its map.
fn grid_schema() -> Value {
    json!({"schema": {
        "type": "object",
        "required": ["width", "height", "tile_size", "tiles", "entities"],
        "properties": {
            "width": {"type": "integer"},
            "height": {"type": "integer"},
            "tile_size": {"type": "integer"},
            "tiles": {"type": "array", "items": {"type": "object"}},
            "entities": {"type": "array", "items": {"type": "object"}},
        },
    }})
}

fn level(map: PartSlot, refs: Vec<RefDef>) -> KindDef {
    KindDef {
        parts: vec![map],
        refs,
        ..KindDef::new(KindId::new("level").unwrap(), "Level")
    }
}

#[test]
fn a_grid_kept_as_data_beside_a_tile_set_is_sent_back_as_a_tile_map() {
    let kept = level(
        slot("map", Contract::Data, grid_schema()),
        vec![
            link("characters", Some("tileset"), true),
            link("anything", None, false),
            link("ground", Some("tileset"), false),
        ],
    );
    let lines = kept_as_data(&[tileset(), kept]);
    assert_eq!(lines.len(), 1, "{lines:?}");
    let line = &lines[0];
    assert!(
        line.starts_with("The kind \"level\": its part \"map\" is a grid"),
        "{line}"
    );
    assert!(line.contains("\"contract\": \"tile_map@1\""), "{line}");
    assert!(line.contains("\"tileset\": \"ground\""), "{line}");
}

#[test]
fn data_that_is_no_grid_or_has_no_tile_set_is_left_alone() {
    let one = || vec![link("tileset", Some("tileset"), false)];
    // Already a map.
    let map = slot(
        "map",
        Contract::TileMap,
        json!({"width": 4, "height": 4, "tileset": "tileset"}),
    );
    assert_eq!(
        kept_as_data(&[tileset(), level(map, one())]),
        Vec::<String>::new()
    );
    // Data with no size of its own: a settings file, say.
    let settings = slot(
        "settings",
        Contract::Data,
        json!({"schema": {"type": "object", "properties": {"width": true, "gravity": {"type": "number"}}}}),
    );
    assert_eq!(
        kept_as_data(&[tileset(), level(settings, one())]),
        Vec::<String>::new()
    );
    // A grid with no tile set to draw it from: many, any kind, a kind with
    // no sheet, a kind the project lacks.
    for refs in [
        vec![link("tileset", Some("tileset"), true)],
        vec![link("tileset", None, false)],
        vec![link("tileset", Some("level"), false)],
        vec![link("tileset", Some("gone"), false)],
        Vec::new(),
    ] {
        let grid = slot("map", Contract::Data, grid_schema());
        assert_eq!(
            kept_as_data(&[tileset(), level(grid, refs)]),
            Vec::<String>::new()
        );
    }
}
