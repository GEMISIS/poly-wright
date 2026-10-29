//! Undoing a run of changes one after another, newest first: each undo
//! puts back what its entry left, so the one before it can be undone in
//! turn, while a change made since and still in effect is held.

use panel_spec::slice::{Actor, EditLayer, LayerKind, Mutation};
use serde_json::{Value, json};

use crate::fixture_tests::{Project, character, env, project};
use crate::item::{ItemKey, ItemRecord};
use crate::store::{Applied, Refusal, Store};
use crate::working::tests::png;

const MIRA: &str = "character/mira";
const ODA: &str = "character/oda";

/// Set `item`'s role to `role`.
fn role(store: &Store, item: &str, role: &str) -> u64 {
    let applied = store
        .apply(env(Mutation::SetField {
            item: item.into(),
            path: "/role".into(),
            value: json!(role),
        }))
        .unwrap();
    applied.seq.unwrap()
}

/// `item`'s record now.
fn record(store: &Store, item: &str) -> ItemRecord {
    let key = ItemKey::parse(item).unwrap();
    store.backend().load_item(&key).unwrap().unwrap()
}

/// `item`'s role now.
fn role_of(store: &Store, item: &str) -> Option<Value> {
    record(store, item).fields.get("role").cloned()
}

/// Undo `seq` as the user, unforced.
fn undo(store: &Store, seq: u64) -> Result<Applied, Refusal> {
    store.undo(seq, Actor::User, false)
}

/// A project with Mira and Oda.
fn cast() -> Project {
    let p = project();
    character(&p.store, "mira", "Mira");
    character(&p.store, "oda", "Oda");
    p
}

#[test]
fn a_chain_of_changes_undoes_newest_first_back_to_the_start() {
    let p = cast();
    let store = &p.store;
    let seqs: Vec<u64> = ["a", "b", "c", "d"]
        .iter()
        .map(|r| role(store, MIRA, r))
        .collect();
    for (seq, left) in seqs.iter().rev().zip(["c", "b", "a"]) {
        undo(store, *seq).unwrap();
        assert_eq!(role_of(store, MIRA), Some(json!(left)));
    }
    undo(store, seqs[0]).unwrap();
    assert_eq!(role_of(store, MIRA), None);
}

#[test]
fn interleaved_items_undo_in_any_order_each_newest_first() {
    let p = cast();
    let store = &p.store;
    let m1 = role(store, MIRA, "m1");
    let o1 = role(store, ODA, "o1");
    let m2 = role(store, MIRA, "m2");
    let o2 = role(store, ODA, "o2");
    let m3 = role(store, MIRA, "m3");
    undo(store, o2).unwrap();
    undo(store, m3).unwrap();
    undo(store, m2).unwrap();
    assert_eq!(role_of(store, MIRA), Some(json!("m1")));
    undo(store, o1).unwrap();
    undo(store, m1).unwrap();
    assert_eq!(role_of(store, MIRA), None);
    assert_eq!(role_of(store, ODA), None);
}

#[test]
fn a_change_made_since_and_still_in_effect_is_held() {
    let p = cast();
    let store = &p.store;
    let first = role(store, MIRA, "a");
    let second = role(store, MIRA, "b");
    undo(store, second).unwrap();
    // A new change after the undo: undoing the first would lose it.
    role(store, MIRA, "c");
    let held = undo(store, first).unwrap_err();
    assert!(matches!(held, Refusal::Held { .. }), "{held:?}");
    assert_eq!(role_of(store, MIRA), Some(json!("c")));
}

#[test]
fn a_redone_change_holds_the_one_before_it_until_undone_again() {
    let p = cast();
    let store = &p.store;
    let first = role(store, MIRA, "a");
    let second = role(store, MIRA, "b");
    let undone = undo(store, second).unwrap().seq.unwrap();
    // Undoing the undo is a redo: "b" is back, so "a" can't be undone.
    let redone = undo(store, undone).unwrap().seq.unwrap();
    assert_eq!(role_of(store, MIRA), Some(json!("b")));
    let held = undo(store, first).unwrap_err();
    assert!(matches!(held, Refusal::Held { .. }), "{held:?}");
    // Undoing the redo, or the second change itself again, frees it.
    undo(store, redone).unwrap();
    undo(store, first).unwrap();
    assert_eq!(role_of(store, MIRA), None);
}

