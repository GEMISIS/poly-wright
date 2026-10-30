//! The model store's acceptance tests, through its public API only: a
//! change is checked, versioned, logged and announced; undo replays it;
//! duplicates are refused or settled; a merge leaves a tombstone; the
//! version guard holds; a run's scope holds; records read back from YAML.

use std::path::Path;
use std::sync::Arc;

use polywright_context::item::ItemKey;
use polywright_context::kind::KindDef;
use polywright_context::log::{Entry, LogQuery};
use polywright_context::registry::FindQuery;
use polywright_context::store::{OnDuplicate, Relation};
use polywright_context::{
    Actor, Envelope, FsItems, ItemStore, Mutation, Origin, Refusal, RunScope, Store,
};
use serde_json::{Value, json};

/// A project on disk with a `character` kind (identified by its name) and
/// a `shot` kind that casts characters.
fn project(root: &Path) -> Store {
    std::fs::create_dir_all(root.join(polywright_context::MARKER_DIR)).unwrap();
    let store = Store::new(Arc::new(FsItems::new(root)));
    let kinds: Vec<KindDef> = [
        json!({"id": "character", "name": "Character", "identity": ["name"],
               "fields": {"type": "object", "properties": {
                   "name": {"type": "string"}, "role": {"type": "string"}}}}),
        json!({"id": "shot", "name": "Shot",
               "fields": {"type": "object", "properties": {"title": {"type": "string"}}},
               "refs": [{"name": "cast", "kind": "character", "many": true}]}),
    ]
    .into_iter()
    .map(|kind| serde_json::from_value(kind).unwrap())
    .collect();
    store
        .register_kinds(kinds, Actor::System, Origin::System)
        .unwrap();
    store
}

fn by_user(mutation: Mutation) -> Envelope {
    Envelope::new(mutation, Actor::User, Origin::Panel { id: "p".into() })
}

fn create(kind: &str, id: &str, fields: Value) -> Mutation {
    Mutation::CreateItem {
        kind: kind.into(),
        id: Some(id.into()),
        fields: fields.as_object().cloned().unwrap(),
    }
}

fn record(store: &Store, key: &str) -> polywright_context::item::ItemRecord {
    let key = ItemKey::parse(key).unwrap();
    store.backend().load_item(&key).unwrap().unwrap()
}

#[test]
fn a_change_is_checked_versioned_logged_announced_and_undone() {
    let temp = tempfile::tempdir().unwrap();
    let store = project(temp.path());
    let heard = store.subscribe();
    store
        .apply(by_user(create(
            "character",
            "mira",
            json!({"name": "Mira"}),
        )))
        .unwrap();
    let set = store
        .apply(by_user(Mutation::SetField {
            item: "character/mira".into(),
            path: "/role".into(),
            value: json!("lead"),
        }))
        .unwrap();
    assert_eq!(set.versions["character/mira"], 2);
    let changed: Vec<_> = heard.try_iter().collect();
    assert_eq!(changed.len(), 2);
    assert_eq!(changed[1].keys, ["character/mira"]);
    let refused = store.apply(by_user(Mutation::SetField {
        item: "character/mira".into(),
        path: "/role".into(),
        value: json!(7),
    }));
    assert!(matches!(refused, Err(Refusal::Rejected(_))));
    let history = store
        .log()
        .query(&LogQuery {
            item: Some("character/mira".into()),
            ..LogQuery::default()
        })
        .unwrap();
    assert_eq!(history.len(), 2);
    store.undo(set.seq.unwrap(), Actor::User, false).unwrap();
    let mira = record(&store, "character/mira");
    assert_eq!(mira.fields.get("role"), None);
    assert_eq!(mira.version, 3);
    let last = store.log().query(&LogQuery::default()).unwrap();
    let Entry::Mutation(undo) = &last[0] else {
        panic!("{last:?}");
    };
    assert_eq!(
        undo.origin,
        Origin::Undo {
            seq: set.seq.unwrap()
        }
    );
}

