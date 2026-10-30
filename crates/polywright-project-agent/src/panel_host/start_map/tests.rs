//! Live run 10's New level: no map to paint, a palette of ids 0 to 7. A
//! new item now starts from its spec.

use std::sync::Arc;

use panel_spec::slice::{Actor, Origin};
use polywright_context::Envelope;
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::KindId;
use serde_json::{Map, Value, json};

use super::*;
use crate::panel_host::fresh::CREATE;
use crate::tests::support::{Rig, Unit};

/// Pond's Edge's map, small, as `tile_map@1` holds it.
fn layout() -> Value {
    json!({
        "width": 3, "height": 2, "tileset": "pondside",
        "grid": [[null, null, null], ["grass-top", "grass-top", "grass-top"]],
        "entities": [{"kind": "fly", "x": 1, "y": 0}]
    })
}

/// A project with a tile set kind and a level kind whose `layout` is a 3x2
/// `tile_map@1` drawn from its tile set, and Pond's Edge.
pub(super) fn ponds_edge() -> Unit {
    ponds_edge_in(Rig::new(Vec::new()).unit())
}

/// [`ponds_edge`] in `unit`.
pub(super) fn ponds_edge_in(unit: Unit) -> Unit {
    let model = unit.service.model();
    let apply = |mutation| {
        let envelope = Envelope::new(mutation, Actor::User, Origin::System);
        model.apply(envelope).unwrap();
    };
    apply(Mutation::RegisterType {
        kind: "tileset".to_owned(),
        definition: json!({"name": "Tile set", "fields": {"type": "object", "properties": {
            "title": {"type": "string"}}},
            "parts": [{"name": "tiles", "accepts": ["image/*"], "contract": "tile_sheet@1",
                       "spec": {"tile_size": 16}}]}),
    });
    apply(Mutation::RegisterType {
        kind: "level".to_owned(),
        definition: json!({
            "name": "Level",
            "fields": {"type": "object", "properties": {"title": {"type": "string"}}},
            "parts": [
                {"name": "layout", "accepts": ["application/json"], "contract": "tile_map@1",
                 "spec": {"width": 3, "height": 2, "tileset": "tileset",
                          "entities": [{"name": "fly"}]}},
                {"name": "music", "accepts": ["audio/*"], "contract": "audio@1"},
            ],
            "refs": [
                {"name": "tileset", "kind": "tileset"},
                {"name": "enemies", "kind": "tileset", "many": true},
            ],
            "layout": {"folder": "levels", "file": "{id}-{slot}.{ext}"},
        }),
    });
    apply(Mutation::CreateItem {
        kind: "tileset".to_owned(),
        id: Some("pondside".to_owned()),
        fields: fields(json!({"title": "Pondside"})),
    });
    apply(Mutation::CreateItem {
        kind: "level".to_owned(),
        id: Some("ponds-edge".to_owned()),
        fields: fields(json!({"title": "Pond's Edge"})),
    });
    let path = "levels/ponds-edge-layout.json";
    let full = unit.service.project.root.join(path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(&full, serde_json::to_vec_pretty(&layout()).unwrap()).unwrap();
    apply(Mutation::SetAsset {
        item: "level/ponds-edge".to_owned(),
        slot: "layout".to_owned(),
        path: path.to_owned(),
    });
    for (link, to) in [
        ("tileset", "tileset/pondside"),
        ("enemies", "tileset/pondside"),
    ] {
        apply(Mutation::AddLink {
            from: "level/ponds-edge".to_owned(),
            link: link.to_owned(),
            to: to.to_owned(),
        });
    }
    unit
}

pub(super) fn fields(value: Value) -> Map<String, Value> {
    serde_json::from_value(value).unwrap()
}

/// The level that isn't Pond's Edge.
fn new_level(unit: &Unit) -> ItemRecord {
    let levels = unit
        .service
        .model()
        .backend()
        .load_items(&KindId::new("level").unwrap())
        .unwrap();
    levels
        .into_iter()
        .find(|item| item.id.0 != "ponds-edge")
        .expect("the new level")
}

#[test]
fn a_new_level_starts_with_the_empty_map_its_spec_says() {
    let unit = ponds_edge();
    let service = Arc::clone(&unit.service);
    let press = Mutation::CreateItem {
        kind: "level".to_owned(),
        id: None,
        fields: fields(json!({"title": "Level 1"})),
    };
    service.submit("levels", "header[0]", CREATE, vec![press]);
    let new = new_level(&unit);
    let part = new.parts.iter().find(|part| part.slot == "layout");
    let part = part.expect("the new level has a map");
    assert_eq!(
        part.path.as_str(),
        format!("levels/{}-layout.json", new.id.0)
    );
    let text = std::fs::read_to_string(service.project.root.join(part.path.as_str())).unwrap();
    let map: Value = serde_json::from_str(&text).unwrap();
    // Its spec's size, every cell empty, nothing placed, drawn from the
    // tile set it now links: never a copy of a sibling's.
    assert_eq!(
        map,
        json!({"width": 3, "height": 2, "tileset": "pondside",
               "grid": [[null, null, null], [null, null, null]], "entities": []})
    );
    // It is built from the same tile set; its other links are its own.
    let tileset = new.refs.iter().find(|r| r.name == "tileset").unwrap();
    assert_eq!(tileset.id.0, "pondside");
    assert!(!new.refs.iter().any(|r| r.name == "enemies"));
    // The music is made, not started: no part. Nor a values file: no
    // sibling binds its values through one.
    assert!(!new.parts.iter().any(|part| part.slot == "music"));
    assert!(!new.parts.iter().any(|part| part.slot == VALUES_SLOT));
    let key = ItemKey::parse(&format!("level/{}", new.id.0)).unwrap();
    assert!(service.model().backend().load_item(&key).unwrap().is_some());
}

/// Apply `mutation` to `unit`'s project as the user.
pub(super) fn apply(unit: &Unit, mutation: Mutation) {
    let envelope = Envelope::new(mutation, Actor::User, Origin::System);
    unit.service.model().apply(envelope).unwrap();
}

/// The record of `key` in `unit`'s project.
pub(super) fn record(unit: &Unit, key: &str) -> ItemRecord {
    let key = ItemKey::parse(key).unwrap();
    unit.service
        .model()
        .backend()
        .load_item(&key)
        .unwrap()
        .unwrap()
}

#[test]
fn a_map_is_written_only_where_nothing_is_and_kept_only_once_set() {
    let unit = ponds_edge();
    let root = unit.service.project.root.clone();
    // A file in the way stays as it is, and the slot stays unset.
    std::fs::write(root.join("levels/fresh-layout.json"), b"mine").unwrap();
    let press = Mutation::CreateItem {
        kind: "level".to_owned(),
        id: Some("fresh".to_owned()),
        fields: fields(json!({"title": "Fresh"})),
    };
    unit.service
        .submit("levels", "header[0]", CREATE, vec![press]);
    assert_eq!(
        std::fs::read(root.join("levels/fresh-layout.json")).unwrap(),
        b"mine"
    );
    assert!(record(&unit, "level/fresh").parts.is_empty());
    // A slot that can't be set takes its file away again.
    let ghost = ItemRecord::new(
        KindId::new("level").unwrap(),
        polywright_core::ItemId("ghost".to_owned()),
    );
    let path = ProjectPath::new("levels/ghost-layout.json").unwrap();
    unit.service
        .write_part(&ghost, "layout", &path, &json!({}), &|_| false);
    assert!(!root.join("levels/ghost-layout.json").exists());
}

#[test]
fn a_link_every_sibling_shares_is_the_new_ones_too() {
    let unit = ponds_edge();
    // Another level on the same tile set, with no map of its own.
    apply(
        &unit,
        Mutation::CreateItem {
            kind: "level".to_owned(),
            id: Some("bare".to_owned()),
            fields: fields(json!({"title": "Bare"})),
        },
    );
    apply(
        &unit,
        Mutation::AddLink {
            from: "level/bare".to_owned(),
            link: "tileset".to_owned(),
            to: "tileset/pondside".to_owned(),
        },
    );
    let press = Mutation::CreateItem {
        kind: "level".to_owned(),
        id: Some("fresh".to_owned()),
        fields: fields(json!({"title": "Fresh"})),
    };
    unit.service
        .submit("levels", "header[0]", CREATE, vec![press]);
    let fresh = record(&unit, "level/fresh");
    assert_eq!(fresh.refs.len(), 1);
    assert_eq!(fresh.parts.len(), 1);
}

/// Live run 11's levels: a map, and a values file the project's code
/// reads its fields from.
fn pondside_hop() -> Unit {
    let unit = Rig::new(Vec::new()).unit();
    apply(
        &unit,
        Mutation::RegisterType {
            kind: "tileset".to_owned(),
            definition: json!({"name": "Tile set", "parts": [{"name": "tiles",
                "accepts": ["image/*"], "contract": "tile_sheet@1", "spec": {"tile_size": 16}}]}),
        },
    );
    apply(
        &unit,
        Mutation::RegisterType {
            kind: "level".to_owned(),
            definition: json!({
                "name": "Level",
                "fields": {"type": "object", "properties": {
                    "title": {"type": "string"},
                    "flies": {"type": "integer"},
                    "order": {"type": "integer"}}},
                "parts": [{"name": "layout", "accepts": ["application/json"],
                           "contract": "tile_map@1",
                           "spec": {"width": 20, "height": 12, "tileset": "tileset"}}],
                "refs": [{"name": "tileset", "kind": "tileset"}],
                "layout": {"folder": "levels", "file": "{id}-{slot}.{ext}"},
            }),
        },
    );
    apply(
        &unit,
        Mutation::CreateItem {
            kind: "level".to_owned(),
            id: Some("level-01".to_owned()),
            fields: fields(json!({"title": "Pondside Hop", "flies": 5, "order": 1})),
        },
    );
    let layout = json!({
        "width": 20, "height": 12, "tileset": "",
        "grid": vec![vec![Value::Null; 20]; 12],
        "entities": [],
    });
    let root = &unit.service.project.root;
    for (slot, path, doc) in [
        ("layout", "levels/level-01-layout.json", layout),
        (
            "values",
            "data/level/level-01.json",
            json!({"flies": 5, "order": 1}),
        ),
    ] {
        std::fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
        std::fs::write(root.join(path), serde_json::to_vec(&doc).unwrap()).unwrap();
        apply(
            &unit,
            Mutation::SetAsset {
                item: "level/level-01".to_owned(),
                slot: slot.to_owned(),
                path: path.to_owned(),
            },
        );
    }
    unit
}

#[test]
fn a_new_level_starts_with_nothing_placed_and_a_values_file_of_its_own() {
    let unit = pondside_hop();
    let service = Arc::clone(&unit.service);
    let press = Mutation::CreateItem {
        kind: "level".to_owned(),
        id: Some("level-02".to_owned()),
        fields: fields(json!({"title": "Level 2", "flies": 8, "order": 2})),
    };
    service.submit("levels", "header[0]", CREATE, vec![press]);
    let new = record(&unit, "level/level-02");
    let root = &service.project.root;
    let read = |path: &str| -> Value {
        serde_json::from_slice(&std::fs::read(root.join(path)).unwrap()).unwrap()
    };
    // Its map is its spec's, empty.
    let map = read("levels/level-02-layout.json");
    assert_eq!(map["entities"], json!([]));
    assert_eq!(
        (map["width"].clone(), map["height"].clone()),
        (json!(20), json!(12))
    );
    // Level 2's values are bound to a file of its own, seeded from its
    // fields, so tuning it (the store rewrites a bound values file's
    // members) never changes level 1's.
    let values = new.parts.iter().find(|part| part.slot == "values");
    assert_eq!(values.unwrap().path.as_str(), "data/level/level-02.json");
    assert_eq!(
        read("data/level/level-02.json"),
        json!({"flies": 8, "order": 2})
    );
    assert_eq!(
        read("data/level/level-01.json"),
        json!({"flies": 5, "order": 1})
    );
}

#[test]
fn a_values_file_starts_from_the_kinds_fields_never_from_a_siblings() {
    let unit = pondside_hop();
    let catalog = unit.service.model().catalog().unwrap();
    let mut level = catalog.get("level").cloned().unwrap();
    let mut two = record(&unit, "level/level-01");
    two.id = polywright_core::ItemId("level-02".to_owned());
    // Each number and switch of the kind, at the item's value, else the
    // field's default; a field with neither, and a text, are left out. The
    // file goes at the kind's values path, whatever a sibling's is at.
    let properties = level.fields.as_mut().unwrap()["properties"]
        .as_object_mut()
        .unwrap();
    properties.insert(
        "dark".to_owned(),
        json!({"type": "boolean", "default": false}),
    );
    properties.insert(
        "gravity".to_owned(),
        json!({"type": "number", "default": 9.8}),
    );
    two.fields = fields(json!({"flies": 3, "title": "Two", "gravity": 12}));
    let (path, doc) = kind_values(&level, &two).unwrap();
    assert_eq!(path.as_str(), "data/level/level-02.json");
    assert_eq!(doc, json!({"dark": false, "flies": 3, "gravity": 12}));
    // No field a panel tunes with a value: no file. Nor for a kind with no
    // fields.
    two.fields = fields(json!({"title": "Two"}));
    let untuned = KindDef {
        fields: Some(json!({"type": "object", "properties": {"title": {"type": "string"}}})),
        ..level.clone()
    };
    assert_eq!(kind_values(&untuned, &two), None);
    let bare = KindDef {
        fields: None,
        ..level.clone()
    };
    assert_eq!(kind_values(&bare, &two), None);
    let shapeless = KindDef {
        fields: Some(json!({"type": "object"})),
        ..level
    };
    assert_eq!(kind_values(&shapeless, &two), None);
}

#[test]
fn what_is_not_there_or_has_no_place_starts_nothing() {
    let unit = ponds_edge();
    unit.service
        .start_like_siblings("level/ghost", &Origin::System);
    assert!(
        unit.service
            .model()
            .backend()
            .load_item(&ItemKey::parse("level/ghost").unwrap())
            .unwrap()
            .is_none()
    );
    // A board kind whose map has no layout to go in.
    apply(
        &unit,
        Mutation::RegisterType {
            kind: "board".to_owned(),
            definition: json!({"name": "Board",
                "parts": [{"name": "map", "accepts": ["application/json"], "contract": "tile_map@1",
                           "spec": {"width": 2, "height": 2, "tileset": "tileset"}}],
                "refs": [{"name": "tileset", "kind": "tileset"}]}),
        },
    );
    let press = Mutation::CreateItem {
        kind: "board".to_owned(),
        id: Some("one".to_owned()),
        fields: Map::new(),
    };
    unit.service
        .submit("boards", "header[0]", CREATE, vec![press]);
    assert!(record(&unit, "board/one").parts.is_empty());
    // A part that is no map starts from nothing.
    let catalog = unit.service.model().catalog().unwrap();
    let level = record(&unit, "level/ponds-edge");
    assert_eq!(unit.service.start_of(&catalog, &level, "music"), None);
}
