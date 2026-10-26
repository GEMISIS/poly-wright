//! Tests for [`super`]: what an item editor is built of. That it checks
//! clean and works is held in [`crate::panel_tools`]'s tests, where it is
//! added to a panel.

use polywright_core::kind::{KindCatalog, KindDef};
use serde_json::json;

use super::*;

/// The kinds a character editor is built for.
pub(crate) fn kinds() -> KindCatalog {
    let character: KindDef = toml::from_str(
        r#"
id = "character"
name = "Character"
[fields]
type = "object"
[fields.properties.name]
type = "string"
[fields.properties.spells]
type = "array"
items = { type = "string", format = "ref:note" }
[[parts]]
name = "sprite"
accepts = ["image/png"]
image = { size = "64x64" }
[[parts]]
name = "map"
accepts = ["application/json"]
"#,
    )
    .unwrap();
    let note: KindDef = toml::from_str("id = \"note\"\nname = \"Note\"\n").unwrap();
    let level: KindDef = toml::from_str(
        "id = \"level\"\nname = \"Level\"\n[[parts]]\nname = \"map\"\naccepts = [\"application/json\"]\n",
    )
    .unwrap();
    let hero: KindDef = toml::from_str(
        r#"
id = "hero"
name = "Hero"
[[parts]]
name = "sprite"
accepts = ["image/*"]
[parts.animation]
frame_size = "16x16"
states = [{ name = "idle", frames = 2 }, { name = "walk", frames = 4 }]
"#,
    )
    .unwrap();
    KindCatalog::with_project(vec![character, note, level, hero]).0
}

#[test]
fn an_animation_editor_edits_the_kind_s_animated_part() {
    let built = build(&kinds(), &no_ids, &asked("hero", &["animation"])).unwrap();
    let elements = json!(built.elements).to_string();
    assert!(
        elements.contains("\"frame_size\":\"16x16\"") && elements.contains("[\"idle\",\"walk\"]"),
        "{elements}"
    );
    let pipe = |from: &str, to: &str| built.pipes.iter().any(|(f, t, _)| f == from && t == to);
    assert!(pipe("cast-animation-part.content", "cast-animation.value"));
    assert!(pipe("cast-animation.save", "cast-animation-part.write"));
    assert!(pipe("cast-open.subject", "cast-animation.subject"));
    let part = built
        .nodes
        .iter()
        .find(|(_, id, _)| id == "cast-animation-part");
    assert_eq!(part.unwrap().2["slot"], "sprite");
    // A kind with no animated part has nothing for it to edit.
    let none = build(&kinds(), &no_ids, &asked("level", &["animation"])).unwrap_err();
    assert!(none.contains("no animated part"), "{none}");
}

/// No kind has items.
fn no_ids(_: &str) -> Vec<String> {
    Vec::new()
}

#[test]
fn a_form_s_pickers_of_linked_items_list_their_ids() {
    let ids = |kind: &str| vec![format!("{kind}-one"), format!("{kind}-two")];
    let built = build(&kinds(), &ids, &asked("character", &["form"])).unwrap();
    let elements = json!(built.elements).to_string();
    assert!(
        elements.contains("\"items\":{\"note\":[\"note-one\",\"note-two\"]}"),
        "{elements}"
    );
    // The pickers also follow the linked kind's items live.
    let pipe = |from: &str, to: &str| built.pipes.iter().any(|(f, t, _)| f == from && t == to);
    assert!(pipe("cast-ref-note.value", "cast-form.items"));
    assert!(built.nodes.iter().any(|(_, id, _)| id == "cast-ref-note"));
    // A kind that links to nothing has no pickers to fill.
    let built = build(&kinds(), &ids, &asked("note", &["form"])).unwrap();
    assert!(!json!(built.elements).to_string().contains("\"items\""));
}

/// An ask for `editors` of `kind`.
fn asked(kind: &str, editors: &[&str]) -> Asked {
    Asked {
        kind: kind.into(),
        section: "cast".into(),
        editors: editors.iter().map(|e| e.to_string()).collect(),
        agent: None,
        list: None,
        columns: None,
    }
}

#[test]
fn an_editor_is_its_list_its_editors_and_their_pipes() {
    let mut ask = asked("character", &["form", "raster"]);
    ask.agent = Some("artist".into());
    ask.columns = Some(json!([{"key": "name", "label": "Name"}]));
    let built = build(&kinds(), &no_ids, &ask).unwrap();
    let ids: Vec<&str> = built.nodes.iter().map(|(_, id, _)| id.as_str()).collect();
    for id in [
        "cast-items",
        "cast-open",
        "cast-fields",
        "cast-update",
        "cast-raster-part",
        "cast-agent",
        "cast-make-again",
        "cast-again",
        "cast-ready",
    ] {
        assert!(ids.contains(&id), "{id}: {ids:?}");
    }
    let open = &built.nodes[1].2;
    assert_eq!(
        open["config"],
        json!({"first": true, "columns": [{"key": "name", "label": "Name"}], "slot": "sprite"})
    );
    let pipe = |from: &str, to: &str| built.pipes.iter().any(|(f, t, _)| f == from && t == to);
    // The open item drives every editor, and Regenerate fills that item.
    assert!(pipe("cast-open.subject", "cast-form.subject"));
    assert!(pipe("cast-open.subject", "cast-raster.subject"));
    assert!(pipe("cast-open.target", "cast-raster-part.target"));
    assert!(pipe("cast-open.item", "cast-again.item"));
    assert!(pipe("cast-again.request", "cast-make-again.dispatch"));
    assert!(pipe("cast-ready.disabled", "cast-regenerate.disabled"));
    assert!(pipe("cast-raster.selection", "cast-again.selection"));
    let raster = json!(built.elements).to_string();
    assert!(raster.contains("\"size\":\"64x64\""), "{raster}");
    let paths: Vec<&str> = built.assets.iter().map(|(path, _)| *path).collect();
    assert_eq!(
        paths,
        [
            "transforms/saved.js",
            "transforms/fresh.js",
            "transforms/again.js",
            "transforms/ready.js"
        ]
    );
}

