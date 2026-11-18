use crate::clock::Timestamp;
use std::path::PathBuf;
use std::sync::Arc;

use panel_spec::error::ErrorCode;
use panel_spec::slice::{Actor, EditLayer, LayerKind, Mutation, MutationKind, Origin, Region};
use serde_json::json;

use super::*;
use crate::backend::{FsItems, MemoryItems, WriteToken};
use crate::fixture_tests::{
    agent, as_json, character, create, env, fields, kinds, memory, project, version,
};
use crate::item::{Derivation, ItemKey};
use crate::kind::{KindDef, KindId};
use crate::log::{Entry, LandingUndo, LogQuery, Prior};
use crate::registry::Evidence;
use crate::testing::Seed;

fn key(text: &str) -> ItemKey {
    ItemKey::parse(text).unwrap()
}

fn code(refusal: &Refusal) -> ErrorCode {
    refusal.code()
}

fn set(item: &str, path: &str, value: serde_json::Value) -> Mutation {
    Mutation::SetField {
        item: item.to_owned(),
        path: path.to_owned(),
        value,
    }
}

#[test]
fn a_created_item_is_versioned_logged_and_announced() {
    let p = project();
    let heard = p.store.subscribe();
    let applied = character(&p.store, "mira", "Mira");
    assert_eq!(applied.created.as_deref(), Some("character/mira"));
    assert_eq!(applied.versions["character/mira"], 1);
    assert_eq!(applied.kinds, ["character"]);
    let changed = heard.try_recv().unwrap();
    assert_eq!(changed.keys, ["character/mira"]);
    assert_eq!(changed.seq, applied.seq);
    let record = p
        .store
        .backend()
        .load_item(&key("character/mira"))
        .unwrap()
        .unwrap();
    let made = record.provenance.unwrap();
    assert_eq!(made.created_by, Some(Actor::User));
    assert_eq!(made.agent, None);
    let file = p.root().join(".polywright/items/character/mira.yaml");
    assert!(
        std::fs::read_to_string(file)
            .unwrap()
            .contains("version: 1")
    );
    let entries = p.store.log().entries().unwrap();
    assert_eq!(entries.len(), 1);
    let Entry::Mutation(entry) = &entries[0] else {
        panic!("{entries:?}");
    };
    assert_eq!(
        entry.inverse,
        [Prior::Item {
            key: "character/mira".to_owned(),
            record: None
        }]
    );
    assert!(format!("{:?}", p.store).contains("Store"));
    assert_eq!(p.store.root(), Some(p.root().to_path_buf()));
}

#[test]
fn a_create_names_its_item_after_its_name_when_it_can() {
    let store = memory();
    let named = store
        .apply(env(Mutation::CreateItem {
            kind: "shot".into(),
            id: None,
            fields: fields(json!({"title": "The Opening, Take 2!"})),
        }))
        .unwrap();
    assert_eq!(named.created.as_deref(), Some("shot/the-opening-take-2"));
    let again = store
        .apply(
            env(Mutation::CreateItem {
                kind: "shot".into(),
                id: None,
                fields: fields(json!({"title": "The Opening, Take 2!"})),
            })
            .on_duplicate(OnDuplicate::CreateAnyway),
        )
        .unwrap();
    assert!(again.created.unwrap().starts_with("shot/item_"));
    let nameless = store
        .apply(env(Mutation::CreateItem {
            kind: "shot".into(),
            id: None,
            fields: fields(json!({"title": "!!!"})),
        }))
        .unwrap();
    assert!(nameless.created.unwrap().starts_with("shot/item_"));
    assert_eq!(ops::items::slug("  A--b  c "), "a-b-c");
    assert_eq!(ops::items::slug(&"x".repeat(60)).len(), 48);
}

#[test]
fn a_create_that_breaks_its_kind_is_refused_with_why() {
    let store = memory();
    let unknown = create(&store, "charactr", "a", json!({})).unwrap_err();
    assert_eq!(code(&unknown), ErrorCode::SchemaViolation);
    assert!(
        unknown
            .panel_error()
            .suggestions
            .contains(&"character".to_owned())
    );
    let bad_id = create(&store, "character", "a/b", json!({})).unwrap_err();
    assert_eq!(code(&bad_id), ErrorCode::SchemaViolation);
    // The person is told what wasn't saved and what to do, by the
    // field's name on its form, with the kind's terms kept behind.
    let bad_field = create(
        &store,
        "character",
        "a",
        json!({"age": "old", "name": "Ann"}),
    )
    .unwrap_err()
    .panel_error();
    assert_eq!(
        bad_field.message,
        "Ann wasn't saved. Age (years): This needs to be a whole number."
    );
    assert_eq!(
        bad_field.actual.as_deref(),
        Some("its field at \"/age\" a string \"old\" is not of type integer")
    );
    // An item with no name is called by its key.
    let nameless = create(&store, "character", "b", json!({"age": "old"}))
        .unwrap_err()
        .panel_error();
    assert!(nameless.message.starts_with("character/b wasn't saved. "));
    // An agent is told by the kind's own terms, which it fixes a value by.
    let mut by_agent = env(Mutation::CreateItem {
        kind: "character".into(),
        id: Some("c".into()),
        fields: fields(json!({"age": "old"})),
    });
    by_agent.actor = crate::fixture_tests::agent("run");
    let told = store.apply(by_agent).unwrap_err().to_string();
    assert!(
        told.contains("character/c doesn't fit its kind: its field at \"/age\""),
        "{told}"
    );
    let locked = create(&store, "sealed", "a", json!({})).unwrap_err();
    assert_eq!(code(&locked), ErrorCode::MutationNotPermitted);
}

#[test]
fn an_exact_duplicate_is_refused_and_names_the_existing_item() {
    let store = memory();
    character(&store, "mira", "Mira");
    let same_key = create(&store, "character", "mira", json!({"name": "Other"})).unwrap_err();
    let Refusal::PossibleDuplicate { candidates } = &same_key else {
        panic!("{same_key:?}");
    };
    assert_eq!(candidates[0].evidence, [Evidence::Key]);
    let reused = store
        .apply(
            env(Mutation::CreateItem {
                kind: "character".into(),
                id: Some("mira".into()),
                fields: fields(json!({})),
            })
            .on_duplicate(OnDuplicate::Reuse),
        )
        .unwrap();
    assert_eq!(
        (reused.reused.as_deref(), reused.seq),
        (Some("character/mira"), None)
    );
    // Same identity under another id.
    let twin = create(&store, "character", "mira-2", json!({"name": "Mira"})).unwrap_err();
    assert_eq!(code(&twin), ErrorCode::PossibleDuplicate);
    let Refusal::PossibleDuplicate { candidates } = &twin else {
        panic!("{twin:?}");
    };
    assert_eq!(candidates[0].existing, "character/mira");
    assert!(candidates[0].exact);
    assert!(matches!(
        candidates[0].evidence[0],
        Evidence::Identity { .. }
    ));
    assert!(
        twin.panel_error()
            .suggestions
            .contains(&"character/mira".to_owned())
    );
}

#[test]
fn a_duplicate_can_be_reused_linked_or_created_anyway() {
    let store = memory();
    character(&store, "mira", "Mira");
    let attempt = |choice: OnDuplicate, id: &str| {
        store.apply(
            env(Mutation::CreateItem {
                kind: "character".into(),
                id: Some(id.into()),
                fields: fields(json!({"name": "Mira"})),
            })
            .on_duplicate(choice),
        )
    };
    let reused = attempt(OnDuplicate::Reuse, "m2").unwrap();
    assert_eq!(reused.reused.as_deref(), Some("character/mira"));
    let linked = attempt(
        OnDuplicate::Link {
            rel: Relation::VariantOf,
        },
        "m3",
    )
    .unwrap();
    assert_eq!(linked.created.as_deref(), Some("character/m3"));
    let m3 = store
        .backend()
        .load_item(&key("character/m3"))
        .unwrap()
        .unwrap();
    assert_eq!(m3.refs[0].name, "variant_of");
    assert_eq!(m3.refs[0].key(), key("character/mira"));
    let anyway = attempt(OnDuplicate::CreateAnyway, "m4").unwrap();
    assert!(anyway.created.is_some());
    let m4 = store
        .backend()
        .load_item(&key("character/m4"))
        .unwrap()
        .unwrap();
    let overrode = m4.provenance.unwrap().overrode;
    assert!(overrode.contains(&key("character/mira")), "{overrode:?}");
    let names: Vec<&str> = Relation::ALL.iter().map(|r| r.name()).collect();
    assert_eq!(names, ["variant_of", "derived_from", "related_to"]);
    // Reusing a candidate that went away between finding and reading
    // writes nothing.
    let gone = reuse_gone(&store);
    assert_eq!(gone.seq, None);
}

/// Reuse a candidate the backend no longer has: a store whose
/// `load_item` forgets `character/mira` once listed.
fn reuse_gone(_store: &Store) -> Applied {
    struct Forgetful(MemoryItems);
    impl ItemStore for Forgetful {
        fn load_kinds(&self) -> Result<Vec<KindDef>, StoreError> {
            self.0.load_kinds()
        }
        fn write_kind(&self, kind: &KindDef, token: WriteToken) -> Result<(), StoreError> {
            self.0.write_kind(kind, token)
        }
        fn delete_kind(&self, id: &KindId, token: WriteToken) -> Result<(), StoreError> {
            self.0.delete_kind(id, token)
        }
        fn load_item(&self, key: &ItemKey) -> Result<Option<crate::item::ItemRecord>, StoreError> {
            match key.id.0.as_str() {
                "mira" => Ok(None),
                _ => self.0.load_item(key),
            }
        }
        fn load_items(&self, kind: &KindId) -> Result<Vec<crate::item::ItemRecord>, StoreError> {
            self.0.load_items(kind)
        }
        fn load_all_items(&self) -> Result<Vec<crate::item::ItemRecord>, StoreError> {
            self.0.load_all_items()
        }
        fn write_item(
            &self,
            item: &crate::item::ItemRecord,
            token: WriteToken,
        ) -> Result<(), StoreError> {
            self.0.write_item(item, token)
        }
        fn delete_item(&self, key: &ItemKey, token: WriteToken) -> Result<(), StoreError> {
            self.0.delete_item(key, token)
        }
        fn put_blob(
            &self,
            sha256: &str,
            bytes: &[u8],
        ) -> Result<panel_spec::path::ProjectPath, StoreError> {
            self.0.put_blob(sha256, bytes)
        }
        fn load_blob(&self, sha256: &str) -> Result<Option<Vec<u8>>, StoreError> {
            self.0.load_blob(sha256)
        }
        fn load_mime_rows(&self) -> Result<toml::Table, StoreError> {
            self.0.load_mime_rows()
        }
        fn save_mime_rows(&self, rows: &toml::Table) -> Result<(), StoreError> {
            self.0.save_mime_rows(rows)
        }
    }
    let items = MemoryItems::default();
    for kind in kinds() {
        items.save_kind(&kind).unwrap();
    }
    let mut mira = crate::item::ItemRecord::new(
        KindId::new("character").unwrap(),
        crate::ids::ItemId("mira".into()),
    );
    mira.fields = fields(json!({"name": "Mira"}));
    items.save_item(&mira).unwrap();
    let forgetful = Forgetful(items);
    apply(
        &forgetful,
        env(Mutation::CreateItem {
            kind: "character".into(),
            id: Some("m9".into()),
            fields: fields(json!({"name": "Mira"})),
        })
        .on_duplicate(OnDuplicate::Reuse),
    )
    .unwrap()
}

