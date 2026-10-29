//! A JSON part started by hand ([`Mutation::StartPart`]): live run 13's
//! level had no map, and the only way to one was a paid agent.

use panel_spec::error::ErrorCode;
use panel_spec::slice::{Actor, Mutation};
use serde_json::json;

use crate::fixture_tests::{Project, create, env, project};
use crate::item::ItemKey;
use crate::kind::KindDef;
use crate::store::Refusal;

/// A level kind whose map is a JSON part laid out under `levels/`, and a
/// picture part, with the level `level/one`.
fn levels() -> Project {
    let p = project();
    let kind: KindDef = panel_spec::yaml::from_yaml(
        r#"
id: level
name: Level
fields: { type: object, properties: { title: { type: string } } }
parts:
  - { name: tile_map, accepts: ["application/json"] }
  - { name: shot, accepts: ["image/*"] }
layout: { folder: levels, file: "{id}-{slot}.{ext}" }
"#,
    )
    .unwrap();
    let definition = serde_json::to_value(&kind).unwrap();
    let register = Mutation::RegisterType {
        kind: "level".into(),
        definition,
    };
    p.store.apply(env(register)).unwrap();
    create(&p.store, "level", "one", json!({"title": "One"})).unwrap();
    p
}

/// `slot` of `level/one` started from `value`.
fn start(slot: &str, value: serde_json::Value) -> Mutation {
    Mutation::StartPart {
        item: "level/one".into(),
        slot: slot.into(),
        value,
    }
}

/// The code a refusal of `mutation` in `p` gives.
fn refused(p: &Project, mutation: Mutation) -> ErrorCode {
    match p.store.apply(env(mutation)) {
        Err(Refusal::Rejected(error)) => error.code,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn a_started_part_is_written_where_its_kind_lays_it_out_and_undone_away() {
    let p = levels();
    let map = json!({"width": 2, "height": 1, "cells": [["empty", "empty"]]});
    let applied = p.store.apply(env(start("tile_map", map.clone()))).unwrap();
    let file = p.root().join("levels/one-tile_map.json");
    let written: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(written, map);
    let key = ItemKey::parse("level/one").unwrap();
    let record = p.store.backend().load_item(&key).unwrap().unwrap();
    let part = record.parts.iter().find(|part| part.slot == "tile_map");
    assert_eq!(
        part.map(|part| part.path.as_str()),
        Some("levels/one-tile_map.json")
    );
    // Started once: again is refused, the part being made.
    assert_eq!(
        refused(&p, start("tile_map", map)),
        ErrorCode::MutationNotPermitted
    );
    p.store
        .undo(applied.seq.unwrap(), Actor::User, false)
        .unwrap();
    assert!(!file.exists());
    let record = p.store.backend().load_item(&key).unwrap().unwrap();
    assert!(record.parts.is_empty());
}

#[test]
fn a_kind_with_no_layout_keeps_a_started_part_in_its_own_folder() {
    let p = levels();
    let kind: KindDef = panel_spec::yaml::from_yaml(
        "id: board\nname: Board\nparts:\n  - { name: grid, accepts: [\"application/json\"] }\n",
    )
    .unwrap();
    let definition = serde_json::to_value(&kind).unwrap();
    let register = Mutation::RegisterType {
        kind: "board".into(),
        definition,
    };
    p.store.apply(env(register)).unwrap();
    create(&p.store, "board", "b", json!({})).unwrap();
    let start = Mutation::StartPart {
        item: "board/b".into(),
        slot: "grid".into(),
        value: json!([[0]]),
    };
    p.store.apply(env(start)).unwrap();
    assert!(p.root().join("board/b-grid.json").exists());
}

#[test]
fn only_a_json_part_not_made_whose_file_is_not_there_starts() {
    let p = levels();
    assert_eq!(
        refused(&p, start("shot", json!({}))),
        ErrorCode::SchemaViolation
    );
    assert_eq!(
        refused(&p, start("nothing", json!({}))),
        ErrorCode::SchemaViolation
    );
    // A file there is someone's: never written over.
    p.file("levels/one-tile_map.json", b"{\"mine\": true}");
    assert_eq!(
        refused(&p, start("tile_map", json!({}))),
        ErrorCode::MutationNotPermitted
    );
    let kept = std::fs::read(p.root().join("levels/one-tile_map.json")).unwrap();
    assert_eq!(kept, b"{\"mine\": true}");
}
