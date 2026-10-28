//! Held placements: the three-way merge, and settling them by code.

use panel_spec::slice::{Mutation, Origin};
use serde_json::json;

use super::*;
use crate::fixture_tests::{agent, character, drawn, env, memory, project, version};
use crate::item::{ItemRef, PartRef};

const MIRA: &str = "character/mira";

/// `mutation` by an agent fed Mira at `version`.
fn proposal(mutation: Mutation, version: u64) -> Envelope {
    Envelope::new(mutation, agent("r1"), Origin::Run { id: "r1".into() }).base(version)
}

/// Set Mira's `path` to `value`.
fn set(path: &str, value: serde_json::Value) -> Mutation {
    Mutation::SetField {
        item: MIRA.into(),
        path: path.into(),
        value,
    }
}

/// Mira's record now.
fn mira(store: &Store) -> ItemRecord {
    let key = ItemKey::parse(MIRA).unwrap();
    store.backend().load_item(&key).unwrap().unwrap()
}

/// The proposal `mutation` against Mira at `fed`, held as the store holds
/// it after the user changed `/role`.
fn held(store: &Store, mutation: Mutation) -> HeldPlacement {
    let fed = version(store.backend(), MIRA);
    store.apply(env(set("/role", json!("hero")))).unwrap();
    let envelope = proposal(mutation, fed);
    let refusal = store.apply(envelope.clone()).unwrap_err();
    HeldPlacement::from_refusal(store, envelope, &refusal).unwrap()
}

#[test]
fn a_field_nobody_else_touched_merges_and_lands() {
    let store = memory();
    character(&store, "mira", "Mira");
    let held = held(&store, set("/age", json!(30)));
    assert_eq!(held.key, MIRA);
    assert!(held.current.is_some());
    assert_eq!(held.fed(&store).unwrap().version, held.fed_version);
    let Settled::Applied(applied) = store.settle_held(held) else {
        panic!("not merged");
    };
    assert!(applied.seq.is_some());
    let now = mira(&store);
    assert_eq!(now.fields["age"], 30);
    assert_eq!(now.fields["role"], "hero", "the user's change stays");
}

#[test]
fn the_same_field_changed_both_ways_stays_open() {
    let store = memory();
    character(&store, "mira", "Mira");
    let held = held(&store, set("/role", json!("villain")));
    let settled = store.settle_held(held);
    assert!(settled.is_open());
    assert!(!Settled::<HeldPlacement>::Done.is_open());
    let Settled::Open { why, conflict } = settled else {
        unreachable!()
    };
    assert!(why.contains("/role"), "{why}");
    assert_eq!(conflict.current.unwrap().fields["role"], "hero");
}

#[test]
fn a_change_the_item_already_has_is_done() {
    let store = memory();
    character(&store, "mira", "Mira");
    let held = held(&store, set("/role", json!("hero")));
    assert!(matches!(store.settle_held(held.clone()), Settled::Done));
    let all = store.settle_all_held(vec![held]);
    assert!(matches!(all.as_slice(), [Settled::Done]));
}

#[test]
fn a_merge_that_the_store_then_refuses_stays_open() {
    let store = memory();
    character(&store, "mira", "Mira");
    // Age takes a number: the merge is safe, the store refuses it.
    let held = held(&store, set("/age", json!("old")));
    let Settled::Open { why, .. } = store.settle_held(held) else {
        panic!("applied");
    };
    assert!(why.contains("age"), "{why}");
}

#[test]
fn forcing_applies_the_proposal_over_what_changed() {
    let store = memory();
    character(&store, "mira", "Mira");
    let held = held(&store, set("/role", json!("villain")));
    store.force_held(&held).unwrap();
    assert_eq!(mira(&store).fields["role"], "villain");
}

#[test]
fn only_a_held_refusal_is_a_held_placement() {
    let store = memory();
    let refusal = Refusal::Failed {
        message: "x".into(),
    };
    let envelope = proposal(set("/a", json!(1)), 1);
    assert!(HeldPlacement::from_refusal(&store, envelope, &refusal).is_none());
}

#[test]
fn a_version_the_log_never_saw_is_unknown() {
    let store = memory();
    character(&store, "mira", "Mira");
    store.apply(env(set("/role", json!("hero")))).unwrap();
    store
        .record_landing("t1", json!({}), panel_spec::slice::Actor::User)
        .unwrap();
    let now = mira(&store);
    let at_now = HeldPlacement {
        key: MIRA.into(),
        fed_version: now.version,
        proposal: proposal(set("/age", json!(3)), now.version),
        current: Some(now.clone()),
    };
    assert_eq!(at_now.fed(&store), Some(now));
    let held = HeldPlacement {
        key: MIRA.into(),
        fed_version: 99,
        proposal: proposal(set("/age", json!(3)), 99),
        current: None,
    };
    assert!(held.fed(&store).is_none());
    let Settled::Open { why, .. } = store.settle_held(held) else {
        panic!("settled");
    };
    assert!(why.contains("no longer known"), "{why}");
}

