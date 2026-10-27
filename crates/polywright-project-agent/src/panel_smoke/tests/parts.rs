//! A part sink in a smoke run: pointed at an item, it reads the item's part
//! as the window's host does, so the panel is drawn with it and its visual
//! check sees what a user would.

use pipeui_core::compile;
use pipeui_core::engine::Update;
use pipeui_core::host::HostCall;
use pipeui_core::path::ProjectPath;
use pipeui_core::payload::Signal;
use pipeui_core::test_support::FakeAssets;
use polywright_context::testing::Seed;
use polywright_core::ItemId;
use polywright_core::item::{ItemRecord, PartRef};
use polywright_core::kind::{KindCatalog, KindDef, KindId};
use polywright_core::pipe_catalog::catalog;
use polywright_core::store::MemoryStateStore;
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
        by_user: false,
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

/// Story chapters, each with a markdown script, and levels, each with a
/// JSON map.
fn chapters() -> KindCatalog {
    let chapter: KindDef = toml::from_str(
        "id = \"chapter\"\nname = \"Chapter\"\n[[parts]]\nname = \"script\"\naccepts = [\"text/markdown\"]\n",
    )
    .unwrap();
    let level: KindDef = toml::from_str(
        "id = \"level\"\nname = \"Level\"\n[[parts]]\nname = \"map\"\naccepts = [\"application/json\"]\n",
    )
    .unwrap();
    KindCatalog::with_project(vec![chapter, level]).0
}

/// A project at `root` with one chapter whose script is written, and one
/// level whose map file isn't JSON.
fn story(root: &std::path::Path) -> MemoryStateStore {
    let store = MemoryStateStore::default();
    let registry = leviath_core::mime::MimeRegistry::builtin();
    std::fs::create_dir_all(root.join("story")).unwrap();
    for (kind, slot, path, text) in [
        (
            "chapter",
            "script",
            "story/vale-script.md",
            "# The Vale Awakens",
        ),
        ("level", "map", "story/vale-map.json", "not a map"),
    ] {
        std::fs::write(root.join(path), text).unwrap();
        let mut item = ItemRecord::new(KindId::new(kind).unwrap(), ItemId("vale".to_owned()));
        let path = ProjectPath::new(path).unwrap();
        item.parts.push(PartRef::detect(
            slot,
            path,
            text.as_bytes().to_vec(),
            &registry,
        ));
        store.save_item(&item).unwrap();
    }
    store
}

/// A panel that lists `kind`'s items and shows the picked one's `slot` in
/// a text input, through `via` (pipes from `part.content` to `editor.value`)
/// and `transforms`.
fn script_panel(kind: &str, slot: &str, via: &[(&str, &str)], transforms: Value) -> Value {
    let mut pipes = vec![
        json!({"from": "items.value", "to": "open.items"}),
        json!({"from": "open.rows", "to": "list.value"}),
        json!({"from": "list.select", "to": "open.select"}),
        json!({"from": "open.subject", "to": "part.target"}),
    ];
    pipes.extend(via.iter().map(|(from, to)| json!({"from": from, "to": to})));
    let mut transforms = transforms;
    transforms["open"] = json!({"kind": "builtin", "name": "selection",
                                "config": {"slot": slot, "first": true}});
    json!({
        "pipeui": 1, "id": "story", "title": "Story", "edits": [kind],
        "ui": {"kind": "column", "children": [
            {"kind": "table", "id": "list"},
            {"kind": "text_input", "id": "editor", "label": "Script", "multiline": true}
        ]},
        "sources": {"items": {"kind": "items", "of": kind}},
        "transforms": transforms,
        "sinks": {"part": {"kind": "item_part", "of": kind, "slot": slot}},
        "pipes": pipes
    })
}

/// What `updates` gave the text input `editor` as its value, last, as text.
fn script_shown(updates: &[Update]) -> Option<String> {
    updates.iter().rev().find_map(|update| match update {
        Update::Port {
            node,
            port,
            signal: Signal::Value(payload),
        } if node == "editor" && port == "value" => payload.as_text().ok().map(str::to_owned),
        _ => None,
    })
}

/// Smoke `doc` in the [`story`] project.
fn smoke_story(doc: &Value, assets: &FakeAssets) -> Smoke {
    let dir = tempfile::tempdir().unwrap();
    let store = story(dir.path());
    let world = World::of_project(&store, dir.path(), &chapters(), None, Arc::new(|_| None));
    let compiled = compile(doc, &catalog(), assets).unwrap();
    smoke(&compiled, assets, runner(), &world)
}

/// The errors of `smoke` that say a text shows null.
fn nulls(smoke: &Smoke) -> Vec<String> {
    let word = Rule::NullShown.word();
    let errors = smoke.report.errors.iter();
    let found = errors.filter(|error| error.message.starts_with(word));
    found
        .map(|error| format!("{} {}", error.pointer, error.message))
        .collect()
}

#[test]
fn a_chapter_s_markdown_script_reaches_its_text_input_as_its_builder_wired_it() {
    // The Story Chapters panel a live setup built: the script part read
    // through a transform that took the part as JSON, as item_part's
    // content was declared, so the editor showed "null". A text part now
    // comes as its text, and the same wiring shows the script.
    let script_load = r#"export function run(inputs) {
  var c = inputs.in;
  var text = "";
  if (c === undefined || c === null) text = "";
  else if (c.text !== undefined && c.text !== null) text = c.text;
  else if (c.json !== undefined && c.json !== null) text = String(c.json);
  return { out: { text: text } };
}"#;
    let assets = FakeAssets::new().with("story", "transforms/script-load.js", script_load);
    let load = json!({"load": {"kind": "js", "src": "transforms/script-load.js", "fire": ["in"],
        "in": {"in": "application/json"},
        "out": {"out": {"mime": "text/plain", "mode": "value"}}}});
    let doc = script_panel(
        "chapter",
        "script",
        &[("part.content", "load.in"), ("load.out", "editor.value")],
        load,
    );
    let smoke = smoke_story(&doc, &assets);
    assert_eq!(
        script_shown(&smoke.populated).as_deref(),
        Some("# The Vale Awakens")
    );
    assert_eq!(nulls(&smoke), Vec::<String>::new());
    // Piped straight in, too.
    let direct = script_panel(
        "chapter",
        "script",
        &[("part.content", "editor.value")],
        json!({}),
    );
    let smoke = smoke_story(&direct, &FakeAssets::new());
    assert_eq!(
        script_shown(&smoke.populated).as_deref(),
        Some("# The Vale Awakens")
    );
}

#[test]
fn an_editor_that_shows_the_word_null_for_a_picked_item_is_an_error() {
    // A map whose file isn't JSON comes back as null, which a text input
    // shows as the word: the check says so, where the editor is.
    let doc = script_panel(
        "level",
        "map",
        &[("part.content", "editor.value")],
        json!({}),
    );
    let smoke = smoke_story(&doc, &FakeAssets::new());
    assert_eq!(
        nulls(&smoke),
        [
            "/ui/children/1 smoke test: shows null: editor shows the word null with the first \
          item picked, not the item's value"
        ]
    );
}
