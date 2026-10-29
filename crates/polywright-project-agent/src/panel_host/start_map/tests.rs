//! Live run 10's New level: no map to paint, a palette of ids 0 to 7.

use std::sync::Arc;

use panel_spec::slice::{Actor, Origin};
use polywright_context::Envelope;
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::KindId;
use serde_json::{Map, Value, json};

use super::*;
use crate::panel_host::fresh::CREATE;
use crate::tests::support::{Rig, Unit};

/// Pond's Edge's layout, small: tiles, a legend, flies and a spawn.
fn layout() -> Value {
    json!({
        "meta": {"tile_size": 16, "level": "level/ponds-edge", "title": "Pond's Edge",
                 "legend": {"-1": {"name": "empty"}, "0": {"name": "grass-top"}}},
        "tiles": [[-1, -1, -1], [0, 0, 0]],
        "flies": [{"x": 8, "y": 8}],
        "player_spawn": {"x": 8, "y": 8},
        "flies_count": 1
    })
}

/// A project with run 10's level and tile set kinds, and Pond's Edge.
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
            "title": {"type": "string"}}}}),
    });
    apply(Mutation::RegisterType {
        kind: "level".to_owned(),
        definition: json!({
            "name": "Level",
            "fields": {"type": "object", "properties": {"title": {"type": "string"}}},
            "parts": [
                {"name": "layout", "accepts": ["application/json"],
                 "description": "Tile-map layout, edited on a tile grid."},
                {"name": "music", "accepts": ["audio/*"]},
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

fn fields(value: Value) -> Map<String, Value> {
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
fn a_new_level_starts_with_an_empty_map_like_its_siblings() {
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
    // The same size, every cell the legend's empty tile; the legend kept.
    assert_eq!(map["tiles"], json!([[-1, -1, -1], [-1, -1, -1]]));
    assert_eq!(map["meta"]["legend"], layout()["meta"]["legend"]);
    assert_eq!(map["meta"]["tile_size"], 16);
    // Pond's Edge's flies are its own; what names it names the new level.
    assert_eq!(map["flies"], json!([]));
    assert_eq!(map["meta"]["level"], format!("level/{}", new.id.0));
    assert_eq!(map["meta"]["title"], new.fields["title"]);
    // It is built from the same tile set; its other links are its own.
    let tileset = new.refs.iter().find(|r| r.name == "tileset").unwrap();
    assert_eq!(tileset.id.0, "pondside");
    assert!(!new.refs.iter().any(|r| r.name == "enemies"));
    // The music is made, not started: no part.
    assert!(!new.parts.iter().any(|part| part.slot == "music"));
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

/// A level `id` whose layout is the file `path` holding `bytes`.
fn level_with(unit: &Unit, id: &str, path: &str, bytes: &[u8]) {
    apply(
        unit,
        Mutation::CreateItem {
            kind: "level".to_owned(),
            id: Some(id.to_owned()),
            fields: fields(json!({"title": id})),
        },
    );
    let full = unit.service.project.root.join(path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(&full, bytes).unwrap();
    apply(
        unit,
        Mutation::SetAsset {
            item: format!("level/{id}"),
            slot: "layout".to_owned(),
            path: path.to_owned(),
        },
    );
}

#[test]
fn siblings_with_no_map_to_copy_leave_the_new_one_without() {
    let unit = ponds_edge();
    // Pond's Edge's file gone; the others' unreadable or rowless; and one
    // linking another tile set, so the levels share none.
    std::fs::remove_file(
        unit.service
            .project
            .root
            .join("levels/ponds-edge-layout.json"),
    )
    .unwrap();
    level_with(
        &unit,
        "garbled",
        "levels/garbled-layout.json",
        b"{\"tiles\": [[0]]",
    );
    level_with(
        &unit,
        "rowless",
        "levels/rowless-layout.json",
        b"{\"size\": 3}",
    );
    apply(
        &unit,
        Mutation::CreateItem {
            kind: "tileset".to_owned(),
            id: Some("other".to_owned()),
            fields: fields(json!({"title": "Other"})),
        },
    );
    apply(
        &unit,
        Mutation::AddLink {
            from: "level/rowless".to_owned(),
            link: "tileset".to_owned(),
            to: "tileset/other".to_owned(),
        },
    );
    let service = Arc::clone(&unit.service);
    let press = Mutation::CreateItem {
        kind: "level".to_owned(),
        id: Some("fresh".to_owned()),
        fields: fields(json!({"title": "Fresh"})),
    };
    service.submit("levels", "header[0]", CREATE, vec![press]);
    let fresh = record(&unit, "level/fresh");
    assert!(fresh.parts.is_empty());
    assert!(fresh.refs.is_empty());
    // An item that is not there, or of no kind, starts nothing.
    for key in ["level/ghost", "nokind/x", "not a key"] {
        service.start_like_siblings(key, &Origin::System);
    }
}

#[test]
fn a_map_is_written_only_where_nothing_is_and_kept_only_once_set() {
    let unit = ponds_edge();
    let service = &unit.service;
    let level = record(&unit, "level/ponds-edge");
    let doc = json!({"tiles": [[0]]});
    let root = &service.project.root;
    // A file there already is never written over.
    let taken = ProjectPath::new("levels/taken.json").unwrap();
    std::fs::write(root.join(taken.as_str()), b"mine").unwrap();
    service.write_part(&level, "layout", &taken, &doc, &|_| {
        panic!("set over a file")
    });
    assert_eq!(std::fs::read(root.join(taken.as_str())).unwrap(), b"mine");
    // One that can't be written sets nothing.
    let under_a_file = ProjectPath::new("levels/taken.json/map.json").unwrap();
    service.write_part(&level, "layout", &under_a_file, &doc, &|_| {
        panic!("set unwritten")
    });
    // One whose slot can't be set is taken away again.
    let refused = ProjectPath::new("levels/refused.json").unwrap();
    service.write_part(&level, "layout", &refused, &doc, &|_| false);
    assert!(!root.join(refused.as_str()).exists());
}

#[test]
fn a_map_is_emptied_whatever_its_rows_and_legend() {
    let unit = ponds_edge();
    let was = record(&unit, "level/ponds-edge");
    apply(
        &unit,
        Mutation::CreateItem {
            kind: "level".to_owned(),
            id: Some("next".to_owned()),
            fields: fields(json!({})),
        },
    );
    let now = record(&unit, "level/next");
    let empty = |doc: Value| emptied(doc, &was, &now);
    // Rows of text, the legend naming its empty tile as a plain string;
    // a row that is neither is left as it is.
    let text = json!({"rows": ["#..", "###", 7], "legend": {".": "Empty", "#": "ground"}});
    assert_eq!(empty(text).unwrap()["rows"], json!(["...", "...", 7]));
    // No legend: the top left cell's value; a key and a title renamed.
    let plain = json!({"grid": [[5, 6]], "level": "level/ponds-edge", "name": "Pond's Edge"});
    let plain = empty(plain).unwrap();
    assert_eq!(plain["grid"], json!([[5, 5]]));
    assert_eq!(plain["level"], "level/next");
    // The new level has no title: the old one's stays.
    assert_eq!(plain["name"], "Pond's Edge");
    // A legend whose empty tile is not a number, over cells that are.
    let odd = json!({"map": [[1]], "tile_legend": {"nil": {"name": "none"}, "1": {}}});
    assert_eq!(empty(odd).unwrap()["map"], json!([["nil"]]));
    // A whole map that is its rows; one with no rows, or none in them.
    assert_eq!(empty(json!([[3, 4]])).unwrap(), json!([[3, 3]]));
    assert_eq!(empty(json!({"size": 3})), None);
    assert_eq!(empty(json!({"tiles": [[]]})), None);
    assert_eq!(empty(json!({"tiles": [{}]})), None);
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

/// Live run 11's levels: a layout placing its things as bare `[x, y]`
/// cells, and a values file the game reads its fields from.
fn pondside_hop() -> Unit {
    let unit = Rig::new(Vec::new()).unit();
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
                           "description": "The tile map layout, laid out on a tile grid."}],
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
        "beetle_patrol_tiles": [12, 19], "beetle_start": [15, 9],
        "flies": [[1, 8], [5, 6]], "goal": [19, 9], "hero_start": [1, 9],
        "height": 12, "width": 20, "tile_size": 16,
        "rows": vec![vec!["empty"; 20]; 12],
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
    // Level 1's flies, hero, beetle and goal are its own: none is copied.
    let map = read("levels/level-02-layout.json");
    assert_eq!(map["flies"], json!([]));
    for gone in ["hero_start", "beetle_start", "goal"] {
        assert!(map.get(gone).is_none(), "{gone} copied: {map}");
    }
    assert_eq!(
        (map["width"].clone(), map["tile_size"].clone()),
        (json!(20), json!(16))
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
fn a_values_file_goes_where_the_siblings_does_named_for_the_new_item() {
    let unit = pondside_hop();
    let service = &unit.service;
    let root = &service.project.root;
    let mut sibling = record(&unit, "level/level-01");
    let new = |fields_of: Value| {
        let mut new = sibling.clone();
        new.id = polywright_core::ItemId("level-02".to_owned());
        new.fields = fields(fields_of);
        new
    };
    let at = |path: &str, bytes: &[u8]| {
        let mut moved = sibling.clone();
        std::fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
        std::fs::write(root.join(path), bytes).unwrap();
        let part = moved
            .parts
            .iter_mut()
            .find(|p| p.slot == VALUES_SLOT)
            .unwrap();
        part.path = ProjectPath::new(path).unwrap();
        moved
    };
    let two = new(json!({"flies": 3, "title": "Two"}));
    // Beside the sibling's, wherever it is, with only the members it has.
    let custom = at("config/levels/level-01.json", b"{\"flies\": 5}");
    let (path, doc) = service.sibling_values(&custom, &two).unwrap();
    assert_eq!(path.as_str(), "config/levels/level-02.json");
    assert_eq!(doc, json!({"flies": 3}));
    // A file not named for the sibling would be the sibling's own.
    let shared = at("config/levels.json", b"{\"flies\": 5}");
    assert_eq!(service.sibling_values(&shared, &two), None);
    // No field to seed it from; not an object; not there; no values part.
    let untitled = new(json!({"title": "Two"}));
    assert_eq!(service.sibling_values(&sibling, &untitled), None);
    let list = at("data/level/level-01.json", b"[1]");
    assert_eq!(service.sibling_values(&list, &two), None);
    let gone = at("data/level/gone.json", b"{}");
    std::fs::remove_file(root.join("data/level/gone.json")).unwrap();
    assert_eq!(service.sibling_values(&gone, &two), None);
    sibling.parts.retain(|part| part.slot != VALUES_SLOT);
    assert_eq!(service.sibling_values(&sibling, &two), None);
}