#[test]
fn a_held_placement_round_trips() {
    let held = HeldPlacement {
        key: MIRA.into(),
        fed_version: 2,
        proposal: proposal(set("/age", json!(3)), 2),
        current: None,
    };
    let text = serde_json::to_string(&held).unwrap();
    let back: HeldPlacement = serde_json::from_str(&text).unwrap();
    assert_eq!(back.key, held.key);
    assert_eq!(back.proposal, held.proposal);
}

/// Mira with a friend link and a sheet part at `art/a.png`, sha `sha`.
fn record(sha: &str, friends: &[&str]) -> ItemRecord {
    let mut record = ItemRecord::new(
        crate::kind::KindId::new("character").unwrap(),
        crate::ids::ItemId("mira".into()),
    );
    record.parts.push(PartRef {
        slot: "sheet".into(),
        path: panel_spec::path::ProjectPath::new("art/a.png").unwrap(),
        blob: serde_json::from_value(json!({"sha256": sha, "mime_type": "image/png", "size": 1}))
            .unwrap(),
    });
    for friend in friends {
        record.refs.push(ItemRef {
            name: "friends".into(),
            kind: crate::kind::KindId::new("character").unwrap(),
            id: crate::ids::ItemId((*friend).into()),
        });
    }
    record
}

#[test]
fn links_notes_files_and_layers_merge_by_what_they_touch() {
    let fed = record("aa", &[]);
    let linked = record("aa", &["bo"]);
    let refiled = record("bb", &[]);
    let link = |add: bool| {
        let (from, link, to) = (
            MIRA.to_owned(),
            "friends".to_owned(),
            "character/bo".to_owned(),
        );
        match add {
            true => Mutation::AddLink { from, link, to },
            false => Mutation::RemoveLink { from, link, to },
        }
    };
    assert_eq!(merge(Some(&fed), Some(&fed), &link(true)), Merge::Safe);
    assert_eq!(merge(Some(&fed), Some(&linked), &link(true)), Merge::Done);
    assert_eq!(merge(Some(&fed), Some(&linked), &link(false)), Merge::Safe);
    assert_eq!(merge(Some(&fed), Some(&fed), &link(false)), Merge::Done);
    let note = Mutation::Annotate {
        item: MIRA.into(),
        note: "n".into(),
        region: None,
    };
    assert_eq!(merge(None, Some(&fed), &note), Merge::Safe);
    let asset = |path: &str| Mutation::SetAsset {
        item: MIRA.into(),
        slot: "sheet".into(),
        path: path.into(),
    };
    assert_eq!(merge(None, Some(&fed), &asset("art/a.png")), Merge::Done);
    assert_eq!(
        merge(Some(&fed), Some(&fed), &asset("art/b.png")),
        Merge::Safe
    );
    assert!(matches!(
        merge(Some(&fed), Some(&refiled), &asset("art/b.png")),
        Merge::Open(_)
    ));
    assert!(matches!(
        merge(None, Some(&fed), &asset("art/b.png")),
        Merge::Open(_)
    ));
    let layer = Mutation::AddEditLayer {
        item: MIRA.into(),
        slot: "sheet".into(),
        layer: panel_spec::slice::EditLayer {
            id: "l".into(),
            kind: panel_spec::slice::LayerKind::Strokes,
            payload: json!({"ops": []}),
            visible: true,
        },
    };
    assert_eq!(merge(Some(&fed), Some(&linked), &layer), Merge::Safe);
    assert!(matches!(
        merge(Some(&fed), Some(&refiled), &layer),
        Merge::Open(_)
    ));
    assert!(matches!(merge(None, Some(&fed), &layer), Merge::Open(_)));
    let delete = Mutation::DeleteItem { item: MIRA.into() };
    assert!(matches!(
        merge(Some(&fed), Some(&fed), &delete),
        Merge::Open(_)
    ));
    assert!(matches!(merge(Some(&fed), None, &delete), Merge::Open(_)));
}

#[test]
fn a_fed_version_is_read_back_from_a_store_on_disk() {
    let p = project();
    drawn(&p);
    let fed = version(p.store.backend(), MIRA);
    let held = held(&p.store, set("/age", json!(5)));
    assert_eq!(held.fed(&p.store).unwrap().version, fed);
    assert!(matches!(p.store.settle_held(held), Settled::Applied(_)));
}

#[test]
fn a_log_that_cannot_be_read_leaves_the_fed_version_unknown() {
    let p = project();
    drawn(&p);
    let held = held(&p.store, set("/age", json!(5)));
    let dir = p.root().join(".polywright/local/log");
    for file in crate::backend::list_files(&dir, "jsonl").unwrap() {
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
    }
    assert!(held.fed(&p.store).is_none());
}
