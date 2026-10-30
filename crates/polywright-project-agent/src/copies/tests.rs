//! A data file holding a copy of an item's field is said.

use leviath_core::mime::MimeRegistry;
use panel_spec::path::ProjectPath;
use polywright_core::ItemId;
use polywright_core::item::{ItemRecord, ItemRef, PartRef};
use polywright_core::kind::KindId;
use serde_json::json;

use super::*;

/// An item `kind/id` with `fields`.
fn item(kind: &str, id: &str, fields: Value) -> ItemRecord {
    let mut item = ItemRecord::new(KindId::new(kind).unwrap(), ItemId(id.to_owned()));
    item.fields = fields.as_object().cloned().unwrap_or_default();
    item
}

/// Live run 10's level, its layout a part of it, linked to its beetle; the
/// beetle; and a frog nothing names.
fn hop(dir: &Path) -> Vec<ItemRecord> {
    let mut level = item(
        "level",
        "ponds-edge",
        json!({"flies": 5, "order": 1, "title": "Pond's Edge", "secret": true}),
    );
    let path = "levels/ponds-edge-layout.json";
    let bytes = std::fs::read(dir.join(path)).unwrap_or_default();
    let at = ProjectPath::new(path).unwrap();
    level.parts.push(PartRef::detect(
        "layout",
        at,
        bytes,
        &MimeRegistry::builtin(),
    ));
    level.refs.push(ItemRef {
        name: "enemies".to_owned(),
        kind: KindId::new("character").unwrap(),
        id: ItemId("pond-beetle".to_owned()),
    });
    vec![
        level,
        item("character", "pond-beetle", json!({"speed": 2, "damage": 1})),
        item("character", "frog-hero", json!({"speed": 4, "lives": 3})),
        item("tileset", "pondside-tiles", json!({"tile_size": 16})),
    ]
}

/// Write `files` (path and JSON) under `dir`.
fn write(dir: &Path, files: &[(&str, Value)]) -> Vec<String> {
    for (path, value) in files {
        let at = dir.join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, value.to_string()).unwrap();
    }
    files.iter().map(|(path, _)| (*path).to_owned()).collect()
}

#[test]
fn a_data_file_s_copy_of_its_item_s_or_a_linked_or_named_item_s_field_is_said() {
    // Live run 10's map held `flies_count: 5`, its level's own `flies`;
    // live run 9's held the beetle's speed and damage.
    let dir = tempfile::tempdir().unwrap();
    let written = write(
        dir.path(),
        &[(
            "levels/ponds-edge-layout.json",
            json!({
                "meta": {"tile_size": 16, "levelOrder": 1},
                "tiles": [[0, 1], [1, 0]],
                "flies": [{"x": 5, "y": 2}],
                "flies_count": 5,
                "beetles": [{"x": 1, "beetle_speed": 2, "damage": 1, "secret": true}],
                "player": {"speed": 4},
            }),
        )],
    );
    let said = copies(dir.path(), &written, &hop(dir.path()));
    let copied: Vec<&str> = said
        .iter()
        .map(|note| note.split(", a copy").next().unwrap())
        .collect();
    assert_eq!(
        copied,
        [
            "levels/ponds-edge-layout.json holds `flies_count: 5`",
            "levels/ponds-edge-layout.json holds `levelOrder: 1`",
            "levels/ponds-edge-layout.json holds `secret: true`",
            "levels/ponds-edge-layout.json holds `damage: 1`",
            "levels/ponds-edge-layout.json holds `beetle_speed: 2`",
        ],
        "{said:#?}"
    );
    assert!(
        said[0].ends_with(
            "a copy of level/ponds-edge's `flies`, which lives in data/level/ponds-edge.json: \
             a change the user makes there never reaches the copy. Have it removed, and the \
             code read the values file instead."
        ),
        "{}",
        said[0]
    );
    // The frog's speed and the tile set's size are no copies: neither is
    // the layout's item, linked to it or named in it. Naming one makes it
    // concerned.
    let written = write(
        dir.path(),
        &[(
            "data/spawns.json",
            json!({"who": "character/frog-hero", "frog": {"speed": 4, "lives": 2}}),
        )],
    );
    let said = copies(dir.path(), &written, &hop(dir.path()));
    assert_eq!(said.len(), 1, "{said:#?}");
    assert!(said[0].contains("`speed: 4`, a copy of character/frog-hero's `speed`"));
}

#[test]
fn values_files_scratch_polywright_s_own_and_what_is_not_json_are_never_read() {
    let dir = tempfile::tempdir().unwrap();
    let copy = json!({"who": "level/ponds-edge", "flies": 5});
    let written = write(
        dir.path(),
        &[
            ("data/level/ponds-edge.json", copy.clone()),
            (".pw-scratch/check.json", copy.clone()),
            (".polywright/items/x.json", copy.clone()),
            ("notes.txt", copy.clone()),
        ],
    );
    std::fs::write(dir.path().join("broken.json"), "{not json").unwrap();
    let mut written = written;
    written.extend(["broken.json".to_owned(), "gone.json".to_owned()]);
    assert_eq!(
        copies(dir.path(), &written, &hop(dir.path())),
        Vec::<String>::new()
    );
}

#[test]
fn names_match_give_or_take_a_count_word_a_plural_and_the_item_s_own_name() {
    let beetle = item("character", "pond-beetle", json!({}));
    for (name, field) in [
        ("flies_count", "flies"),
        ("fly_count", "flies"),
        ("numFlies", "flies"),
        ("beetle_speed", "speed"),
        ("pondBeetleSpeed", "speed"),
        ("character_speed", "speed"),
        ("beetles", "beetle"),
        ("glass", "glass"),
    ] {
        assert!(same_name(name, field, &beetle), "{name} names {field}");
    }
    for (name, field) in [
        ("fly_speed", "speed"),
        ("speed", "max_speed"),
        ("count", "count"),
        ("pond", "beetle"),
    ] {
        assert!(!same_name(name, field, &beetle), "{name} is not {field}");
    }
    assert_eq!(words("flies"), ["fly"]);
    assert_eq!(words("bus"), ["bus"]);
    assert_eq!(singular("ies"), "ies");
}