#[test]
fn the_second_change_undone_again_after_a_redo_frees_the_first() {
    let p = cast();
    let store = &p.store;
    let first = role(store, MIRA, "a");
    let second = role(store, MIRA, "b");
    let undone = undo(store, second).unwrap().seq.unwrap();
    undo(store, undone).unwrap();
    // The second change is in effect again, so it undoes again.
    undo(store, second).unwrap();
    undo(store, first).unwrap();
    assert_eq!(role_of(store, MIRA), None);
}

/// Mira with a 4 by 4 white sheet at `art/mira.png`.
fn drawn() -> Project {
    let p = cast();
    p.file("art/mira.png", &png(4, 4, [255, 255, 255, 255]));
    p.store
        .apply(env(Mutation::SetAsset {
            item: MIRA.into(),
            slot: "sheet".into(),
            path: "art/mira.png".into(),
        }))
        .unwrap();
    p
}

/// Add a stroke layer `id` to Mira's sheet painting the pixel `at` red.
fn stroke(store: &Store, id: &str, at: [i64; 2]) -> u64 {
    let ops = json!({"ops": [{"op": "set", "points": [at], "color": "#ff0000"}]});
    let applied = store
        .apply(env(Mutation::AddEditLayer {
            item: MIRA.into(),
            slot: "sheet".into(),
            layer: EditLayer {
                id: id.into(),
                kind: LayerKind::Strokes,
                payload: ops,
                visible: true,
            },
        }))
        .unwrap();
    applied.seq.unwrap()
}

/// The ids of the layers of Mira's working copy now.
fn layers(store: &Store) -> Vec<String> {
    let key = ItemKey::parse(MIRA).unwrap();
    let copy = store.backend().load_working(&key, "sheet").unwrap();
    copy.map(|c| c.layers.into_iter().map(|l| l.id).collect())
        .unwrap_or_default()
}

#[test]
fn strokes_undo_one_after_another() {
    let p = drawn();
    let store = &p.store;
    let s1 = stroke(store, "s1", [0, 0]);
    let s2 = stroke(store, "s2", [1, 0]);
    let s3 = stroke(store, "s3", [2, 0]);
    undo(store, s3).unwrap();
    undo(store, s2).unwrap();
    assert_eq!(layers(store), ["s1"]);
    undo(store, s1).unwrap();
    assert!(layers(store).is_empty());
}

#[test]
fn a_stroke_left_after_the_one_undone_holds_the_one_before() {
    let p = drawn();
    let store = &p.store;
    let s1 = stroke(store, "s1", [0, 0]);
    let s2 = stroke(store, "s2", [1, 0]);
    undo(store, s2).unwrap();
    stroke(store, "s3", [2, 0]);
    let held = undo(store, s1).unwrap_err();
    assert!(matches!(held, Refusal::Held { .. }), "{held:?}");
    assert_eq!(layers(store), ["s1", "s3"]);
}

#[test]
fn a_saved_drawing_undoes_back_through_its_strokes() {
    let p = drawn();
    let store = &p.store;
    let before = std::fs::read(p.root().join("art/mira.png")).unwrap();
    let s1 = stroke(store, "s1", [0, 0]);
    let s2 = stroke(store, "s2", [1, 0]);
    let saved = store
        .apply(env(Mutation::CommitAsset {
            item: MIRA.into(),
            slot: "sheet".into(),
        }))
        .unwrap()
        .seq
        .unwrap();
    assert_ne!(
        std::fs::read(p.root().join("art/mira.png")).unwrap(),
        before
    );
    undo(store, saved).unwrap();
    undo(store, s2).unwrap();
    undo(store, s1).unwrap();
    assert!(layers(store).is_empty());
    assert_eq!(
        std::fs::read(p.root().join("art/mira.png")).unwrap(),
        before
    );
}

/// Mira, her values in `data/character/mira.json`.
fn valued() -> Project {
    let p = cast();
    p.file("data/character/mira.json", b"{\n  \"age\": 30\n}\n");
    p.store
        .apply(env(Mutation::SetAsset {
            item: MIRA.into(),
            slot: crate::bound::VALUES_SLOT.into(),
            path: "data/character/mira.json".into(),
        }))
        .unwrap();
    p
}