#[test]
fn duplicates_are_refused_settled_or_merged_into_a_tombstone() {
    let temp = tempfile::tempdir().unwrap();
    let store = project(temp.path());
    store
        .apply(by_user(create(
            "character",
            "mira",
            json!({"name": "Mira Vale"}),
        )))
        .unwrap();
    // Exact: the same identity.
    let exact = store
        .apply(by_user(create(
            "character",
            "mira2",
            json!({"name": "Mira Vale"}),
        )))
        .unwrap_err();
    let Refusal::PossibleDuplicate { candidates } = &exact else {
        panic!("{exact:?}");
    };
    assert!(candidates[0].exact);
    assert_eq!(candidates[0].existing, "character/mira");
    // Near: a name this close.
    let near = store
        .apply(by_user(create(
            "character",
            "mira3",
            json!({"name": "mira vale!"}),
        )))
        .unwrap_err();
    let Refusal::PossibleDuplicate { candidates } = &near else {
        panic!("{near:?}");
    };
    assert!(!candidates[0].exact);
    let linked = store
        .apply(
            by_user(create("character", "mira3", json!({"name": "mira vale!"}))).on_duplicate(
                OnDuplicate::Link {
                    rel: Relation::VariantOf,
                },
            ),
        )
        .unwrap();
    assert_eq!(linked.created.as_deref(), Some("character/mira3"));
    store
        .apply(by_user(create("shot", "s1", json!({"title": "One"}))))
        .unwrap();
    store
        .apply(by_user(Mutation::AddLink {
            from: "shot/s1".into(),
            link: "cast".into(),
            to: "character/mira3".into(),
        }))
        .unwrap();
    store
        .apply(by_user(Mutation::MergeItems {
            survivor: "character/mira".into(),
            duplicate: "character/mira3".into(),
        }))
        .unwrap();
    assert_eq!(
        record(&store, "character/mira3").tombstone,
        Some(ItemKey::parse("character/mira").unwrap())
    );
    assert_eq!(
        record(&store, "shot/s1").refs[0].key().to_string(),
        "character/mira"
    );
    let found = store
        .find_items(&FindQuery {
            name_like: Some("mira".into()),
            ..FindQuery::default()
        })
        .unwrap();
    assert_eq!(found.len(), 1);
}

#[test]
fn the_version_guard_and_a_run_s_scope_hold() {
    let temp = tempfile::tempdir().unwrap();
    let store = project(temp.path());
    store
        .apply(by_user(create(
            "character",
            "mira",
            json!({"name": "Mira"}),
        )))
        .unwrap();
    store
        .apply(by_user(create(
            "character",
            "tomas",
            json!({"name": "Tomas"}),
        )))
        .unwrap();
    let role = |item: &str, value: &str| Mutation::SetField {
        item: item.into(),
        path: "/role".into(),
        value: json!(value),
    };
    store
        .apply(by_user(role("character/mira", "lead")).base(1))
        .unwrap();
    let held = store
        .apply(by_user(role("character/mira", "extra")).base(1))
        .unwrap_err();
    assert!(matches!(held, Refusal::Held { current: 2, .. }));
    let agent = Actor::Agent {
        id: "writer".into(),
        run: Some("r1".into()),
    };
    let scope = RunScope {
        mutate_items: ["character/mira".to_owned()].into(),
        ..RunScope::default()
    };
    let run = |mutation: Mutation| {
        Envelope::new(mutation, agent.clone(), Origin::Run { id: "r1".into() }).scope(scope.clone())
    };
    store.apply(run(role("character/mira", "hero"))).unwrap();
    let out = store
        .apply(run(role("character/tomas", "hero")))
        .unwrap_err();
    assert_eq!(out.code(), panel_spec::error::ErrorCode::OutOfScope);
}

#[test]
fn kinds_and_items_read_back_from_yaml() {
    let temp = tempfile::tempdir().unwrap();
    let store = project(temp.path());
    store
        .apply(by_user(create(
            "character",
            "mira",
            json!({"name": "no", "role": "1.0"}),
        )))
        .unwrap();
    let file = temp.path().join(".polywright/items/character/mira.yaml");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("name: \"no\""), "{text}");
    let reopened = FsItems::new(temp.path());
    let mira = reopened
        .load_item(&ItemKey::parse("character/mira").unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(mira.fields["name"], json!("no"));
    assert_eq!(mira.fields["role"], json!("1.0"));
    let kinds = reopened.load_kinds().unwrap();
    assert_eq!(kinds.len(), 2);
    assert!(
        temp.path()
            .join(".polywright/kinds/character.yaml")
            .is_file()
    );
}