#[test]
fn a_run_may_change_only_what_its_scope_reaches() {
    let store = memory();
    character(&store, "mira", "Mira");
    let scope = RunScope {
        create_kinds: ["shot".to_owned()].into(),
        mutate_items: ["character/mira".to_owned()].into(),
        mutate_kinds: ["note".to_owned()].into(),
    };
    let by_agent = |mutation: Mutation| {
        Envelope::new(mutation, agent("r1"), Origin::Run { id: "r1".into() }).scope(scope.clone())
    };
    let no_characters = store
        .apply(by_agent(Mutation::CreateItem {
            kind: "character".into(),
            id: Some("tomas".into()),
            fields: fields(json!({"name": "Tomas"})),
        }))
        .unwrap_err();
    assert_eq!(code(&no_characters), ErrorCode::OutOfScope);
    store
        .apply(by_agent(Mutation::CreateItem {
            kind: "shot".into(),
            id: Some("s1".into()),
            fields: fields(json!({"title": "One"})),
        }))
        .unwrap();
    // Its own creation, the item it was given, and a kind it may change.
    store
        .apply(by_agent(set("shot/s1", "/title", json!("Two"))))
        .unwrap();
    store
        .apply(by_agent(set("character/mira", "/role", json!("lead"))))
        .unwrap();
    character(&store, "tomas", "Tomas");
    let other = store
        .apply(by_agent(set("character/tomas", "/role", json!("x"))))
        .unwrap_err();
    assert_eq!(code(&other), ErrorCode::OutOfScope);
    create(&store, "note", "n1", json!({"title": "n"})).unwrap();
    store
        .apply(by_agent(set("note/n1", "/title", json!("m"))))
        .unwrap();
    // Another run's agent made shot/s1 for itself; this one may not.
    let stranger = Envelope::new(
        set("shot/s1", "/title", json!("x")),
        agent("r2"),
        Origin::Run { id: "r2".into() },
    )
    .scope(RunScope::default());
    assert_eq!(
        code(&store.apply(stranger).unwrap_err()),
        ErrorCode::OutOfScope
    );
    // Registering kinds: a new one it may create, one it may change.
    let register = |kind: &str| {
        by_agent(Mutation::RegisterType {
            kind: kind.into(),
            definition: json!({"name": "X"}),
        })
    };
    let refused = store.apply(register("prop")).unwrap_err();
    assert_eq!(code(&refused), ErrorCode::OutOfScope);
    let mut wider = scope.clone();
    wider.create_kinds.insert("prop".into());
    let mut env = register("prop");
    env.scope = Some(wider);
    store.apply(env).unwrap();
    store.apply(register("note")).unwrap();
}

#[test]
fn a_change_to_an_item_that_moved_on_is_held() {
    let store = memory();
    character(&store, "mira", "Mira");
    store
        .apply(env(set("character/mira", "/role", json!("lead"))).base(1))
        .unwrap();
    let held = store
        .apply(env(set("character/mira", "/role", json!("extra"))).base(1))
        .unwrap_err();
    assert_eq!(
        held,
        Refusal::Held {
            item: "character/mira".into(),
            base: 1,
            current: 2
        }
    );
    assert_eq!(code(&held), ErrorCode::StaleWorkingCopy);
    assert!(held.panel_error().message.contains("held"));
}

#[test]
fn fields_are_set_by_pointer_or_whole() {
    let store = memory();
    character(&store, "mira", "Mira");
    store
        .apply(env(set("character/mira", "/age", json!(30))))
        .unwrap();
    store
        .apply(env(set(
            "character/mira",
            "",
            json!({"name": "Mira", "town": "Harbor"}),
        )))
        .unwrap();
    let mira = store
        .backend()
        .load_item(&key("character/mira"))
        .unwrap()
        .unwrap();
    assert_eq!(
        mira.fields,
        fields(json!({"name": "Mira", "town": "Harbor"}))
    );
    assert_eq!(mira.version, 3);
    let not_object = store
        .apply(env(set("character/mira", "", json!(3))))
        .unwrap_err();
    assert_eq!(code(&not_object), ErrorCode::SchemaViolation);
    let bad_pointer = store
        .apply(env(set("character/mira", "age", json!(3))))
        .unwrap_err();
    assert_eq!(code(&bad_pointer), ErrorCode::SchemaViolation);
    let wrong_type = store
        .apply(env(set("character/mira", "/age", json!("x"))))
        .unwrap_err();
    assert_eq!(code(&wrong_type), ErrorCode::SchemaViolation);
    let missing = store
        .apply(env(set("character/mirra", "/age", json!(1))))
        .unwrap_err();
    assert_eq!(code(&missing), ErrorCode::BindingUnresolvable);
    assert!(
        missing
            .panel_error()
            .suggestions
            .contains(&"character/mira".to_owned())
    );
    let unparsed = store.apply(env(set("nope", "/age", json!(1)))).unwrap_err();
    assert_eq!(code(&unparsed), ErrorCode::BindingUnresolvable);
}

#[test]
fn edit_policies_hold_derived_referenced_and_locked_items() {
    let store = memory();
    let backend = store.backend();
    let mut sealed = crate::item::ItemRecord::new(
        KindId::new("sealed").unwrap(),
        crate::ids::ItemId("s".into()),
    );
    sealed.fields = fields(json!({"name": "s"}));
    backend.save_item(&sealed).unwrap();
    let locked = store
        .apply(env(set("sealed/s", "/name", json!("t"))))
        .unwrap_err();
    assert_eq!(code(&locked), ErrorCode::MutationNotPermitted);
    assert!(locked.to_string().contains("locked"), "{locked}");
    store
        .apply(env(Mutation::Annotate {
            item: "sealed/s".into(),
            note: "fine".into(),
            region: None,
        }))
        .unwrap();
    let digest = crate::item::ItemRecord::new(
        KindId::new("digest").unwrap(),
        crate::ids::ItemId("d".into()),
    );
    backend.save_item(&digest).unwrap();
    let derived = store
        .apply(env(set("digest/d", "/text", json!("t"))))
        .unwrap_err();
    assert_eq!(code(&derived), ErrorCode::MutationNotPermitted);
    let refresh = Envelope::new(
        set("digest/d", "/text", json!("t")),
        Actor::System,
        Origin::System,
    );
    store.apply(refresh).unwrap();
    // An authored kind's item that a transform computed is derived too.
    character(&store, "mira", "Mira");
    let mut mira = backend.load_item(&key("character/mira")).unwrap().unwrap();
    mira.derivation = Some(Derivation {
        transform: "tf.x".into(),
        inputs: vec![],
        config: Default::default(),
    });
    backend.save_item(&mira).unwrap();
    let computed = store
        .apply(env(set("character/mira", "/age", json!(1))))
        .unwrap_err();
    assert!(computed.to_string().contains("derived"), "{computed}");
}