#[test]
fn values_set_in_a_part_undo_one_after_another() {
    let p = valued();
    let store = &p.store;
    let set = |age: i64| {
        let applied = store.apply(env(Mutation::SetPartValue {
            item: MIRA.into(),
            slot: crate::bound::VALUES_SLOT.into(),
            path: "/age".into(),
            value: json!(age),
        }));
        applied.unwrap().seq.unwrap()
    };
    let fields = record(store, MIRA).fields;
    let seqs = [set(31), set(32), set(33)];
    for seq in seqs.iter().rev() {
        undo(store, *seq).unwrap();
    }
    let text = std::fs::read_to_string(p.root().join("data/character/mira.json")).unwrap();
    assert!(text.contains("30"), "{text}");
    assert_eq!(record(store, MIRA).fields, fields);
}

#[test]
fn a_record_changed_outside_the_log_holds_its_undo() {
    let p = drawn();
    let store = &p.store;
    let token = crate::backend::WriteToken::new;
    let key = ItemKey::parse(MIRA).unwrap();
    // The last change to the item, then a write the log never saw.
    let set = role(store, MIRA, "a");
    let mut moved = record(store, MIRA);
    moved.version += 1;
    store.backend().write_item(&moved, token()).unwrap();
    let held = undo(store, set).unwrap_err();
    assert!(matches!(held, Refusal::Held { .. }), "{held:?}");
    // A later change that started from that unseen version holds it too.
    role(store, MIRA, "b");
    let held = undo(store, set).unwrap_err();
    assert!(matches!(held, Refusal::Held { .. }), "{held:?}");
    // The same for a working copy.
    let drew = stroke(store, "s1", [0, 0]);
    let mut copy = store
        .backend()
        .load_working(&key, "sheet")
        .unwrap()
        .unwrap();
    copy.rev += 1;
    store
        .backend()
        .write_working(&key, "sheet", Some(&copy), token())
        .unwrap();
    let held = undo(store, drew).unwrap_err();
    assert!(matches!(held, Refusal::Held { .. }), "{held:?}");
    stroke(store, "s2", [1, 0]);
    let held = undo(store, drew).unwrap_err();
    assert!(matches!(held, Refusal::Held { .. }), "{held:?}");
}

/// Make the log's older entries unreadable: a month that is a folder.
/// The entry asked for still reads, being in a newer month.
fn break_older_months(p: &Project) {
    let log = p
        .root()
        .join(crate::MARKER_DIR)
        .join(crate::backend::LOG_DIR);
    std::fs::create_dir_all(log.join("0000-00.jsonl")).unwrap();
}

#[test]
fn a_log_that_cannot_be_read_since_fails_the_undo_instead_of_guessing() {
    let p = drawn();
    let store = &p.store;
    let first = role(store, MIRA, "a");
    role(store, MIRA, "b");
    let drew = stroke(store, "s1", [0, 0]);
    let key = ItemKey::parse(MIRA).unwrap();
    let mut copy = store
        .backend()
        .load_working(&key, "sheet")
        .unwrap()
        .unwrap();
    copy.rev += 1;
    let token = crate::backend::WriteToken::new;
    store
        .backend()
        .write_working(&key, "sheet", Some(&copy), token())
        .unwrap();
    break_older_months(&p);
    for seq in [first, drew] {
        let failed = undo(store, seq).unwrap_err();
        assert!(!matches!(failed, Refusal::Held { .. }), "{failed:?}");
    }
}

#[test]
fn kind_changes_undo_one_after_another_and_a_newer_one_holds() {
    let p = cast();
    let store = &p.store;
    let register = |description: &str| {
        let applied = store.apply(env(Mutation::RegisterType {
            kind: "prop".into(),
            definition: json!({"name": "Prop", "description": description}),
        }));
        applied.unwrap().seq.unwrap()
    };
    let made = register("a");
    let seqs = [register("b"), register("c")];
    for seq in seqs.iter().rev() {
        undo(store, *seq).unwrap();
    }
    let kind = crate::kind::KindId::new("prop").unwrap();
    let def = store.backend().load_kind_record(&kind).unwrap().unwrap();
    assert_eq!(def.description, "a");
    // A newer change still in effect holds the one before it.
    register("d");
    let held = undo(store, made).unwrap_err();
    assert!(held.to_string().contains("changed since"), "{held}");
}
