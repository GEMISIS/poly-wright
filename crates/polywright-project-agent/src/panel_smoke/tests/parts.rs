//! A part sink in a smoke run: pointed at an item, it reads the item's part
//! as the window's host does, so the panel is drawn with it and its visual
//! check sees what a user would.

use pipeui_core::compile;
use pipeui_core::engine::Update;
use pipeui_core::host::HostCall;
use pipeui_core::path::ProjectPath;
use pipeui_core::payload::Signal;
use pipeui_core::test_support::FakeAssets;
use polywright_core::ItemId;
use polywright_core::item::{ItemRecord, PartRef};
use polywright_core::kind::{KindCatalog, KindDef, KindId};
use polywright_core::pipe_catalog::catalog;
use polywright_core::store::{ItemStore, MemoryStateStore};
use serde_json::{Value, json};

use super::super::*;
use super::runner;

/// Heroes, each with an animated sprite kept as one sheet.
fn heroes() -> KindCatalog {
    let hero: KindDef = toml::from_str(
        r#"
id = "hero"
name = "Hero"
[[parts]]
name = "sprite"
accepts = ["image/*"]
[parts.animation]
frame_size = "2x2"
storage = "sheet"
states = [{ name = "idle", frames = 2 }, { name = "walk", frames = 3 }]
"#,
    )
    .unwrap();
    KindCatalog::with_project(vec![hero]).0
}

/// A project at `root` with one hero whose sprite landed as a sprite artist
/// leaves it, in its slot in this order: the index, the key pose, and the
/// sheet.
fn project(root: &std::path::Path) -> MemoryStateStore {
    let store = MemoryStateStore::default();
    let index = json!({"frame_size": "2x2", "fps": 8, "storage": "sheet",
        "sheet": "knight-sprite.png", "key": "knight-sprite-key.png", "states": [
        {"name": "idle", "loop": true, "frames": [{"x": 0, "y": 0}, {"x": 2, "y": 0}]},
        {"name": "walk", "loop": true,
         "frames": [{"x": 0, "y": 2}, {"x": 2, "y": 2}, {"x": 4, "y": 2}]}]});
    let mut hero = ItemRecord::new(KindId::new("hero").unwrap(), ItemId("knight".to_owned()));
    let registry = leviath_core::mime::MimeRegistry::builtin();
    std::fs::create_dir_all(root.join("characters")).unwrap();
    for (path, bytes) in [
        (
            "characters/knight-sprite.json",
            index.to_string().into_bytes(),
        ),
        ("characters/knight-sprite-key.png", b"key".to_vec()),
        ("characters/knight-sprite.png", b"sheet".to_vec()),
    ] {
        std::fs::write(root.join(path), &bytes).unwrap();
        let path = ProjectPath::new(path).unwrap();
        hero.parts
            .push(PartRef::detect("sprite", path, bytes, &registry));
    }
    store.save_item(&hero).unwrap();
    store
}

/// A panel that lists heroes and edits the picked one's sprite.
fn panel() -> Value {
    json!({
        "pipeui": 1, "id": "sprites", "title": "Sprites", "edits": ["hero"],
        "ui": {"kind": "column", "children": [
            {"kind": "table", "id": "list"},
            {"kind": "animation", "id": "anim", "label": "Sprite", "frame_size": "2x2",
             "states": ["idle", "walk"]}
        ]},
        "sources": {"heroes": {"kind": "items", "of": "hero"}},
        "transforms": {"open": {"kind": "builtin", "name": "selection",
                                "config": {"slot": "sprite", "first": true}}},
        "sinks": {"part": {"kind": "item_part", "of": "hero", "slot": "sprite"}},
        "pipes": [
            {"from": "heroes.value", "to": "open.items"},
            {"from": "open.rows", "to": "list.value"},
            {"from": "list.select", "to": "open.select"},
            {"from": "open.subject", "to": "part.target"},
            {"from": "part.content", "to": "anim.value"},
            {"from": "anim.save", "to": "part.write"}
        ]
    })
}

/// What `updates` gave the animation element `anim` as its value, last.
fn shown(updates: &[Update]) -> Option<Value> {
    updates.iter().rev().find_map(|update| match update {
        Update::Port {
            node,
            port,
            signal: Signal::Value(payload),
        } if node == "anim" && port == "value" => payload.as_json().ok(),
        _ => None,
    })
}

#[test]
fn a_part_sink_reads_the_picked_item_s_landed_sheet_for_its_editor() {
    let dir = tempfile::tempdir().unwrap();
    let store = project(dir.path());
    let world = World::of_project(&store, dir.path(), &heroes(), None, Arc::new(|_| None));
    let assets = FakeAssets::new();
    let compiled = compile(&panel(), &catalog(), &assets).unwrap();
    let smoke = smoke(&compiled, &assets, runner(), &world);
    // With the hero picked, its editor is sent the sheet it landed with,
    // every state's cells in it: the panel is drawn with them.
    let doc = shown(&smoke.populated).expect("the editor was sent the hero's sprite");
    assert_eq!(doc["sheet"], "characters/knight-sprite.png");
    assert_eq!(doc["key"], "characters/knight-sprite-key.png");
    assert_eq!(doc["states"][1]["frames"][2], json!({"x": 4, "y": 2}));
    // With none, it is sent nothing.
    assert_eq!(shown(&smoke.empty), None);
}

#[test]
fn a_part_sink_sends_nothing_for_what_it_can_t_read() {
    let dir = tempfile::tempdir().unwrap();
    let store = project(dir.path());
    let world = World::of_project(&store, dir.path(), &heroes(), None, Arc::new(|_| None));
    let call = |slot: Option<&str>| HostCall {
        panel: "p".to_owned(),
        node: "part".to_owned(),
        kind: "item_part".to_owned(),
        config: json!({"of": "hero", "slot": slot})
            .as_object()
            .cloned()
            .unwrap(),
        bound: Vec::new(),
    };
    let sent = |world: &World, value: Value| world.part(&call(Some("sprite")), Some(&value));
    // The slot a target names is the one read; the sink's, else.
    let named = world.part(
        &call(None),
        Some(&json!({"key": "hero/knight", "slot": "sprite"})),
    );
    assert_eq!(named[0].port, "content");
    assert_eq!(sent(&world, json!({"key": "hero/knight"})).len(), 1);
    for value in [
        json!(null),
        json!({"key": ""}),
        json!({"key": "hero/nobody"}),
        json!({"key": "not a key"}),
        json!({"key": "hero/knight", "slot": "portrait"}),
    ] {
        assert!(sent(&world, value.clone()).is_empty(), "{value}");
    }
    assert!(world.part(&call(None), None).is_empty());
    // A world of items values alone reads no part.
    let bare = World::new(Default::default(), None, Arc::new(|_| None));
    assert!(sent(&bare, json!({"key": "hero/knight"})).is_empty());
}