/// The live run's Characters & Spells listed its sprite as it listed a
/// field, with no slot, and the column was empty: a column that names a
/// part, not a field, says whether the part is made.
#[test]
fn a_column_that_names_a_part_shows_whether_it_is_made() {
    let mut ask = asked("character", &["form"]);
    ask.columns = Some(json!([
        {"key": "name", "label": "Name"},
        {"key": "sprite", "label": "Sprite made?"},
        {"key": "map", "label": "Map", "slot": "map"},
        "odd"
    ]));
    let built = build(&kinds(), &no_ids, &ask).unwrap();
    assert_eq!(
        built.nodes[1].2["config"]["columns"],
        json!([
            {"key": "name", "label": "Name"},
            {"key": "sprite", "label": "Sprite made?", "slot": "sprite"},
            {"key": "map", "label": "Map", "slot": "map"},
            "odd"
        ])
    );
}

#[test]
fn a_document_editor_reads_and_saves_its_own_part() {
    let mut ask = asked("character", &["tile_grid", "lanes"]);
    ask.list = Some("select".into());
    // Its agent's Regenerate takes no area: there is no picture to select in.
    ask.agent = Some("artist".into());
    let with_agent = build(&kinds(), &no_ids, &ask).unwrap();
    assert!(
        !with_agent
            .pipes
            .iter()
            .any(|(_, to, _)| to == "cast-again.selection")
    );
    ask.agent = None;
    let built = build(&kinds(), &no_ids, &ask).unwrap();
    let pipe = |from: &str, to: &str| built.pipes.iter().any(|(f, t, _)| f == from && t == to);
    assert!(pipe("cast-tile_grid-part.content", "cast-tile_grid.value"));
    assert!(pipe("cast-tile_grid.save", "cast-tile_grid-part.write"));
    assert!(pipe("cast-lanes-split.click", "cast-lanes.split"));
    assert!(pipe("cast-list.value", "cast-open.key"));
    assert!(pipe("cast-tile_grid-tool.value", "cast-tile_grid.tool"));
    // No agent, no actions; a selection with no part slot.
    assert!(!built.nodes.iter().any(|(_, id, _)| id == "cast-agent"));
    assert_eq!(built.nodes[1].2["config"], json!({"first": true}));
    assert_eq!(capital("play"), "Play");
    assert_eq!(capital(""), "");
}

#[test]
fn an_editor_the_kind_can_t_take_is_refused_saying_why() {
    let kinds = kinds();
    assert!(
        build(&kinds, &no_ids, &asked("monster", &["form"]))
            .unwrap_err()
            .contains("its kinds are: ")
    );
    assert!(
        build(&kinds, &no_ids, &asked("character", &[]))
            .unwrap_err()
            .contains("at least one editor")
    );
    assert!(
        build(&kinds, &no_ids, &asked("character", &["canvas"]))
            .unwrap_err()
            .contains("no editor \"canvas\"")
    );
    let mut odd = asked("character", &["form"]);
    odd.list = Some("grid".into());
    assert!(
        build(&kinds, &no_ids, &odd)
            .unwrap_err()
            .contains("\"table\" or \"select\"")
    );
    let wrong = build(&kinds, &no_ids, &asked("note", &["raster"])).unwrap_err();
    assert!(
        wrong.contains("the kind note has no part a raster edits"),
        "{wrong}"
    );
    assert!(build(&kinds, &no_ids, &asked("note", &["lanes"])).is_err());
    assert!(build(&kinds, &no_ids, &asked("note", &["tile_grid"])).is_err());
    let wrong = build(&kinds, &no_ids, &asked("level", &["raster"])).unwrap_err();
    assert!(
        wrong.ends_with("its parts are: map (application/json)"),
        "{wrong}"
    );
    // A form of a kind with no fields edits an open object.
    let built = build(&kinds, &no_ids, &asked("note", &["form"])).unwrap();
    let schema = built.nodes.iter().find(|(role, _, _)| *role == "schema");
    assert_eq!(
        schema.map(|(_, _, s)| s.clone()),
        Some(json!({"type": "object"}))
    );
}

#[test]
fn a_link_to_an_unknown_kind_gets_no_live_source() {
    let kind: KindDef = toml::from_str(
        "id = \"hero\"\nname = \"Hero\"\n[fields]\ntype = \"object\"\n[fields.properties.foe]\ntype = \"string\"\nformat = \"ref:ghost\"\n",
    )
    .unwrap();
    let kinds = KindCatalog::with_project(vec![kind]).0;
    let built = build(&kinds, &no_ids, &asked("hero", &["form"])).unwrap();
    assert!(!built.nodes.iter().any(|(_, id, _)| id.contains("-ref-")));
}
