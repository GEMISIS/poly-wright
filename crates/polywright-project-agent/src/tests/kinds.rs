//! Shared fixtures for the project's kinds and items in tasks: a small
//! story project's kinds, its items with real files, and an agent that
//! draws shots' frames from its characters.

use leviath_core::mime::{Blob, MimeRegistry, MimeType};
use panel_spec::path::ProjectPath;
use polywright_backend::tools::DispatchArgs;
use polywright_context::testing::Seed;
use polywright_core::ItemId;
use polywright_core::capability::ModelInfo;
use polywright_core::clock::Timestamp;
use polywright_core::item::{ItemKey, ItemRecord, ItemRef, PartRef};
use polywright_core::kind::{KindDef, KindId, KindRef};
use polywright_core::specialist::{ProjectSpecialist, SPECIALIST_SCHEMA};
use serde_json::{Value, json};

use super::support::*;

/// The story's kinds: a character with a sheet picture, a location with a
/// plate, and a shot with a frame, its cast and its location, kept in
/// `art/shots`.
pub(crate) fn story_kinds() -> Vec<KindDef> {
    [
        r#"
id = "character"
name = "Character"
description = "Someone in the story"
[[parts]]
name = "sheet"
accepts = ["image/*"]
"#,
        r#"
id = "location"
name = "Location"
[[parts]]
name = "plate"
accepts = ["image/*"]
"#,
        r#"
id = "shot"
name = "Shot"
fields = { type = "object", properties = { title = { type = "string" } } }
[[parts]]
name = "frame"
accepts = ["image/*"]
[[parts]]
name = "boards"
accepts = ["image/*"]
many = true
[[refs]]
name = "characters"
kind = "character"
many = true
[[refs]]
name = "location"
kind = "location"
[layout]
folder = "art/shots"
"#,
    ]
    .iter()
    .map(|text| toml::from_str(text).unwrap())
    .collect()
}

/// A kind id.
pub(crate) fn kind(id: &str) -> KindId {
    KindId::new(id).unwrap()
}

/// The item `kind/id`.
pub(crate) fn key(text: &str) -> ItemKey {
    ItemKey::parse(text).unwrap()
}

/// A part filling `slot` with `bytes` of type `mime` at `path`.
pub(crate) fn part(slot: &str, path: &str, mime: &str, bytes: &[u8]) -> PartRef {
    let blob = Blob::new(MimeType::parse(mime).unwrap(), bytes.to_vec());
    PartRef::describe(
        slot,
        ProjectPath::new(path).unwrap(),
        &blob,
        &MimeRegistry::builtin(),
    )
}

/// A link through `name` to `target`.
pub(crate) fn link(name: &str, target: &str) -> ItemRef {
    let target = key(target);
    ItemRef {
        name: name.to_string(),
        kind: target.kind,
        id: target.id,
    }
}

/// The item `text` with nothing in it.
pub(crate) fn item(text: &str) -> ItemRecord {
    let key = key(text);
    ItemRecord::new(key.kind, key.id)
}

/// Give `rig` the story's kinds, and its items: Mira with her sheet in the
/// project, the opening shot that names her and a dock with no record, and
/// a picture dropped into a conversation, kept in the blob cache.
pub(crate) fn with_story(rig: &Rig) {
    let store = &rig.store.inner;
    for kind in story_kinds() {
        store.save_kind(&kind).unwrap();
    }
    let root = &rig.project.root;
    std::fs::create_dir_all(root.join("art")).unwrap();
    std::fs::write(root.join("art/mira.png"), png()).unwrap();
    let mut mira = item("character/mira");
    mira.parts
        .push(part("sheet", "art/mira.png", "image/png", &png()));
    store.save_item(&mira).unwrap();
    let mut opening = item("shot/opening");
    opening
        .fields
        .insert("title".to_string(), json!("The opening"));
    opening.refs = vec![
        link("characters", "character/mira"),
        link("location", "location/dock"),
    ];
    store.save_item(&opening).unwrap();
    let local = ".polywright/local/blobs/dropped";
    std::fs::create_dir_all(root.join(".polywright/local/blobs")).unwrap();
    std::fs::write(root.join(local), b"drop").unwrap();
    let mut dropped = ItemRecord::new(kind("attachment"), ItemId("drop".to_string()));
    dropped
        .parts
        .push(part("content", local, "image/webp", b"drop"));
    store.save_item(&dropped).unwrap();
}