#[test]
fn an_asset_slot_is_pointed_at_a_file_it_takes() {
    let p = project();
    character(&p.store, "mira", "Mira");
    let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0];
    p.file("art/mira.png", &png);
    p.file("notes.txt", b"words");
    let asset = |slot: &str, path: &str| {
        p.store.apply(env(Mutation::SetAsset {
            item: "character/mira".into(),
            slot: slot.into(),
            path: path.into(),
        }))
    };
    asset("sheet", "art/mira.png").unwrap();
    asset("sheet", "art/mira.png").unwrap();
    let mira = p
        .store
        .backend()
        .load_item(&key("character/mira"))
        .unwrap()
        .unwrap();
    assert_eq!(mira.parts.len(), 1);
    assert_eq!(mira.parts[0].blob.mime_type.as_str(), "image/png");
    assert_eq!(
        code(&asset("sheet", "notes.txt").unwrap_err()),
        ErrorCode::SchemaViolation
    );
    assert_eq!(
        code(&asset("sheet", "gone.png").unwrap_err()),
        ErrorCode::AssetUnavailable
    );
    assert_eq!(
        code(&asset("sheet", "../x.png").unwrap_err()),
        ErrorCode::AssetUnavailable
    );
    let slot = asset("sheeet", "art/mira.png").unwrap_err();
    assert!(slot.panel_error().suggestions.contains(&"sheet".to_owned()));
    // A file that breaks the part's contract is refused with the check's
    // findings: a values file holds only the item's fields.
    p.file("data/mira.json", br#"{"name": "Mira", "extra": 1}"#);
    let refused = asset(crate::bound::VALUES_SLOT, "data/mira.json").unwrap_err();
    let error = refused.panel_error();
    assert_eq!(error.code, ErrorCode::SchemaViolation);
    assert!(
        error
            .message
            .starts_with("data/mira.json breaks the contract of character/mira's values:\n"),
        "{}",
        error.message
    );
    assert_eq!(error.actual.as_deref(), Some("\"extra\""));
    assert_eq!(
        error.suggestions,
        ["keep only the item's fields in its values file"]
    );
    p.file("data/mira.json", br#"{"name": "Mira"}"#);
    asset(crate::bound::VALUES_SLOT, "data/mira.json").unwrap();
    // A map's cells are held to the tile set the level links to.
    let items = crate::backend::FsItems::new(p.root());
    for text in [
        "id: tileset\nname: Tile set\nparts:\n  - { name: tiles, accepts: [\"image/*\"], contract: tile_sheet@1, spec: { tile_size: 16 } }\n",
        "id: level\nname: Level\nparts:\n  - { name: map, accepts: [application/json], contract: tile_map@1, spec: { width: 2, height: 1, tileset: tileset } }\nrefs:\n  - { name: tileset, kind: tileset }\n",
    ] {
        let kind: crate::kind::KindDef = panel_spec::yaml::from_yaml(text).unwrap();
        items.save_kind(&kind).unwrap();
    }
    create(
        &p.store,
        "tileset",
        "meadow",
        json!({"tiles": [{"name": "grass", "shape": "fill"}]}),
    )
    .unwrap();
    create(&p.store, "level", "one", json!({})).unwrap();
    p.store
        .apply(env(Mutation::AddLink {
            from: "level/one".into(),
            link: "tileset".into(),
            to: "tileset/meadow".into(),
        }))
        .unwrap();
    p.file(
        "levels/one.json",
        br#"{"width":2,"height":1,"tileset":"meadow","grid":[["grass","lava"]],"entities":[]}"#,
    );
    let map = |path: &str| {
        p.store.apply(env(Mutation::SetAsset {
            item: "level/one".into(),
            slot: "map".into(),
            path: path.into(),
        }))
    };
    let error = map("levels/one.json").unwrap_err().panel_error();
    assert_eq!(error.actual.as_deref(), Some("\"lava\""));
    p.file(
        "levels/one.json",
        br#"{"width":2,"height":1,"tileset":"meadow","grid":[["grass",null]],"entities":[]}"#,
    );
    map("levels/one.json").unwrap();
    // In memory there are no files: what it points at reads as empty.
    let store = memory();
    character(&store, "mira", "Mira");
    store
        .apply(env(Mutation::SetAsset {
            item: "character/mira".into(),
            slot: "extras".into(),
            path: "a.bin".into(),
        }))
        .unwrap();
}

#[test]
fn links_are_added_once_replaced_when_single_and_removed() {
    let store = memory();
    character(&store, "mira", "Mira");
    character(&store, "tomas", "Tomas");
    character(&store, "ana", "Ana");
    let link = |name: &str, to: &str| {
        store.apply(env(Mutation::AddLink {
            from: "character/mira".into(),
            link: name.into(),
            to: to.into(),
        }))
    };
    link("friends", "character/tomas").unwrap();
    assert_eq!(link("friends", "character/tomas").unwrap().seq, None);
    link("rival", "character/tomas").unwrap();
    link("rival", "character/ana").unwrap();
    link("related_to", "character/ana").unwrap();
    let mira = store
        .backend()
        .load_item(&key("character/mira"))
        .unwrap()
        .unwrap();
    let rivals: Vec<String> = mira
        .refs
        .iter()
        .filter(|r| r.name == "rival")
        .map(|r| r.key().to_string())
        .collect();
    assert_eq!(rivals, ["character/ana"]);
    let unknown = link("frends", "character/ana").unwrap_err();
    assert!(
        unknown
            .panel_error()
            .suggestions
            .contains(&"friends".to_owned())
    );
    assert_eq!(
        code(&link("friends", "character/zed").unwrap_err()),
        ErrorCode::BindingUnresolvable
    );
    let unlink = |to: &str| {
        store.apply(env(Mutation::RemoveLink {
            from: "character/mira".into(),
            link: "friends".into(),
            to: to.into(),
        }))
    };
    assert!(unlink("character/tomas").unwrap().seq.is_some());
    assert_eq!(unlink("character/tomas").unwrap().seq, None);
    assert_eq!(
        code(&unlink("bad").unwrap_err()),
        ErrorCode::BindingUnresolvable
    );
}

#[test]
fn notes_marks_and_deletes_are_applied() {
    let store = memory();
    character(&store, "mira", "Mira");
    character(&store, "mira2", "Mirra");
    let region = Region::Rect {
        x: 0.0,
        y: 0.0,
        w: 1.0,
        h: 1.0,
    };
    store
        .apply(Envelope::new(
            Mutation::Annotate {
                item: "character/mira".into(),
                note: "check".into(),
                region: Some(region.clone()),
            },
            agent("r"),
            Origin::Run { id: "r".into() },
        ))
        .unwrap();
    let mira = store
        .backend()
        .load_item(&key("character/mira"))
        .unwrap()
        .unwrap();
    assert_eq!(mira.annotations[0].region, Some(region));
    assert_eq!(mira.annotations[0].by, agent("r"));
    let mark = |item: &str, of: &str| {
        store.apply(env(Mutation::MarkDuplicate {
            item: item.into(),
            of: of.into(),
        }))
    };
    mark("character/mira2", "character/mira").unwrap();
    let dup = store
        .backend()
        .load_item(&key("character/mira2"))
        .unwrap()
        .unwrap();
    assert_eq!(
        dup.provenance.unwrap().duplicate_of,
        Some(key("character/mira"))
    );
    assert_eq!(
        code(&mark("character/mira", "character/mira").unwrap_err()),
        ErrorCode::SchemaViolation
    );
    store
        .apply(env(Mutation::DeleteItem {
            item: "character/mira2".into(),
        }))
        .unwrap();
    assert_eq!(
        store.backend().load_item(&key("character/mira2")).unwrap(),
        None
    );
}

#[test]
fn working_copy_changes_need_the_item() {
    let store = memory();
    let layer = EditLayer {
        id: "l".into(),
        kind: LayerKind::Strokes,
        payload: json!(null),
        visible: true,
    };
    let item = || "character/mira".to_owned();
    let slot = || "sheet".to_owned();
    for mutation in [
        Mutation::AddEditLayer {
            item: item(),
            slot: slot(),
            layer,
        },
        Mutation::UpdateLayer {
            item: item(),
            slot: slot(),
            layer: "l".into(),
            payload: json!(1),
        },
        Mutation::RemoveLayer {
            item: item(),
            slot: slot(),
            layer: "l".into(),
        },
        Mutation::SetLayerVisibility {
            item: item(),
            slot: slot(),
            layer: "l".into(),
            visible: false,
        },
        Mutation::CommitAsset {
            item: item(),
            slot: slot(),
        },
        Mutation::DiscardWorkingCopy {
            item: item(),
            slot: slot(),
        },
    ] {
        let refused = store.apply(env(mutation)).unwrap_err();
        assert_eq!(code(&refused), ErrorCode::BindingUnresolvable);
    }
}

#[test]
fn kinds_register_alone_or_together_and_bad_ones_are_refused() {
    let store = memory();
    let register = |kind: &str, definition: serde_json::Value| {
        store.apply(env(Mutation::RegisterType {
            kind: kind.into(),
            definition,
        }))
    };
    let applied = register("prop", json!({"name": "Prop"})).unwrap();
    assert_eq!(applied.kinds, ["prop"]);
    register(
        "prop",
        json!({"id": "prop", "name": "Prop", "description": "d"}),
    )
    .unwrap();
    for (kind, definition) in [
        ("prop", json!(3)),
        ("prop", json!({"name": 3})),
        ("prop", json!({"id": "other", "name": "P"})),
        (
            "prop",
            json!({"name": "P", "fields": {"type": "object", "properties": {"kind": {"type": "string"}}}}),
        ),
        ("file", json!({"name": "File again"})),
        (
            "prop",
            json!({"name": "P", "refs": [{"name": "x", "kind": "nothing"}]}),
        ),
    ] {
        let refused = register(kind, definition).unwrap_err();
        assert_eq!(code(&refused), ErrorCode::SchemaViolation, "{refused}");
    }
    // Kinds that link to each other register together.
    let pair: Vec<KindDef> = [
        json!({"id": "door", "name": "Door", "refs": [{"name": "key", "kind": "key"}]}),
        json!({"id": "key", "name": "Key", "refs": [{"name": "opens", "kind": "door"}]}),
    ]
    .into_iter()
    .map(|v| serde_json::from_value(v).unwrap())
    .collect();
    let alone = store.register_kinds(vec![pair[0].clone()], Actor::System, Origin::System);
    assert!(alone.is_err());
    let both = store
        .register_kinds(pair.clone(), Actor::System, Origin::System)
        .unwrap();
    assert_eq!(both.kinds, ["door", "key"]);
    let Some(Entry::Mutation(entry)) = store.log().get(both.seq.unwrap()).unwrap() else {
        panic!();
    };
    assert_eq!(entry.effects.len(), 2);
    let nothing = store
        .register_kinds(vec![], Actor::System, Origin::System)
        .unwrap();
    assert_eq!(nothing.seq, None);
    let scoped = Envelope::new(
        Mutation::RegisterType {
            kind: "prop".into(),
            definition: json!({"name": "P"}),
        },
        agent("r"),
        Origin::Run { id: "r".into() },
    )
    .scope(RunScope {
        create_kinds: ["prop".to_owned()].into(),
        ..RunScope::default()
    });
    // `prop` exists now: creating it is not changing it.
    assert_eq!(
        code(&store.apply(scoped).unwrap_err()),
        ErrorCode::OutOfScope
    );
}

#[test]
fn a_merge_points_links_at_the_survivor_and_leaves_a_tombstone() {
    let p = project();
    let store = &p.store;
    create(
        store,
        "character",
        "mira",
        json!({"name": "Mira", "role": "lead"}),
    )
    .unwrap();
    store
        .apply(
            env(Mutation::CreateItem {
                kind: "character".into(),
                id: Some("mira-dup".into()),
                fields: fields(json!({"name": "Mira V", "role": "hero", "age": 30})),
            })
            .on_duplicate(OnDuplicate::CreateAnyway),
        )
        .unwrap();
    character(store, "tomas", "Tomas");
    character(store, "ana", "Ana");
    p.file("a.png", &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    p.file("b.txt", b"b");
    p.file("c.txt", b"c");
    let link = |from: &str, name: &str, to: &str| {
        store
            .apply(env(Mutation::AddLink {
                from: from.into(),
                link: name.into(),
                to: to.into(),
            }))
            .unwrap();
    };
    let asset = |item: &str, slot: &str, path: &str| {
        store
            .apply(env(Mutation::SetAsset {
                item: item.into(),
                slot: slot.into(),
                path: path.into(),
            }))
            .unwrap();
    };
    asset("character/mira-dup", "sheet", "a.png");
    asset("character/mira-dup", "extras", "b.txt");
    asset("character/mira", "extras", "c.txt");
    link("character/tomas", "friends", "character/mira-dup");
    link("character/tomas", "friends", "character/mira");
    link("character/mira-dup", "friends", "character/ana");
    link("character/mira-dup", "friends", "character/mira");
    link("character/mira-dup", "rival", "character/ana");
    link("character/mira", "rival", "character/tomas");
    store
        .apply(env(Mutation::Annotate {
            item: "character/mira-dup".into(),
            note: "same person".into(),
            region: None,
        }))
        .unwrap();
    let merged = store
        .apply(env(Mutation::MergeItems {
            survivor: "character/mira".into(),
            duplicate: "character/mira-dup".into(),
        }))
        .unwrap();
    let conflicts: Vec<&str> = merged.conflicts.iter().map(|c| c.field.as_str()).collect();
    assert_eq!(conflicts, ["name", "role"]);
    assert_eq!(merged.conflicts[1].survivor, json!("lead"));
    let mira = store
        .backend()
        .load_item(&key("character/mira"))
        .unwrap()
        .unwrap();
    assert_eq!(mira.fields["age"], json!(30));
    assert_eq!(mira.fields["role"], json!("lead"));
    let slots: Vec<&str> = mira.parts.iter().map(|p| p.slot.as_str()).collect();
    assert_eq!(slots, ["extras", "sheet", "extras"]);
    let refs: Vec<String> = mira
        .refs
        .iter()
        .map(|r| format!("{}:{}", r.name, r.key()))
        .collect();
    assert_eq!(refs, ["rival:character/tomas", "friends:character/ana"]);
    assert_eq!(mira.annotations.len(), 1);
    let dup = store
        .backend()
        .load_item(&key("character/mira-dup"))
        .unwrap()
        .unwrap();
    assert_eq!(dup.tombstone, Some(key("character/mira")));
    let tomas = store
        .backend()
        .load_item(&key("character/tomas"))
        .unwrap()
        .unwrap();
    let friends: Vec<String> = tomas.refs.iter().map(|r| r.key().to_string()).collect();
    assert_eq!(friends, ["character/mira"]);
    assert_eq!(merged.keys.len(), 3);
    // A tombstone takes no more changes; it points at its survivor.
    let refused = store
        .apply(env(set("character/mira-dup", "/age", json!(1))))
        .unwrap_err();
    assert_eq!(refused.panel_error().suggestions, ["character/mira"]);
    // Undoing the merge puts all three back.
    store.undo(merged.seq.unwrap(), Actor::User, false).unwrap();
    let back = store
        .backend()
        .load_item(&key("character/mira-dup"))
        .unwrap()
        .unwrap();
    assert_eq!(back.tombstone, None);
    let tomas = store
        .backend()
        .load_item(&key("character/tomas"))
        .unwrap()
        .unwrap();
    assert_eq!(tomas.refs.len(), 2);
}

#[test]
fn only_two_items_of_one_kind_merge() {
    let store = memory();
    character(&store, "mira", "Mira");
    create(&store, "shot", "s1", json!({"title": "s"})).unwrap();
    let merge = |survivor: &str, duplicate: &str| {
        store.apply(env(Mutation::MergeItems {
            survivor: survivor.into(),
            duplicate: duplicate.into(),
        }))
    };
    assert_eq!(
        code(&merge("character/mira", "shot/s1").unwrap_err()),
        ErrorCode::SchemaViolation
    );
    assert_eq!(
        code(&merge("character/mira", "character/mira").unwrap_err()),
        ErrorCode::SchemaViolation
    );
    assert_eq!(
        code(&merge("character/mira", "character/zed").unwrap_err()),
        ErrorCode::BindingUnresolvable
    );
}

/// Merge `duplicate` into `survivor` in `store`.
fn merge_into(store: &Store, survivor: &str, duplicate: &str) -> Applied {
    store
        .apply(env(Mutation::MergeItems {
            survivor: survivor.into(),
            duplicate: duplicate.into(),
        }))
        .unwrap()
}

/// Link `from` to `to` by `link` in `store`.
fn link_to(store: &Store, from: &str, link: &str, to: &str) -> Result<Applied, Refusal> {
    store.apply(env(Mutation::AddLink {
        from: from.into(),
        link: link.into(),
        to: to.into(),
    }))
}

/// `key`'s record in `store`.
fn load(store: &Store, text: &str) -> crate::item::ItemRecord {
    store.backend().load_item(&key(text)).unwrap().unwrap()
}

#[test]
fn a_survivor_s_own_links_to_its_duplicate_do_not_become_links_to_itself() {
    let store = memory();
    create(&store, "shot", "a", json!({"title": "A"})).unwrap();
    create(&store, "shot", "b", json!({"title": "B"})).unwrap();
    link_to(&store, "shot/a", "related_to", "shot/b").unwrap();
    link_to(&store, "shot/a", "variant_of", "shot/b").unwrap();
    merge_into(&store, "shot/a", "shot/b");
    let a = load(&store, "shot/a");
    assert!(
        a.refs.iter().all(|r| r.key() != key("shot/a")),
        "{:?}",
        a.refs
    );
    assert!(a.refs.is_empty(), "{:?}", a.refs);
}

#[test]
fn tombstones_point_at_the_live_survivor_and_links_reach_it_too() {
    let store = memory();
    for id in ["d", "s", "t", "x"] {
        create(&store, "shot", id, json!({"title": id})).unwrap();
    }
    store
        .apply(env(Mutation::MarkDuplicate {
            item: "shot/x".into(),
            of: "shot/s".into(),
        }))
        .unwrap();
    merge_into(&store, "shot/s", "shot/d");
    merge_into(&store, "shot/t", "shot/s");
    // The first tombstone now names the item that lives.
    assert_eq!(load(&store, "shot/d").tombstone, Some(key("shot/t")));
    assert_eq!(
        load(&store, "shot/x").provenance.unwrap().duplicate_of,
        Some(key("shot/t"))
    );
    // A link to a merged-away item reaches its survivor.
    link_to(&store, "shot/x", "related_to", "shot/d").unwrap();
    let x = load(&store, "shot/x");
    let to: Vec<String> = x.refs.iter().map(|r| r.key().to_string()).collect();
    assert_eq!(to, ["shot/t"]);
    // So does a duplicate mark.
    create(&store, "shot", "y", json!({"title": "y"})).unwrap();
    store
        .apply(env(Mutation::MarkDuplicate {
            item: "shot/y".into(),
            of: "shot/d".into(),
        }))
        .unwrap();
    assert_eq!(
        load(&store, "shot/y").provenance.unwrap().duplicate_of,
        Some(key("shot/t"))
    );
    // And a whole record's links.
    let mut y = load(&store, "shot/y");
    // Two links that reach the same survivor are kept once.
    for id in ["s", "d"] {
        y.refs.push(crate::item::ItemRef {
            name: "related_to".into(),
            kind: KindId::new("shot").unwrap(),
            id: crate::ids::ItemId(id.into()),
        });
    }
    store
        .apply_record(y, Actor::User, Origin::System, None)
        .unwrap();
    let y = load(&store, "shot/y");
    let to: Vec<String> = y.refs.iter().map(|r| r.key().to_string()).collect();
    assert_eq!(to, ["shot/t"]);
    // The survivor's own mark on what it merged with goes.
    store
        .apply(env(Mutation::MarkDuplicate {
            item: "shot/t".into(),
            of: "shot/x".into(),
        }))
        .unwrap();
    merge_into(&store, "shot/t", "shot/x");
    assert_eq!(
        load(&store, "shot/t").provenance.unwrap().duplicate_of,
        None
    );
}

#[test]
fn a_tombstone_tangle_that_loops_is_refused_not_followed_forever() {
    let store = memory();
    create(&store, "shot", "a", json!({"title": "a"})).unwrap();
    create(&store, "shot", "b", json!({"title": "b"})).unwrap();
    create(&store, "shot", "c", json!({"title": "c"})).unwrap();
    // Records edited by hand into a loop: a -> b -> a.
    let mut a = load(&store, "shot/a");
    a.tombstone = Some(key("shot/b"));
    let mut b = load(&store, "shot/b");
    b.tombstone = Some(key("shot/a"));
    store.backend().write_item(&a, WriteToken::new()).unwrap();
    store.backend().write_item(&b, WriteToken::new()).unwrap();
    let refused = link_to(&store, "shot/c", "related_to", "shot/a").unwrap_err();
    assert_eq!(code(&refused), ErrorCode::BindingUnresolvable);
    // Nor is one created over it, or linked from a whole record.
    let over = store.apply(
        env(Mutation::CreateItem {
            kind: "shot".into(),
            id: Some("a".into()),
            fields: fields(json!({"title": "a"})),
        })
        .on_duplicate(OnDuplicate::Reuse),
    );
    assert!(over.is_err());
    let mut c = load(&store, "shot/c");
    c.refs.push(crate::item::ItemRef {
        name: "related_to".into(),
        kind: KindId::new("shot").unwrap(),
        id: crate::ids::ItemId("b".into()),
    });
    assert!(
        store
            .apply_record(c, Actor::User, Origin::System, None)
            .is_err()
    );
    // A tombstone naming an item that is gone leads nowhere.
    let mut c = load(&store, "shot/c");
    c.tombstone = Some(key("shot/zed"));
    store.backend().write_item(&c, WriteToken::new()).unwrap();
    create(&store, "shot", "e", json!({"title": "e"})).unwrap();
    let nowhere = link_to(&store, "shot/e", "related_to", "shot/c").unwrap_err();
    assert_eq!(code(&nowhere), ErrorCode::BindingUnresolvable);
}

#[test]
fn creating_over_a_tombstone_offers_its_survivor() {
    let store = memory();
    create(&store, "shot", "a", json!({"title": "A"})).unwrap();
    create(&store, "shot", "b", json!({"title": "B"})).unwrap();
    merge_into(&store, "shot/b", "shot/a");
    let again = |choice: OnDuplicate| {
        store.apply(
            env(Mutation::CreateItem {
                kind: "shot".into(),
                id: Some("a".into()),
                fields: fields(json!({"title": "A2"})),
            })
            .on_duplicate(choice),
        )
    };
    assert_eq!(
        again(OnDuplicate::Reuse).unwrap().reused.as_deref(),
        Some("shot/b")
    );
    let Refusal::PossibleDuplicate { candidates } = again(OnDuplicate::Ask).unwrap_err() else {
        panic!("not a duplicate refusal");
    };
    assert_eq!(candidates[0].existing, "shot/b");
}

#[test]
fn undo_puts_back_what_a_change_did_unless_it_changed_since() {
    let p = project();
    let store = &p.store;
    let made = character(store, "mira", "Mira");
    let first = store
        .apply(env(set("character/mira", "/role", json!("lead"))))
        .unwrap();
    let second = store
        .apply(env(set("character/mira", "/role", json!("hero"))))
        .unwrap();
    let held = store
        .undo(first.seq.unwrap(), Actor::User, false)
        .unwrap_err();
    assert!(matches!(held, Refusal::Held { .. }), "{held:?}");
    let undone = store.undo(second.seq.unwrap(), Actor::User, false).unwrap();
    assert_eq!(version(store.backend(), "character/mira"), 4);
    let mira = store
        .backend()
        .load_item(&key("character/mira"))
        .unwrap()
        .unwrap();
    assert_eq!(mira.fields["role"], json!("lead"));
    let Some(Entry::Mutation(entry)) = store.log().get(undone.seq.unwrap()).unwrap() else {
        panic!();
    };
    assert_eq!(
        entry.origin,
        Origin::Undo {
            seq: second.seq.unwrap()
        }
    );
    assert_eq!(
        entry.mutation,
        set("character/mira", "/role", json!("lead"))
    );
    // Undoing the undo is a redo.
    store.undo(undone.seq.unwrap(), Actor::User, false).unwrap();
    let mira = store
        .backend()
        .load_item(&key("character/mira"))
        .unwrap()
        .unwrap();
    assert_eq!(mira.fields["role"], json!("hero"));
    // Forced, the first change's undo takes the record back whatever came
    // since.
    store.undo(first.seq.unwrap(), Actor::User, true).unwrap();
    let mira = store
        .backend()
        .load_item(&key("character/mira"))
        .unwrap()
        .unwrap();
    assert_eq!(mira.fields.get("role"), None);
    // Undoing the create removes the item; undoing that makes it again.
    let removed = store.undo(made.seq.unwrap(), Actor::User, true).unwrap();
    assert_eq!(
        store.backend().load_item(&key("character/mira")).unwrap(),
        None
    );
    let Some(Entry::Mutation(entry)) = store.log().get(removed.seq.unwrap()).unwrap() else {
        panic!();
    };
    assert_eq!(
        entry.mutation,
        Mutation::DeleteItem {
            item: "character/mira".into()
        }
    );
    let remade = store
        .undo(removed.seq.unwrap(), Actor::User, false)
        .unwrap();
    let Some(Entry::Mutation(entry)) = store.log().get(remade.seq.unwrap()).unwrap() else {
        panic!();
    };
    assert!(
        matches!(entry.mutation, Mutation::CreateItem { .. }),
        "{:?}",
        entry.mutation
    );
    // An entry the log does not have.
    let missing = store.undo(999, Actor::User, false).unwrap_err();
    assert_eq!(code(&missing), ErrorCode::BindingUnresolvable);
}

#[test]
fn undo_reads_as_the_opposite_change() {
    let p = project();
    let store = &p.store;
    character(store, "mira", "Mira");
    character(store, "tomas", "Tomas");
    p.file("a.png", &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    let undo_of = |applied: Applied| -> Mutation {
        let undone = store
            .undo(applied.seq.unwrap(), Actor::User, false)
            .unwrap();
        match store.log().get(undone.seq.unwrap()).unwrap() {
            Some(Entry::Mutation(entry)) => entry.mutation,
            other => panic!("{other:?}"),
        }
    };
    let linked = store
        .apply(env(Mutation::AddLink {
            from: "character/mira".into(),
            link: "friends".into(),
            to: "character/tomas".into(),
        }))
        .unwrap();
    assert!(matches!(undo_of(linked), Mutation::RemoveLink { .. }));
    store
        .apply(env(Mutation::AddLink {
            from: "character/mira".into(),
            link: "friends".into(),
            to: "character/tomas".into(),
        }))
        .unwrap();
    let unlinked = store
        .apply(env(Mutation::RemoveLink {
            from: "character/mira".into(),
            link: "friends".into(),
            to: "character/tomas".into(),
        }))
        .unwrap();
    assert!(matches!(undo_of(unlinked), Mutation::AddLink { .. }));
    let asset = store
        .apply(env(Mutation::SetAsset {
            item: "character/mira".into(),
            slot: "sheet".into(),
            path: "a.png".into(),
        }))
        .unwrap();
    assert_eq!(
        undo_of(asset),
        Mutation::SetAsset {
            item: "character/mira".into(),
            slot: "sheet".into(),
            path: String::new()
        }
    );
    let noted = store
        .apply(env(Mutation::Annotate {
            item: "character/mira".into(),
            note: "n".into(),
            region: None,
        }))
        .unwrap();
    assert!(matches!(undo_of(noted), Mutation::Annotate { .. }));
    let deleted = store
        .apply(env(Mutation::DeleteItem {
            item: "character/tomas".into(),
        }))
        .unwrap();
    let Mutation::CreateItem { kind, id, .. } = undo_of(deleted) else {
        panic!();
    };
    assert_eq!((kind.as_str(), id.as_deref()), ("character", Some("tomas")));
    let registered = store
        .apply(env(Mutation::RegisterType {
            kind: "prop".into(),
            definition: json!({"name": "P"}),
        }))
        .unwrap();
    assert!(matches!(undo_of(registered), Mutation::RegisterType { .. }));
    assert!(store.catalog().unwrap().get("prop").is_none());
}

#[test]
fn undoing_a_kind_change_is_held_when_it_changed_since_and_never_orphans_items() {
    let p = project();
    let store = &p.store;
    let register = |definition: serde_json::Value| {
        store
            .apply(env(Mutation::RegisterType {
                kind: "prop".into(),
                definition,
            }))
            .unwrap()
    };
    let made = register(json!({"name": "P"}));
    let edited = register(json!({"name": "Prop"}));
    // Undoing the registration would lose the edit: held, unless forced.
    let held = store
        .undo(made.seq.unwrap(), Actor::User, false)
        .unwrap_err();
    assert_eq!(code(&held), ErrorCode::StaleWorkingCopy);
    assert!(held.to_string().contains("prop"), "{held}");
    // Undoing the edit puts the first definition back, as it was kept.
    store.undo(edited.seq.unwrap(), Actor::User, false).unwrap();
    let back = store
        .backend()
        .load_kind_record(&KindId::new("prop").unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(back.name, "P");
    // A kind with items is not removed.
    create(store, "prop", "lamp", json!({})).unwrap();
    let orphaning = store
        .undo(made.seq.unwrap(), Actor::User, false)
        .unwrap_err();
    assert_eq!(code(&orphaning), ErrorCode::MutationNotPermitted);
    assert_eq!(orphaning.panel_error().suggestions, ["prop/lamp"]);
    assert!(store.catalog().unwrap().get("prop").is_some());
    // An entry that made the kind with its items takes both away.
    let both = store
        .log()
        .append(|seq, at| {
            Entry::Mutation(Box::new(crate::log::MutationEntry {
                seq,
                at,
                actor: Actor::User,
                origin: Origin::System,
                mutation: Mutation::DeleteItem {
                    item: "prop/lamp".into(),
                },
                effects: vec![],
                commit: None,
                inverse: vec![
                    Prior::Kind {
                        id: "prop".into(),
                        def: None,
                        after_sha256: None,
                    },
                    Prior::Item {
                        key: "prop/lamp".into(),
                        record: None,
                    },
                ],
                keys: vec!["prop/lamp".into()],
                kinds: vec![],
                after_versions: [("prop/lamp".to_owned(), 1)].into(),
            }))
        })
        .unwrap();
    store.undo(both, Actor::User, false).unwrap();
    assert!(store.catalog().unwrap().get("prop").is_none());
}

#[test]
fn undoing_a_kind_whose_records_cannot_be_read_says_so() {
    let p = project();
    let made = p
        .store
        .apply(env(Mutation::RegisterType {
            kind: "gear".into(),
            definition: json!({"name": "Gear"}),
        }))
        .unwrap()
        .seq
        .unwrap();
    let file = p.root().join(".polywright/kinds/gear.yaml");
    std::fs::write(&file, "{").unwrap();
    assert!(p.store.undo(made, Actor::User, false).is_err());
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert!(p.store.undo(made, Actor::User, false).is_err());
    std::fs::remove_dir(&file).unwrap();
    // Nor can a kind be removed whose items can't be listed.
    let items = p.root().join(".polywright/items/gear");
    std::fs::create_dir_all(items.parent().unwrap()).unwrap();
    std::fs::write(&items, "x").unwrap();
    assert!(p.store.undo(made, Actor::User, true).is_err());
}

#[test]
fn a_landing_whose_log_cannot_be_read_whole_is_not_undone() {
    let p = project();
    let seq = p
        .store
        .record_landing("t", json!(null), Actor::User)
        .unwrap();
    let undoer = Arc::new(Undoer {
        fail: false,
        undone: Default::default(),
    });
    p.store.set_landing_undo(undoer.clone());
    std::fs::create_dir(p.root().join(".polywright/local/log/2000-01.jsonl")).unwrap();
    assert!(p.store.undo(seq, Actor::User, false).is_err());
    assert!(undoer.undone.lock().unwrap().is_empty());
}

/// A landing undo that records what it undid, or fails.
struct Undoer {
    fail: bool,
    undone: std::sync::Mutex<Vec<String>>,
}

impl LandingUndo for Undoer {
    fn undo_landing(&self, task: &str, record: &serde_json::Value) -> Result<(), String> {
        match self.fail {
            true => Err("the lander says no".to_owned()),
            false => {
                self.undone.lock().unwrap().push(format!("{task} {record}"));
                Ok(())
            }
        }
    }
}

#[test]
fn a_landing_is_logged_and_undone_by_the_lander() {
    let store = memory();
    let heard = store.subscribe();
    let seq = store
        .record_landing("task_1", json!({"files": 2}), Actor::User)
        .unwrap();
    assert_eq!(heard.try_recv().unwrap().seq, Some(seq));
    let none = store.undo(seq, Actor::User, false).unwrap_err();
    assert!(matches!(none, Refusal::Failed { .. }));
    store.set_landing_undo(Arc::new(Undoer {
        fail: true,
        undone: Default::default(),
    }));
    assert!(
        store
            .undo(seq, Actor::User, false)
            .unwrap_err()
            .to_string()
            .contains("says no")
    );
    let undoer = Arc::new(Undoer {
        fail: false,
        undone: Default::default(),
    });
    store.set_landing_undo(undoer.clone());
    let undone = store.undo(seq, Actor::User, false).unwrap();
    assert_eq!(*undoer.undone.lock().unwrap(), ["task_1 {\"files\":2}"]);
    let again = store
        .undo(undone.seq.unwrap(), Actor::User, false)
        .unwrap_err();
    assert_eq!(code(&again), ErrorCode::MutationNotPermitted);
    let all = store.log().query(&LogQuery::default()).unwrap();
    assert!(matches!(all[0], Entry::LandingUndone(_)));
}

#[test]
fn a_landing_is_undone_once() {
    let store = memory();
    let seq = store
        .record_landing("task_1", json!(null), Actor::User)
        .unwrap();
    let undoer = Arc::new(Undoer {
        fail: false,
        undone: Default::default(),
    });
    store.set_landing_undo(undoer.clone());
    store.undo(seq, Actor::User, false).unwrap();
    // A second click on Undo is refused, and the Lander is not asked.
    let again = store.undo(seq, Actor::User, true).unwrap_err();
    assert_eq!(code(&again), ErrorCode::MutationNotPermitted);
    assert!(again.to_string().contains("undone already"), "{again}");
    assert_eq!(undoer.undone.lock().unwrap().len(), 1);
    let undone = store.log().query(&LogQuery::default()).unwrap();
    let count = undone
        .iter()
        .filter(|entry| matches!(entry, Entry::LandingUndone(_)))
        .count();
    assert_eq!(count, 1);
}

/// A landing undo that writes to the store, as a Lander refreshing what
/// it put back would, and that tries undoing the landing again meanwhile.
struct Writer {
    store: Store,
    seq: u64,
    nested: std::sync::Mutex<Option<String>>,
}

impl LandingUndo for Writer {
    fn undo_landing(&self, _task: &str, _record: &serde_json::Value) -> Result<(), String> {
        let again = self.store.undo(self.seq, Actor::User, false);
        *self.nested.lock().unwrap() = again.err().map(|refusal| refusal.to_string());
        let made = self.store.apply(env(Mutation::CreateItem {
            kind: "shot".into(),
            id: Some("after".into()),
            fields: fields(json!({})),
        }));
        made.map(|_| ()).map_err(|refusal| refusal.to_string())
    }
}

#[test]
fn a_landing_undo_may_write_to_the_store() {
    let p = project();
    let seq = p
        .store
        .record_landing("task_1", json!(null), Actor::User)
        .unwrap();
    let writer = Arc::new(Writer {
        store: p.store.clone(),
        seq,
        nested: Default::default(),
    });
    p.store.set_landing_undo(writer.clone());
    p.store.undo(seq, Actor::User, false).unwrap();
    // Undone again while the first undo runs, it is refused.
    let nested = writer.nested.lock().unwrap().clone().unwrap();
    assert!(nested.contains("being undone"), "{nested}");
    assert!(
        p.store
            .backend()
            .load_item(&key("shot/after"))
            .unwrap()
            .is_some()
    );
}

#[test]
fn a_whole_record_saves_with_its_changes_logged() {
    let p = project();
    let store = &p.store;
    let mut mira = crate::item::ItemRecord::new(
        KindId::new("character").unwrap(),
        crate::ids::ItemId("mira".into()),
    );
    mira.fields = fields(json!({"name": "Mira"}));
    let made = store
        .apply_record(
            mira.clone(),
            agent("r"),
            Origin::Run { id: "r".into() },
            None,
        )
        .unwrap();
    assert_eq!(made.created.as_deref(), Some("character/mira"));
    let saved = store
        .backend()
        .load_item(&key("character/mira"))
        .unwrap()
        .unwrap();
    assert_eq!(saved.version, 1);
    assert_eq!(
        saved.provenance.as_ref().unwrap().created_by,
        Some(agent("r"))
    );
    let mut changed = saved.clone();
    changed.fields.insert("role".into(), json!("lead"));
    changed.refs.push(crate::item::ItemRef {
        name: "related_to".into(),
        kind: KindId::new("shot").unwrap(),
        id: crate::ids::ItemId("s".into()),
    });
    let updated = store
        .apply_record(changed.clone(), Actor::User, Origin::System, Some(1))
        .unwrap();
    let Some(Entry::Mutation(entry)) = store.log().get(updated.seq.unwrap()).unwrap() else {
        panic!();
    };
    assert_eq!(
        entry.mutation,
        set("character/mira", "/role", json!("lead"))
    );
    assert_eq!(entry.effects.len(), 2);
    let saved = store
        .backend()
        .load_item(&key("character/mira"))
        .unwrap()
        .unwrap();
    assert_eq!(saved.version, 2);
    assert_eq!(
        saved.provenance.as_ref().unwrap().created_by,
        Some(agent("r"))
    );
    let held = store
        .apply_record(changed.clone(), Actor::User, Origin::System, Some(1))
        .unwrap_err();
    assert!(matches!(held, Refusal::Held { current: 2, .. }));
    let gone = store
        .apply_record(
            crate::item::ItemRecord::new(
                KindId::new("shot").unwrap(),
                crate::ids::ItemId("x".into()),
            ),
            Actor::User,
            Origin::System,
            Some(3),
        )
        .unwrap_err();
    assert!(matches!(gone, Refusal::Held { current: 0, .. }));
    // Saved as it is: logged as the fields set whole.
    let same = store
        .apply_record(saved.clone(), Actor::User, Origin::System, None)
        .unwrap();
    let Some(Entry::Mutation(entry)) = store.log().get(same.seq.unwrap()).unwrap() else {
        panic!();
    };
    assert!(matches!(&entry.mutation, Mutation::SetField { path, .. } if path.is_empty()));
    // A link removed and a file added read as such.
    let mut less = saved.clone();
    less.refs.clear();
    p.file("a.png", &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    less.parts.push(crate::item::PartRef::detect(
        "sheet",
        panel_spec::path::ProjectPath::new("a.png").unwrap(),
        vec![],
        &leviath_core::mime::MimeRegistry::builtin(),
    ));
    // What a part's file really is is its own business, not its kind's.
    store
        .apply_record(less, Actor::User, Origin::System, None)
        .unwrap();
    let effects = ops::record::effects(Some(&saved), &{
        let mut r = saved.clone();
        r.refs.clear();
        r.fields.remove("role");
        r
    });
    assert!(
        effects
            .iter()
            .any(|m| matches!(m, Mutation::RemoveLink { .. }))
    );
    assert!(
        effects
            .iter()
            .any(|m| matches!(m, Mutation::SetField { value, .. } if value.is_null()))
    );
    // Locked items take no whole save; a new one is no create.
    let sealed = crate::item::ItemRecord::new(
        KindId::new("sealed").unwrap(),
        crate::ids::ItemId("s".into()),
    );
    assert!(
        store
            .apply_record(sealed.clone(), Actor::User, Origin::System, None)
            .is_err()
    );
    store.backend().save_item(&sealed).unwrap();
    assert!(
        store
            .apply_record(sealed, Actor::User, Origin::System, None)
            .is_err()
    );
}

#[test]
fn a_writer_s_own_stamp_is_kept_unless_older() {
    let store = memory();
    let mut mira = crate::item::ItemRecord::new(
        KindId::new("character").unwrap(),
        crate::ids::ItemId("mira".into()),
    );
    let then = Timestamp::from_unix(1_700_000_000, 0).unwrap();
    mira.updated = Some(then);
    store
        .apply_record(mira.clone(), Actor::User, Origin::System, None)
        .unwrap();
    let saved = store.backend().load_item(&mira.key()).unwrap().unwrap();
    assert_eq!(saved.updated, Some(then));
    mira.updated = Some(then - crate::clock::Duration::days(1));
    store
        .apply_record(mira, Actor::User, Origin::System, None)
        .unwrap();
    let saved = store.backend().load_item(&saved.key()).unwrap().unwrap();
    assert!(saved.updated.unwrap() > then);
}

#[test]
fn the_free_functions_write_through_the_same_checks() {
    let p = project();
    let backend = FsItems::new(p.root());
    let heard = p.store.subscribe();
    apply(
        &backend,
        env(Mutation::CreateItem {
            kind: "character".into(),
            id: Some("mira".into()),
            fields: fields(json!({"name": "Mira"})),
        }),
    )
    .unwrap();
    assert_eq!(heard.try_recv().unwrap().keys, ["character/mira"]);
    let record = backend.load_item(&key("character/mira")).unwrap().unwrap();
    apply_record(&backend, record, Actor::User, Origin::System, Some(1)).unwrap();
    let defs: Vec<KindDef> =
        vec![serde_json::from_value(json!({"id": "prop", "name": "P"})).unwrap()];
    register_kinds(&backend, defs, Actor::System, Origin::System).unwrap();
    // The store reads what they wrote, and its log has their entries.
    assert_eq!(p.store.log().entries().unwrap().len(), 3);
    let refused = apply(&backend, env(set("character/zed", "/x", json!(1))));
    assert!(refused.is_err());
    assert!(
        apply_record(
            &MemoryItems::default(),
            crate::item::ItemRecord::new(
                KindId::new("nope").unwrap(),
                crate::ids::ItemId("x".into())
            ),
            Actor::User,
            Origin::System,
            None
        )
        .is_err()
    );
    assert!(
        register_kinds(
            &MemoryItems::default(),
            vec![serde_json::from_value(json!({"id": "file", "name": "F"})).unwrap()],
            Actor::System,
            Origin::System
        )
        .is_err()
    );
}

#[test]
fn edits_on_disk_are_announced_by_what_they_are_records_of() {
    let p = project();
    let heard = p.store.subscribe();
    let root = p.root().to_path_buf();
    let changed = p.store.reload_from_disk(&[
        root.join(".polywright/items/character/mira.yaml"),
        PathBuf::from(".polywright/kinds/shot.yaml"),
        PathBuf::from(".polywright/items/shot/a.yaml"),
        PathBuf::from(".polywright/items/shot/b.yaml"),
        PathBuf::from(".polywright/local/log/2026-10.jsonl"),
        PathBuf::from(".polywright/items/weird.yaml"),
        PathBuf::from("art/a.png"),
        PathBuf::from("/elsewhere/x.yaml"),
    ]);
    assert_eq!(changed.keys, ["character/mira", "shot/a", "shot/b"]);
    assert_eq!(changed.kinds, ["character", "shot"]);
    assert_eq!(heard.try_recv().unwrap(), changed);
    assert!(
        p.store
            .reload_from_disk(&[PathBuf::from("art/a.png")])
            .is_empty()
    );
    assert!(memory().reload_from_disk(&[root]).is_empty());
}

#[test]
fn a_batch_applies_each_change_and_reports_each() {
    let store = memory();
    let results = store.apply_all(vec![
        env(Mutation::CreateItem {
            kind: "character".into(),
            id: Some("a".into()),
            fields: fields(json!({"name": "A"})),
        }),
        env(set("character/zed", "/x", json!(1))),
        env(set("character/a", "/role", json!("r"))),
    ]);
    assert!(results[0].is_ok() && results[1].is_err() && results[2].is_ok());
}

#[test]
fn refusals_read_as_panel_errors() {
    let failed = Refusal::from(StoreError::NotInitialized);
    assert_eq!(code(&failed), ErrorCode::MutationNotPermitted);
    assert!(failed.to_string().contains(".polywright"));
    let rejected = Refusal::rejected(ErrorCode::OutOfScope, "no");
    assert_eq!(rejected.panel_error().message, "no");
    let unsupported = Refusal::Unsupported {
        op: MutationKind::CommitAsset,
    };
    assert!(unsupported.to_string().contains("CommitAsset"));
    let error: &dyn std::error::Error = &rejected;
    assert!(error.source().is_none());
    // Envelopes travel as JSON, with their choices.
    let envelope = env(set("a/b", "/x", json!(1)))
        .base(2)
        .scope(RunScope::default())
        .on_duplicate(OnDuplicate::Link {
            rel: Relation::DerivedFrom,
        });
    let back: Envelope = serde_json::from_value(as_json(&envelope)).unwrap();
    assert_eq!(back, envelope);
    assert_eq!(
        as_json(&OnDuplicate::CreateAnyway),
        json!({"choice": "create_anyway"})
    );
}

/// A backend whose writes of one item, or whose log, fail.
struct Breaking {
    inner: FsItems,
    fail_on: String,
}

impl ItemStore for Breaking {
    fn load_kinds(&self) -> Result<Vec<KindDef>, StoreError> {
        self.inner.load_kinds()
    }
    fn write_kind(&self, kind: &KindDef, token: WriteToken) -> Result<(), StoreError> {
        self.inner.write_kind(kind, token)
    }
    fn delete_kind(&self, id: &KindId, token: WriteToken) -> Result<(), StoreError> {
        self.inner.delete_kind(id, token)
    }
    fn load_item(&self, key: &ItemKey) -> Result<Option<crate::item::ItemRecord>, StoreError> {
        self.inner.load_item(key)
    }
    fn load_items(&self, kind: &KindId) -> Result<Vec<crate::item::ItemRecord>, StoreError> {
        self.inner.load_items(kind)
    }
    fn load_all_items(&self) -> Result<Vec<crate::item::ItemRecord>, StoreError> {
        self.inner.load_all_items()
    }
    fn write_item(
        &self,
        item: &crate::item::ItemRecord,
        token: WriteToken,
    ) -> Result<(), StoreError> {
        match item.key().to_string() == self.fail_on {
            true => Err(StoreError::NotInitialized),
            false => self.inner.write_item(item, token),
        }
    }
    fn delete_item(&self, key: &ItemKey, token: WriteToken) -> Result<(), StoreError> {
        self.inner.delete_item(key, token)
    }
    fn put_blob(
        &self,
        sha256: &str,
        bytes: &[u8],
    ) -> Result<panel_spec::path::ProjectPath, StoreError> {
        self.inner.put_blob(sha256, bytes)
    }
    fn load_blob(&self, sha256: &str) -> Result<Option<Vec<u8>>, StoreError> {
        self.inner.load_blob(sha256)
    }
    fn load_mime_rows(&self) -> Result<toml::Table, StoreError> {
        self.inner.load_mime_rows()
    }
    fn save_mime_rows(&self, rows: &toml::Table) -> Result<(), StoreError> {
        self.inner.save_mime_rows(rows)
    }
    fn project_root(&self) -> Option<PathBuf> {
        self.inner.project_root()
    }
}

#[test]
fn a_change_that_fails_part_way_puts_back_what_it_wrote() {
    let p = project();
    character(&p.store, "mira", "Mira");
    character(&p.store, "dup", "Dup");
    character(&p.store, "tomas", "Tomas");
    p.store
        .apply(env(Mutation::AddLink {
            from: "character/tomas".into(),
            link: "friends".into(),
            to: "character/dup".into(),
        }))
        .unwrap();
    let breaking = Store::new(Arc::new(Breaking {
        inner: FsItems::new(p.root()),
        fail_on: "character/tomas".into(),
    }));
    let before = p.store.log().last_seq().unwrap();
    let failed = breaking
        .apply(env(Mutation::MergeItems {
            survivor: "character/mira".into(),
            duplicate: "character/dup".into(),
        }))
        .unwrap_err();
    assert!(matches!(failed, Refusal::Failed { .. }));
    assert_eq!(version(p.store.backend(), "character/mira"), 1);
    assert_eq!(version(p.store.backend(), "character/dup"), 1);
    assert_eq!(p.store.log().last_seq().unwrap(), before);
    // A log that can't be written undoes the change too.
    let log = p.root().join(".polywright/local/log");
    std::fs::remove_dir_all(&log).unwrap();
    std::fs::write(&log, "a file where the log goes").unwrap();
    let unlogged = p
        .store
        .apply(env(set("character/mira", "/role", json!("x"))));
    assert!(unlogged.is_err());
    assert_eq!(version(p.store.backend(), "character/mira"), 1);
    // A store whose kinds can't be read applies nothing.
    let kinds = p.root().join(".polywright/kinds");
    std::fs::remove_dir_all(&kinds).unwrap();
    std::fs::write(&kinds, "x").unwrap();
    assert!(
        p.store
            .apply(env(set("character/mira", "/role", json!("x"))))
            .is_err()
    );
    assert!(
        p.store
            .apply_record(
                crate::item::ItemRecord::new(
                    KindId::new("a").unwrap(),
                    crate::ids::ItemId("b".into())
                ),
                Actor::User,
                Origin::System,
                None
            )
            .is_err()
    );
    assert!(
        p.store
            .register_kinds(
                vec![KindDef::new(KindId::new("a").unwrap(), "A")],
                Actor::User,
                Origin::System
            )
            .is_err()
    );
}

#[test]
fn undoing_reports_what_it_could_not_read_or_restore() {
    let p = project();
    let applied = character(&p.store, "mira", "Mira");
    let registered = p
        .store
        .apply(env(Mutation::RegisterType {
            kind: "prop".into(),
            definition: json!({"name": "P"}),
        }))
        .unwrap();
    // A kind registered over an old one puts the old one back.
    let replaced = p
        .store
        .apply(env(Mutation::RegisterType {
            kind: "prop".into(),
            definition: json!({"name": "Prop two"}),
        }))
        .unwrap();
    p.store
        .undo(replaced.seq.unwrap(), Actor::User, false)
        .unwrap();
    assert_eq!(p.store.catalog().unwrap().get("prop").unwrap().name, "P");
    let _ = registered;
    // An entry whose priors don't name records.
    let log = crate::log::Log::for_root(Some(p.root()));
    let bad = |prior: Prior| {
        log.append(|seq, at| {
            Entry::Mutation(Box::new(crate::log::MutationEntry {
                seq,
                at,
                actor: Actor::User,
                origin: Origin::System,
                mutation: Mutation::DeleteItem { item: "x".into() },
                effects: vec![],
                commit: None,
                inverse: vec![prior],
                keys: vec![],
                kinds: vec![],
                after_versions: Default::default(),
            }))
        })
        .unwrap()
    };
    let unkeyed = bad(Prior::Item {
        key: "nope".into(),
        record: None,
    });
    assert!(p.store.undo(unkeyed, Actor::User, false).is_err());
    let unnamed = bad(Prior::Kind {
        id: "Not An Id".into(),
        def: None,
        after_sha256: None,
    });
    assert!(p.store.undo(unnamed, Actor::User, false).is_err());
    // Nothing to remove for a create whose item is already gone.
    p.store
        .apply(env(Mutation::DeleteItem {
            item: "character/mira".into(),
        }))
        .unwrap();
    assert!(
        p.store
            .undo(applied.seq.unwrap(), Actor::User, false)
            .is_err()
    );
    let nothing = p
        .store
        .undo(applied.seq.unwrap(), Actor::User, true)
        .unwrap();
    assert_eq!(nothing.seq, None);
    // A log that can't be read can't be undone from.
    let dir = p.root().join(".polywright/local/log");
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::write(&dir, "x").unwrap();
    assert!(p.store.undo(1, Actor::User, false).is_err());
    assert!(
        p.store
            .record_landing("t", json!(null), Actor::User)
            .is_err()
    );
}

#[cfg(unix)]
#[test]
fn a_landing_undone_that_cannot_be_logged_says_so() {
    use std::os::unix::fs::PermissionsExt;
    let p = project();
    let seq = p
        .store
        .record_landing("t", json!(null), Actor::User)
        .unwrap();
    p.store.set_landing_undo(Arc::new(Undoer {
        fail: false,
        undone: Default::default(),
    }));
    // Next month's file can't be made (nor this one's written).
    let dir = p.root().join(".polywright/local/log");
    for file in std::fs::read_dir(&dir).unwrap().flatten() {
        std::fs::set_permissions(file.path(), std::fs::Permissions::from_mode(0o444)).unwrap();
    }
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    assert!(p.store.undo(seq, Actor::User, false).is_err());
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
#[test]
fn files_reached_through_a_link_out_of_the_project_are_refused() {
    use panel_spec::path::ProjectPath;
    use std::os::unix::fs::symlink;
    let p = project();
    let outside = tempfile::tempdir().unwrap();
    let picture = crate::working::tests::png(2, 2, [255; 4]);
    std::fs::write(outside.path().join("key.png"), &picture).unwrap();
    symlink(outside.path(), p.root().join("assets")).unwrap();
    symlink(outside.path().join("key.png"), p.root().join("key.png")).unwrap();
    character(&p.store, "mira", "Mira");
    for path in ["assets/key.png", "key.png"] {
        let refused = p
            .store
            .apply(env(Mutation::SetAsset {
                item: "character/mira".into(),
                slot: "sheet".into(),
                path: path.into(),
            }))
            .unwrap_err();
        assert_eq!(code(&refused), ErrorCode::AssetUnavailable);
        assert!(refused.to_string().contains("outside"), "{refused}");
    }
    // Nor is such a file read or written for anyone else.
    let through = ProjectPath::new("assets/new.png").unwrap();
    let backend = p.store.backend();
    assert!(backend.read_file(&through).is_err());
    assert!(
        backend
            .write_file(&through, b"x", WriteToken::new())
            .is_err()
    );
    assert!(!outside.path().join("new.png").exists());
    assert!(backend.remove_file(&through, WriteToken::new()).is_err());
    // A file inside, even one not there yet, is fine.
    let own = ProjectPath::new("art/new.png").unwrap();
    assert_eq!(backend.read_file(&own).unwrap(), None);
    backend.write_file(&own, b"x", WriteToken::new()).unwrap();
    // A folder is not removed as a file; a store not on disk removes none.
    let folder = ProjectPath::new("art").unwrap();
    assert!(backend.remove_file(&folder, WriteToken::new()).is_err());
    let none = memory();
    assert!(none.backend().remove_file(&own, WriteToken::new()).is_err());
    // A project folder that is gone can't be read from.
    let gone = p.root().join("gone");
    assert!(crate::working::read_file(Some(&gone), &own).is_err());
}
#[test]
fn identity_fields_must_be_fields_named_once() {
    let store = memory();
    for identity in [json!(["name", "name"]), json!(["nope"])] {
        let refused = store
            .apply(env(Mutation::RegisterType {
                kind: "prop".into(),
                definition: json!({"name": "P", "identity": identity,
                    "fields": {"type": "object", "properties": {"name": {"type": "string"}}}}),
            }))
            .unwrap_err();
        assert_eq!(code(&refused), ErrorCode::SchemaViolation, "{refused}");
    }
    let no_fields = store
        .apply(env(Mutation::RegisterType {
            kind: "prop".into(),
            definition: json!({"name": "P", "identity": ["name"]}),
        }))
        .unwrap_err();
    assert!(no_fields.to_string().contains("identity"), "{no_fields}");
}

#[test]
fn every_change_to_a_missing_item_names_it() {
    let store = memory();
    character(&store, "mira", "Mira");
    let zed = || "character/zed".to_owned();
    for mutation in [
        Mutation::SetAsset {
            item: zed(),
            slot: "sheet".into(),
            path: "a.png".into(),
        },
        Mutation::AddLink {
            from: zed(),
            link: "friends".into(),
            to: "character/mira".into(),
        },
        Mutation::RemoveLink {
            from: zed(),
            link: "friends".into(),
            to: "character/mira".into(),
        },
        Mutation::DeleteItem { item: zed() },
        Mutation::Annotate {
            item: zed(),
            note: "n".into(),
            region: None,
        },
        Mutation::MarkDuplicate {
            item: zed(),
            of: "character/mira".into(),
        },
        Mutation::MarkDuplicate {
            item: "character/mira".into(),
            of: zed(),
        },
        Mutation::MergeItems {
            survivor: zed(),
            duplicate: "character/mira".into(),
        },
    ] {
        let refused = store.apply(env(mutation.clone())).unwrap_err();
        assert_eq!(
            code(&refused),
            ErrorCode::BindingUnresolvable,
            "{mutation:?}"
        );
    }
}

#[test]
fn a_record_that_already_breaks_its_kind_takes_no_more_changes() {
    let p = project();
    p.file("a.png", &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    let mut broken = crate::item::ItemRecord::new(
        KindId::new("character").unwrap(),
        crate::ids::ItemId("b".into()),
    );
    broken.fields = fields(json!({"name": "B", "age": "old"}));
    p.store.backend().save_item(&broken).unwrap();
    character(&p.store, "mira", "Mira");
    for mutation in [
        Mutation::SetAsset {
            item: "character/b".into(),
            slot: "sheet".into(),
            path: "a.png".into(),
        },
        Mutation::AddLink {
            from: "character/b".into(),
            link: "friends".into(),
            to: "character/mira".into(),
        },
        Mutation::MergeItems {
            survivor: "character/b".into(),
            duplicate: "character/mira".into(),
        },
    ] {
        let refused = p.store.apply(env(mutation)).unwrap_err();
        assert_eq!(code(&refused), ErrorCode::SchemaViolation, "{refused}");
    }
    // A record saved before the store kept who made it keeps none.
    let old = crate::item::ItemRecord::new(
        KindId::new("shot").unwrap(),
        crate::ids::ItemId("old".into()),
    );
    p.store.backend().save_item(&old).unwrap();
    p.store
        .apply_record(old, Actor::User, Origin::System, None)
        .unwrap();
    let saved = p
        .store
        .backend()
        .load_item(&key("shot/old"))
        .unwrap()
        .unwrap();
    assert_eq!(saved.provenance.unwrap().created_by, None);
}

#[test]
fn a_merge_keeps_one_copy_of_a_file_both_had_and_refuses_what_scope_or_policy_does() {
    let p = project();
    p.file("a.txt", b"a");
    character(&p.store, "mira", "Mira");
    p.store
        .apply(
            env(Mutation::CreateItem {
                kind: "character".into(),
                id: Some("dup".into()),
                fields: fields(json!({"name": "Mira"})),
            })
            .on_duplicate(OnDuplicate::CreateAnyway),
        )
        .unwrap();
    for item in ["character/mira", "character/dup"] {
        p.store
            .apply(env(Mutation::SetAsset {
                item: item.into(),
                slot: "extras".into(),
                path: "a.txt".into(),
            }))
            .unwrap();
    }
    let scoped = Envelope::new(
        Mutation::MergeItems {
            survivor: "character/mira".into(),
            duplicate: "character/dup".into(),
        },
        agent("r"),
        Origin::Run { id: "r".into() },
    )
    .scope(RunScope {
        mutate_items: ["character/mira".to_owned()].into(),
        ..RunScope::default()
    });
    assert_eq!(
        code(&p.store.apply(scoped).unwrap_err()),
        ErrorCode::OutOfScope
    );
    p.store
        .apply(env(Mutation::MergeItems {
            survivor: "character/mira".into(),
            duplicate: "character/dup".into(),
        }))
        .unwrap();
    let mira = p
        .store
        .backend()
        .load_item(&key("character/mira"))
        .unwrap()
        .unwrap();
    assert_eq!(mira.parts.len(), 1);
    // The tombstone can't be merged again.
    let again = p
        .store
        .apply(env(Mutation::MergeItems {
            survivor: "character/mira".into(),
            duplicate: "character/dup".into(),
        }))
        .unwrap_err();
    assert_eq!(code(&again), ErrorCode::MutationNotPermitted);
    // A person under a scope is held to it too.
    let person = env(set("character/mira", "/role", json!("x"))).scope(RunScope::default());
    assert_eq!(
        code(&p.store.apply(person).unwrap_err()),
        ErrorCode::OutOfScope
    );
    // Undoing a slot pointed at a new file reads as pointing it back.
    p.file("b.png", &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    p.file(
        "c.png",
        &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 1],
    );
    let point = |path: &str| {
        p.store
            .apply(env(Mutation::SetAsset {
                item: "character/mira".into(),
                slot: "sheet".into(),
                path: path.into(),
            }))
            .unwrap()
    };
    point("b.png");
    let second = point("c.png");
    let undone = p
        .store
        .undo(second.seq.unwrap(), Actor::User, false)
        .unwrap();
    let Some(Entry::Mutation(entry)) = p.store.log().get(undone.seq.unwrap()).unwrap() else {
        panic!();
    };
    assert!(matches!(&entry.mutation, Mutation::SetAsset { path, .. } if path == "b.png"));
    assert_eq!(
        ops::items::slug(&format!("{} b", "a".repeat(47))),
        "a".repeat(47)
    );
}

#[test]
fn a_merge_keeps_the_survivor_s_file_where_its_slot_takes_one() {
    let p = project();
    let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    p.file("a.png", &png);
    p.file("b.png", &[png.as_slice(), &[1]].concat());
    character(&p.store, "mira", "Mira");
    character(&p.store, "tomas", "Tomas");
    for (item, path) in [("character/mira", "a.png"), ("character/tomas", "b.png")] {
        p.store
            .apply(env(Mutation::SetAsset {
                item: item.into(),
                slot: "sheet".into(),
                path: path.into(),
            }))
            .unwrap();
    }
    p.store
        .apply(env(Mutation::MergeItems {
            survivor: "character/mira".into(),
            duplicate: "character/tomas".into(),
        }))
        .unwrap();
    let mira = p
        .store
        .backend()
        .load_item(&key("character/mira"))
        .unwrap()
        .unwrap();
    let paths: Vec<&str> = mira.parts.iter().map(|part| part.path.as_str()).collect();
    assert_eq!(paths, ["a.png"]);
}

/// A team: people, whose role is one of a few, and meetings whose
/// reviewers are people who review.
fn team() -> Store {
    let items = MemoryItems::default();
    let person = "id: person\nname: Person\nfields:\n  type: object\n  properties:\n    name: \
                  {type: string}\n    role: {type: string, enum: [author, reviewer, lead], \
                  default: author}\n";
    let meeting = "id: meeting\nname: Meeting\nfields: {type: object, properties: {title: \
                   {type: string}}}\nrefs:\n  - {name: reviewers, kind: person, many: true, \
                   where: {role: [reviewer, lead]}}\n";
    for text in [person, meeting] {
        items
            .save_kind(&panel_spec::yaml::from_yaml(text).unwrap())
            .unwrap();
    }
    let store = Store::new(Arc::new(items));
    create(
        &store,
        "person",
        "ada",
        json!({"name": "Ada", "role": "author"}),
    )
    .unwrap();
    create(
        &store,
        "person",
        "bo",
        json!({"name": "Bo", "role": "reviewer"}),
    )
    .unwrap();
    create(&store, "meeting", "standup", json!({"title": "Standup"})).unwrap();
    store
}

#[test]
fn a_link_takes_only_the_items_its_where_does_and_says_why_not() {
    let store = team();
    link_to(&store, "meeting/standup", "reviewers", "person/bo").unwrap();
    let refused = link_to(&store, "meeting/standup", "reviewers", "person/ada").unwrap_err();
    assert_eq!(code(&refused), ErrorCode::SchemaViolation);
    assert_eq!(
        refused.panel_error().message,
        "Reviewers takes a person whose role is reviewer or lead; Ada's role is author"
    );
    // A held item whose field changed is kept, linking it again changes
    // nothing, and the registry reports it.
    store
        .apply(env(set("person/bo", "/role", json!("author"))))
        .unwrap();
    assert_eq!(
        link_to(&store, "meeting/standup", "reviewers", "person/bo")
            .unwrap()
            .seq,
        None
    );
    assert_eq!(load(&store, "meeting/standup").refs.len(), 1);
    let registry = store.describe_registry().unwrap();
    assert_eq!(
        registry.problems,
        [
            "meeting/standup's reviewers holds person/bo, which it doesn't take: Reviewers takes \
          a person whose role is reviewer or lead; Bo's role is author"
        ]
    );
    let reviewers = registry
        .kinds
        .iter()
        .find(|kind| kind.id == "meeting")
        .map(|kind| kind.refs[0].filter.clone())
        .unwrap();
    assert_eq!(reviewers.0["role"], json!(["reviewer", "lead"]));
}

#[test]
fn a_whole_record_read_back_with_a_link_its_where_refuses_is_saved_whole_and_flagged() {
    // A record applied as a fact (the file watcher's, a landing's) keeps
    // what it says: its fields and the link, flagged like any held misfit.
    let store = team();
    let mut standup = load(&store, "meeting/standup");
    standup
        .fields
        .insert("title".into(), json!("Daily standup"));
    standup.refs.push(crate::item::ItemRef {
        name: "reviewers".into(),
        kind: KindId::new("person").unwrap(),
        id: crate::ids::ItemId("ada".into()),
    });
    store
        .apply_record(standup, Actor::System, Origin::System, None)
        .unwrap();
    let standup = load(&store, "meeting/standup");
    assert_eq!(standup.fields["title"], json!("Daily standup"));
    assert_eq!(standup.refs.len(), 1);
    let problems = store.describe_registry().unwrap().problems;
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].ends_with("Ada's role is author"),
        "{problems:?}"
    );
}

#[test]
fn undoing_a_links_removal_its_where_no_longer_takes_is_refused_and_changes_nothing() {
    let store = team();
    link_to(&store, "meeting/standup", "reviewers", "person/bo").unwrap();
    store
        .apply(env(set("person/bo", "/role", json!("author"))))
        .unwrap();
    let unlink = |to: &str| Mutation::RemoveLink {
        from: "meeting/standup".into(),
        link: "reviewers".into(),
        to: to.into(),
    };
    let removed = store.apply(env(unlink("person/bo"))).unwrap();
    let refused = store
        .undo(removed.seq.unwrap(), Actor::User, false)
        .unwrap_err();
    assert_eq!(code(&refused), ErrorCode::SchemaViolation);
    assert_eq!(
        refused.panel_error().message,
        "it would link meeting/standup to person/bo again, which its reviewers no longer \
         takes: Reviewers takes a person whose role is reviewer or lead; Bo's role is author"
    );
    assert!(load(&store, "meeting/standup").refs.is_empty());
    // A link to an item that matches, or is gone, comes back as it was.
    store
        .apply(env(set("person/bo", "/role", json!("lead"))))
        .unwrap();
    let undone = store
        .undo(removed.seq.unwrap(), Actor::User, false)
        .unwrap();
    assert_eq!(load(&store, "meeting/standup").refs.len(), 1);
    store.undo(undone.seq.unwrap(), Actor::User, false).unwrap();
    store
        .apply(env(Mutation::DeleteItem {
            item: "person/bo".into(),
        }))
        .unwrap();
    store.undo(removed.seq.unwrap(), Actor::User, true).unwrap();
    assert_eq!(load(&store, "meeting/standup").refs.len(), 1);
}

#[test]
fn a_landing_that_writes_the_linked_items_role_after_the_link_is_saved_and_not_flagged() {
    let store = team();
    let lander = agent("land");
    let mut standup = load(&store, "meeting/standup");
    standup.refs.push(crate::item::ItemRef {
        name: "reviewers".into(),
        kind: KindId::new("person").unwrap(),
        id: crate::ids::ItemId("ada".into()),
    });
    store
        .apply_record(standup, lander.clone(), Origin::System, None)
        .unwrap();
    let mut ada = load(&store, "person/ada");
    ada.fields.insert("role".into(), json!("lead"));
    store
        .apply_record(ada, lander, Origin::System, None)
        .unwrap();
    assert_eq!(load(&store, "meeting/standup").refs.len(), 1);
    assert!(store.describe_registry().unwrap().problems.is_empty());
}

#[test]
fn a_kind_saved_with_a_change_that_breaks_anothers_where_is_refused_naming_it() {
    let store = team();
    let person = json!({"name": "Person", "fields": {"type": "object", "properties": {
        "name": {"type": "string"},
        "role": {"type": "string", "enum": ["author", "editor"]}
    }}});
    let refused = store
        .apply(env(Mutation::RegisterType {
            kind: "person".into(),
            definition: person,
        }))
        .unwrap_err();
    let message = refused.panel_error().message;
    assert!(
        message.contains("the kind \"meeting\": its ref \"reviewers\" picks by role reviewer"),
        "{message}"
    );
    // A kind's own `where` that doesn't fit is refused too.
    let meeting = json!({"name": "Meeting", "refs": [
        {"name": "reviewers", "kind": "person", "many": true, "where": {"rank": "high"}}
    ]});
    let refused = store
        .apply(env(Mutation::RegisterType {
            kind: "meeting".into(),
            definition: meeting,
        }))
        .unwrap_err();
    assert!(
        refused.panel_error().message.contains("picks by \"rank\""),
        "{refused:?}"
    );
}

#[test]
fn a_list_of_items_filters_by_a_value_or_one_of_several() {
    let store = team();
    create(
        &store,
        "person",
        "cy",
        json!({"name": "Cy", "role": "lead"}),
    )
    .unwrap();
    create(&store, "person", "dee", json!({"name": "Dee"})).unwrap();
    let listed = |filter: serde_json::Value| -> Vec<String> {
        let binding = panel_spec::Binding::new(panel_spec::Source::Items {
            kind: "person".into(),
            filter: fields(filter),
        });
        let slice = store
            .resolve(
                &binding,
                &panel_spec::slice::ViewState::default(),
                &std::collections::BTreeMap::new(),
            )
            .unwrap();
        let panel_spec::slice::ModelSlice::Collection { items } = slice else {
            panic!("{slice:?}");
        };
        items.into_iter().map(|item| item.key).collect()
    };
    assert_eq!(
        listed(json!({"role": ["reviewer", "lead"]})),
        ["person/bo", "person/cy"]
    );
    assert_eq!(listed(json!({"role": "lead"})), ["person/cy"]);
    // Dee holds no role: hers is the kind's default.
    assert_eq!(
        listed(json!({"role": "author"})),
        ["person/ada", "person/dee"]
    );
}

/// `mutation` as the agent `maker` makes it.
fn by_agent(mutation: Mutation) -> Envelope {
    Envelope::new(mutation, agent("r"), Origin::Panel { id: "p".to_owned() })
}

#[test]
fn a_create_or_field_edit_naming_a_field_the_kind_lacks_is_refused() {
    let p = project();
    let created = p.store.apply(by_agent(Mutation::CreateItem {
        kind: "character".to_owned(),
        id: Some("a".to_owned()),
        fields: fields(json!({"name": "A", "titel": "x"})),
    }));
    let refused = created.unwrap_err();
    assert_eq!(code(&refused), ErrorCode::SchemaViolation);
    let said = refused.panel_error().message;
    assert!(
        said.contains("\"titel\" is not a field of a character"),
        "{said}"
    );
    assert!(
        said.contains("its fields are age, name, role, score, town"),
        "{said}"
    );
    assert!(
        p.store
            .backend()
            .load_item(&key("character/a"))
            .unwrap()
            .is_none()
    );
    character(&p.store, "mira", "Mira");
    let edit = p
        .store
        .apply(by_agent(set("character/mira", "/title", json!("x"))))
        .unwrap_err();
    assert_eq!(code(&edit), ErrorCode::SchemaViolation);
    // An old record holding such a field still saves with another changed,
    // and its own field is left as it was.
    let mut old = p
        .store
        .backend()
        .load_item(&key("character/mira"))
        .unwrap()
        .unwrap();
    old.fields.insert("area".to_owned(), json!("pond"));
    p.store.backend().save_item(&old).unwrap();
    p.store
        .apply(by_agent(set("character/mira", "/town", json!("Harbor"))))
        .unwrap();
    let mira = p
        .store
        .backend()
        .load_item(&key("character/mira"))
        .unwrap()
        .unwrap();
    assert_eq!(mira.fields["area"], "pond");
    assert_eq!(mira.fields["town"], "Harbor");
    // The whole fields set at once is judged the same way.
    let whole = set(
        "character/mira",
        "",
        json!({"name": "Mira", "area": "pond", "zone": 1}),
    );
    assert_eq!(
        code(&p.store.apply(by_agent(whole)).unwrap_err()),
        ErrorCode::SchemaViolation
    );
    let kept = set(
        "character/mira",
        "",
        json!({"name": "Mira", "area": "pond"}),
    );
    p.store.apply(by_agent(kept)).unwrap();
}

#[test]
fn a_change_by_the_person_or_polywright_is_not_judged_for_fields_the_kind_lacks() {
    let p = project();
    character(&p.store, "mira", "Mira");
    // The person creates an item with a field its kind lacks, as before.
    create(&p.store, "character", "b", json!({"name": "B", "extra": 1})).unwrap();
    // A table of items reorders them by writing `/order`: a field a collection
    // does not declare.
    p.store
        .apply(env(Mutation::CreateItem {
            kind: "collection".to_owned(),
            id: Some("t1".to_owned()),
            fields: fields(json!({"title": "One"})),
        }))
        .unwrap();
    let order = || set("collection/t1", "/order", json!(2));
    p.store.apply(env(order())).unwrap();
    // The same write by an agent is refused.
    let refused = p
        .store
        .apply(by_agent(set("collection/t1", "/order", json!(3))))
        .unwrap_err();
    assert_eq!(code(&refused), ErrorCode::SchemaViolation);
    // PolyWright itself is not judged either.
    let system = Envelope::new(order(), Actor::System, Origin::System);
    p.store.apply(system).unwrap();
}

#[test]
fn an_agent_may_clear_a_field_it_holds_that_the_kind_lacks() {
    let p = project();
    character(&p.store, "mira", "Mira");
    let mut old = p
        .store
        .backend()
        .load_item(&key("character/mira"))
        .unwrap()
        .unwrap();
    old.fields.insert("area".to_owned(), json!("pond"));
    p.store.backend().save_item(&old).unwrap();
    p.store
        .apply(by_agent(set("character/mira", "/area", json!(null))))
        .unwrap();
}

mod held_specs;