/// The storyboard artist's graph: it plans on Muse, then draws on
/// `brush-1`, with a region for the characters it is shown.
pub(crate) fn artist_graph() -> Value {
    json!({
        "title": "Storyboard artist",
        "entry": "plan",
        "inputs": [task_input()],
        "layout": layout(vec![
            pinned("task"),
            taking("character", "image/*"),
            taking("shot", "text/*"),
            taking("frames", "image/*"),
        ]),
        "stages": [
            {"name": "plan", "model": {"models": [{"model": "muse-spark-1.3"}]}, "tools": ["context_write"]},
            {"name": "draw", "mode": "output", "allow_complete": true, "require_output": true, "tools": ["submit_output"],
             "layout": layout(vec![taking("character", "image/*"), taking("frames", "image/*")]),
             "model": {"models": [{"model": "brush-1"}]},
             "output_routing": {"image/*": "frames"},
             "output": {"artifacts": [{"name": "frame", "mime_type": "image/*", "required": true}]}}
        ],
        "edges": [{"name": "draw", "from": "plan", "to": "draw"}]
    })
}

/// The storyboard artist: it reads characters and draws shots' frames.
pub(crate) fn artist() -> ProjectSpecialist {
    ProjectSpecialist {
        schema: SPECIALIST_SCHEMA,
        id: "storyboard-artist".to_string(),
        name: "Storyboard artist".to_string(),
        description: "Draws a shot's frame".to_string(),
        read_only: false,
        focus: None,
        needs: Vec::new(),
        consumes: vec![KindRef {
            kind: kind("character"),
            slot: None,
        }],
        produces: vec![KindRef {
            kind: kind("shot"),
            slot: Some("frame".to_string()),
        }],
        route: None,
        regions: Vec::new(),
        model_reason: "Its draw stage makes pictures, which Muse Spark can't.".to_string(),
        graph: artist_graph(),
        stages: serde_json::from_value(json!([
            {"name": "plan", "role": "plan", "purpose": "prose", "outputs": []},
            {"name": "draw", "role": "make", "purpose": "illustration", "outputs": ["image/*"]}
        ]))
        .unwrap(),
        roles: Vec::new(),
        created_at: Timestamp::now(),
    }
}

/// Meta's Muse Spark as Leviath's catalog describes it.
pub(crate) fn muse() -> ModelInfo {
    ModelInfo {
        provider: "meta".to_string(),
        model: "muse-spark-1.3".to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string(), "image/*".to_string()],
        output_types: vec!["text/*".to_string()],
        supports_tools: true,
        context_window: None,
        configured: true,
        pricing: None,
    }
}

/// A model that draws.
pub(crate) fn brush() -> ModelInfo {
    ModelInfo {
        provider: "acme".to_string(),
        model: "brush-1".to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string(), "image/*".to_string()],
        output_types: vec!["image/png".to_string()],
        supports_tools: true,
        context_window: None,
        configured: true,
        pricing: None,
    }
}

/// A dispatch of `specialist` handing it `items`, filling `target`.
pub(crate) fn handing(specialist: &str, items: &[&str], target: Option<&str>) -> DispatchArgs {
    DispatchArgs {
        copy: Vec::new(),
        repairing: None,
        specialist: specialist.to_string(),
        title: "Draw the opening".to_string(),
        task: "Draw the opening shot's frame".to_string(),
        constraints: Vec::new(),
        acceptance: Vec::new(),
        live_view: false,
        items: items.iter().map(|text| (*text).to_string()).collect(),
        target: target.map(str::to_string),
        new_panels: Vec::new(),
        focus: None,
        ambiguous: false,
        animation: None,
        slot: None,
        count: None,
        missing: false,
        file: None,
        inputs: Default::default(),
    }
}
