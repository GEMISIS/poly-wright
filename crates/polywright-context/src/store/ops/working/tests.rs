//! Working copies through the store: drawing, an agent's masked layer,
//! committing, staleness, discarding, undo and merging.

use base64::Engine;
use panel_spec::error::ErrorCode;
use panel_spec::slice::{Actor, EditLayer, LayerKind, Mutation, Origin, PartStatus};
use serde_json::{Value, json};

use super::super::super::{Envelope, Refusal, Store};
use crate::fixture_tests::{Project, agent, character, env, project, version};
use crate::item::ItemKey;
use crate::kind::KindCatalog;
use crate::log::{Entry, Prior};
use crate::query::slice_item;
use crate::working::WorkingCopy;
use crate::working::tests::png;

const MIRA: &str = "character/mira";
const SHEET: &str = "sheet";
const WHITE: [u8; 4] = [255, 255, 255, 255];
const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];

/// A project where Mira's sheet is a white 4 by 4 picture at `art/mira.png`.
fn drawn() -> Project {
    let p = project();
    character(&p.store, "mira", "Mira");
    sheet(&p, "mira", "art/mira.png", WHITE);
    p
}

/// Give `id`'s sheet a 4 by 4 picture of `color` at `path`.
fn sheet(p: &Project, id: &str, path: &str, color: [u8; 4]) {
    p.file(path, &png(4, 4, color));
    p.store
        .apply(env(Mutation::SetAsset {
            item: format!("character/{id}"),
            slot: SHEET.into(),
            path: path.into(),
        }))
        .unwrap();
}

/// A strokes payload setting the pixel `at` to `color`.
fn dot(at: [i64; 2], color: &str) -> Value {
    json!({"ops": [{"op": "set", "points": [at], "color": color}]})
}

/// `bytes` as base64.
fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// Add the layer `id` of `kind` to `item`'s sheet.
fn add(item: &str, id: &str, kind: LayerKind, payload: Value, visible: bool) -> Mutation {
    Mutation::AddEditLayer {
        item: item.into(),
        slot: SHEET.into(),
        layer: EditLayer {
            id: id.into(),
            kind,
            payload,
            visible,
        },
    }
}

/// The pixel at `x`, `y` of `store`'s composite of Mira's sheet.
fn pixel(store: &Store, x: i64, y: i64) -> [u8; 4] {
    store.composite(MIRA, SHEET).unwrap().get([x, y]).unwrap()
}

/// The code of `refusal`.
fn code(refusal: Refusal) -> ErrorCode {
    refusal.code()
}

/// The bytes of Mira's sheet now.
fn file(p: &Project) -> Vec<u8> {
    std::fs::read(p.root().join("art/mira.png")).unwrap()
}

/// Commit Mira's sheet.
fn commit() -> Mutation {
    Mutation::CommitAsset {
        item: MIRA.into(),
        slot: SHEET.into(),
    }
}

#[test]
fn a_drawing_and_a_masked_agent_layer_commit_to_a_new_file_version() {
    let p = drawn();
    let heard = p.store.subscribe();
    let v = version(p.store.backend(), MIRA);
    // The user starts a stroke layer and paints into it.
    let added = p
        .store
        .apply(env(add(
            MIRA,
            "s1",
            LayerKind::Strokes,
            json!({"ops": []}),
            true,
        )))
        .unwrap();
    assert_eq!(added.versions[MIRA], v + 1, "a layer moves the item on");
    assert_eq!(heard.try_recv().unwrap().keys, [MIRA]);
    p.store
        .apply(env(Mutation::UpdateLayer {
            item: MIRA.into(),
            slot: SHEET.into(),
            layer: "s1".into(),
            payload: dot([0, 0], "#ff0000"),
        }))
        .unwrap();
    // An agent answers a selection: a blue picture, kept to one pixel.
    let blue = png(2, 2, BLUE);
    let region = json!({"shape": "rect", "x": 2.0, "y": 2.0, "w": 1.0, "h": 1.0});
    p.store
        .apply(Envelope::new(
            add(
                MIRA,
                "a1",
                LayerKind::Image,
                json!({"base64": b64(&blue), "x": 2, "y": 2, "region": region}),
                true,
            ),
            agent("r1"),
            Origin::System,
        ))
        .unwrap();
    // A hidden layer, kept for later.
    p.store
        .apply(env(add(
            MIRA,
            "h",
            LayerKind::Strokes,
            dot([3, 0], "#00ff00"),
            false,
        )))
        .unwrap();
    let before = file(&p);
    assert_eq!(pixel(&p.store, 0, 0), RED);
    assert_eq!(pixel(&p.store, 2, 2), BLUE);
    assert_eq!(pixel(&p.store, 3, 3), WHITE, "outside the region");
    assert_eq!(pixel(&p.store, 3, 0), WHITE, "hidden");
    assert_eq!(file(&p), before, "the file is untouched");
    // The stack, as an agent reads it: the picture moved to the blob cache.
    let layers = p.store.layers(MIRA, SHEET).unwrap();
    let ids: Vec<&str> = layers.iter().map(|l| l.id.as_str()).collect();
    assert_eq!(ids, ["s1", "a1", "h"]);
    assert_eq!(layers[1].actor, agent("r1"));
    assert!(layers[1].payload.get("base64").is_none());
    let picture = p.store.layer_picture(&layers[1]).unwrap();
    assert_eq!((picture.width, picture.get([0, 0])), (2, Some(BLUE)));
    // The slice carries the copy.
    let record = p
        .store
        .backend()
        .load_item(&ItemKey::parse(MIRA).unwrap())
        .unwrap()
        .unwrap();
    let (catalog, _) = KindCatalog::with_project(p.store.backend().load_kinds().unwrap());
    let part = slice_item(
        &record,
        &catalog,
        Some(p.root()),
        &crate::kind::contracts::files::unlinked,
    )
    .parts
    .remove(0);
    let working = part.working.unwrap();
    assert_eq!(working.layers.len(), 3);
    assert!(!working.stale);
    assert_eq!(part.status, PartStatus::Made);
    // Commit.
    let v = version(p.store.backend(), MIRA);
    let committed = p.store.apply(env(commit())).unwrap();
    assert_eq!(committed.versions[MIRA], v + 1);
    let after = file(&p);
    assert_ne!(after, before);
    let saved = crate::working::decode(&after).unwrap();
    assert_eq!(saved.get([0, 0]), Some(RED));
    assert_eq!(saved.get([2, 2]), Some(BLUE));
    assert_eq!(saved.get([3, 0]), Some(WHITE));
    let old = leviath_core::mime::sha256_hex(&before);
    let new = leviath_core::mime::sha256_hex(&after);
    assert_eq!(p.store.backend().load_blob(&old).unwrap().unwrap(), before);
    let record = p
        .store
        .backend()
        .load_item(&ItemKey::parse(MIRA).unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(record.parts[0].blob.sha256, new);
    let Some(Entry::Mutation(entry)) = p.store.log().get(committed.seq.unwrap()).unwrap() else {
        panic!("a mutation entry");
    };
    let record = entry.commit.unwrap();
    assert_eq!(
        (record.old_sha256, record.new_sha256.as_str()),
        (old, new.as_str())
    );
    assert_eq!(record.layers, ["s1", "a1"]);
    // The hidden layer survives, on the new base.
    let copy = p.store.working_copy(MIRA, SHEET).unwrap().unwrap();
    assert_eq!(copy.base_sha256, new);
    assert_eq!(copy.layers.len(), 1);
    assert_eq!(copy.layers[0].id, "h");
    // Showing it and committing again leaves no copy.
    p.store
        .apply(env(Mutation::SetLayerVisibility {
            item: MIRA.into(),
            slot: SHEET.into(),
            layer: "h".into(),
            visible: true,
        }))
        .unwrap();
    let again = p.store.apply(env(commit())).unwrap();
    assert_eq!(p.store.working_copy(MIRA, SHEET).unwrap(), None);
    assert_eq!(
        crate::working::decode(&file(&p)).unwrap().get([3, 0]),
        Some(GREEN)
    );
    // Undo the last commit: the bytes and the copy come back.
    p.store
        .undo(again.seq.unwrap(), Actor::User, false)
        .unwrap();
    assert_eq!(file(&p), after);
    assert_eq!(p.store.layers(MIRA, SHEET).unwrap().len(), 1);
    // Undo the first one too.
    let first = p.store.undo(committed.seq.unwrap(), Actor::User, false);
    assert!(first.is_err(), "the copy changed since: held");
    p.store
        .undo(committed.seq.unwrap(), Actor::User, true)
        .unwrap();
    assert_eq!(file(&p), before);
    assert_eq!(p.store.layers(MIRA, SHEET).unwrap().len(), 3);
}

#[test]
fn a_commit_over_a_file_changed_outside_is_held_as_stale() {
    let p = drawn();
    p.store
        .apply(env(add(
            MIRA,
            "s",
            LayerKind::Strokes,
            dot([0, 0], "#ff0000"),
            true,
        )))
        .unwrap();
    assert!(!p.store.mark_stale_if_changed(MIRA, SHEET).unwrap());
    let original = file(&p);
    p.file("art/mira.png", &png(4, 4, GREEN));
    let heard = p.store.subscribe();
    let refused = p.store.apply(env(commit())).unwrap_err();
    assert_eq!(code(refused), ErrorCode::StaleWorkingCopy);
    // The change outside is recorded first, then the commit is held.
    let recorded = heard.try_recv().unwrap();
    assert_eq!(recorded.keys, [MIRA]);
    assert!(recorded.seq.is_some());
    assert_eq!(heard.try_recv().unwrap().keys, [MIRA]);
    assert!(p.store.working_copy(MIRA, SHEET).unwrap().unwrap().stale);
    assert_eq!(
        crate::working::decode(&file(&p)).unwrap().get([1, 1]),
        Some(GREEN)
    );
    // The watcher sees it stale too, with nothing new to say.
    assert!(p.store.mark_stale_if_changed(MIRA, SHEET).unwrap());
    assert!(heard.try_recv().is_err());
    // The slice says so.
    let record = p
        .store
        .backend()
        .load_item(&ItemKey::parse(MIRA).unwrap())
        .unwrap()
        .unwrap();
    let (catalog, _) = KindCatalog::with_project(p.store.backend().load_kinds().unwrap());
    let part = slice_item(
        &record,
        &catalog,
        Some(p.root()),
        &crate::kind::contracts::files::unlinked,
    )
    .parts
    .remove(0);
    assert!(part.working.unwrap().stale);
    assert_eq!(part.status, PartStatus::Stale);
    // Put back, it is not stale any more.
    p.file("art/mira.png", &original);
    assert!(!p.store.mark_stale_if_changed(MIRA, SHEET).unwrap());
    assert_eq!(heard.try_recv().unwrap().keys, [MIRA]);
    // A file gone is stale; so is a copy whose item is gone.
    std::fs::remove_file(p.root().join("art/mira.png")).unwrap();
    assert!(p.store.mark_stale_if_changed(MIRA, SHEET).unwrap());
    let key = ItemKey::parse(MIRA).unwrap();
    p.store
        .backend()
        .delete_item(&key, crate::backend::WriteToken::new())
        .unwrap();
    assert!(p.store.mark_stale_if_changed(MIRA, SHEET).unwrap());
    // Nothing to say for no copy, and a bad key is refused.
    assert!(
        !p.store
            .mark_stale_if_changed("character/zed", SHEET)
            .unwrap()
    );
    assert!(p.store.mark_stale_if_changed("nope", SHEET).is_err());
}

#[test]
fn undo_keeps_a_copy_stale_when_its_file_changed_under_it() {
    let p = drawn();
    let layer = |id: &str| {
        env(add(
            MIRA,
            id,
            LayerKind::Strokes,
            dot([0, 0], "#ff0000"),
            true,
        ))
    };
    p.store.apply(layer("one")).unwrap();
    let second = p.store.apply(layer("two")).unwrap();
    // The file changes; the watcher marks the copy stale (no revision).
    p.file("art/mira.png", &png(4, 4, GREEN));
    assert!(p.store.mark_stale_if_changed(MIRA, SHEET).unwrap());
    p.store
        .undo(second.seq.unwrap(), Actor::User, false)
        .unwrap();
    let copy = p.store.working_copy(MIRA, SHEET).unwrap().unwrap();
    assert_eq!(copy.layers.len(), 1);
    assert!(
        copy.stale,
        "the badge stays: the file is not the copy's base"
    );
}

#[test]
fn a_discarded_copy_comes_back_on_undo() {
    let p = drawn();
    for (id, visible) in [("a", true), ("b", false)] {
        p.store
            .apply(env(add(
                MIRA,
                id,
                LayerKind::Strokes,
                dot([0, 0], "#ff0000"),
                visible,
            )))
            .unwrap();
    }
    let discard = Mutation::DiscardWorkingCopy {
        item: MIRA.into(),
        slot: SHEET.into(),
    };
    let done = p.store.apply(env(discard.clone())).unwrap();
    assert_eq!(p.store.working_copy(MIRA, SHEET).unwrap(), None);
    assert_eq!(pixel(&p.store, 0, 0), WHITE);
    // Discarding nothing writes nothing.
    assert_eq!(p.store.apply(env(discard)).unwrap().seq, None);
    p.store.undo(done.seq.unwrap(), Actor::User, false).unwrap();
    assert_eq!(p.store.layers(MIRA, SHEET).unwrap().len(), 2);
    assert_eq!(pixel(&p.store, 0, 0), RED);
}

#[test]
fn layers_are_removed_and_hidden() {
    let p = drawn();
    p.store
        .apply(env(add(
            MIRA,
            "a",
            LayerKind::Strokes,
            dot([0, 0], "#ff0000"),
            true,
        )))
        .unwrap();
    let hide = p
        .store
        .apply(env(Mutation::SetLayerVisibility {
            item: MIRA.into(),
            slot: SHEET.into(),
            layer: "a".into(),
            visible: false,
        }))
        .unwrap();
    assert_eq!(pixel(&p.store, 0, 0), WHITE);
    p.store.undo(hide.seq.unwrap(), Actor::User, false).unwrap();
    assert_eq!(pixel(&p.store, 0, 0), RED);
    p.store
        .apply(env(Mutation::RemoveLayer {
            item: MIRA.into(),
            slot: SHEET.into(),
            layer: "a".into(),
        }))
        .unwrap();
    assert!(p.store.layers(MIRA, SHEET).unwrap().is_empty());
    // A commit with no layer showing writes nothing.
    assert_eq!(p.store.apply(env(commit())).unwrap().seq, None);
    // Masks and transforms take effect too.
    p.store
        .apply(env(add(
            MIRA,
            "b",
            LayerKind::Strokes,
            dot([0, 0], "#ff0000"),
            true,
        )))
        .unwrap();
    let flip = json!({"op": "flip_h"});
    p.store
        .apply(env(add(MIRA, "t", LayerKind::TransformOp, flip, true)))
        .unwrap();
    assert_eq!(pixel(&p.store, 3, 0), RED);
    let mask = json!({"region": {"shape": "rect", "x": 0.0, "y": 0.0, "w": 1.0, "h": 1.0}});
    p.store
        .apply(env(add(MIRA, "m", LayerKind::Mask, mask, true)))
        .unwrap();
    assert_eq!(pixel(&p.store, 3, 0), WHITE);
}

#[test]
fn bad_layer_changes_are_refused() {
    let p = drawn();
    let refused = |m: Mutation| code(p.store.apply(env(m)).unwrap_err());
    let strokes = |id: &str, payload: Value| add(MIRA, id, LayerKind::Strokes, payload, true);
    let image = |payload: Value| add(MIRA, "i", LayerKind::Image, payload, true);
    // No working copy yet.
    for m in [
        Mutation::UpdateLayer {
            item: MIRA.into(),
            slot: SHEET.into(),
            layer: "a".into(),
            payload: json!({"ops": []}),
        },
        commit(),
    ] {
        assert_eq!(refused(m), ErrorCode::BindingUnresolvable);
    }
    // No file in the slot; a file not there.
    assert_eq!(
        refused(Mutation::AddEditLayer {
            item: MIRA.into(),
            slot: "extras".into(),
            layer: EditLayer {
                id: "a".into(),
                kind: LayerKind::Strokes,
                payload: json!({"ops": []}),
                visible: true,
            },
        }),
        ErrorCode::AssetUnavailable
    );
    std::fs::remove_file(p.root().join("art/mira.png")).unwrap();
    assert_eq!(
        refused(strokes("a", json!({"ops": []}))),
        ErrorCode::AssetUnavailable
    );
    assert_eq!(
        code(p.store.composite(MIRA, SHEET).unwrap_err()),
        ErrorCode::AssetUnavailable
    );
    p.file("art/mira.png", &png(4, 4, WHITE));
    // Payloads that are not what their kind holds.
    for m in [
        strokes("", json!({"ops": []})),
        strokes("a", json!(3)),
        image(json!({"x": 1})),
        image(json!({"base64": "!!"})),
        image(json!({"base64": b64(b"not a picture")})),
        image(json!({"blob": "0".repeat(64)})),
        image(json!({"blob": "f", "x": "left"})),
        add(MIRA, "m", LayerKind::Mask, json!({}), true),
        add(
            MIRA,
            "m",
            LayerKind::Mask,
            json!({"region": {"shape": "point", "x": 1.0, "y": 1.0}}),
            true,
        ),
        add(
            MIRA,
            "t",
            LayerKind::TransformOp,
            json!({"op": "spin"}),
            true,
        ),
    ] {
        let got = refused(m.clone());
        assert!(
            matches!(
                got,
                ErrorCode::SchemaViolation | ErrorCode::AssetUnavailable
            ),
            "{m:?}: {got:?}"
        );
    }
    p.store
        .apply(env(strokes("a", json!({"ops": []}))))
        .unwrap();
    assert_eq!(
        refused(strokes("a", json!({"ops": []}))),
        ErrorCode::SchemaViolation
    );
    let update = Mutation::UpdateLayer {
        item: MIRA.into(),
        slot: SHEET.into(),
        layer: "a".into(),
        payload: json!(3),
    };
    assert_eq!(refused(update), ErrorCode::SchemaViolation);
    let elsewhere = Mutation::CommitAsset {
        item: MIRA.into(),
        slot: "extras".into(),
    };
    assert_eq!(refused(elsewhere), ErrorCode::AssetUnavailable);
    let unknown = refused(Mutation::RemoveLayer {
        item: MIRA.into(),
        slot: SHEET.into(),
        layer: "b".into(),
    });
    assert_eq!(unknown, ErrorCode::BindingUnresolvable);
    // A sheet that is no picture can't be shown or committed.
    p.file("art/mira.png", b"not a picture");
    let key = ItemKey::parse(MIRA).unwrap();
    let mut copy = p
        .store
        .backend()
        .load_working(&key, SHEET)
        .unwrap()
        .unwrap();
    copy.base_sha256 = leviath_core::mime::sha256_hex(b"not a picture");
    p.store
        .backend()
        .write_working(&key, SHEET, Some(&copy), crate::backend::WriteToken::new())
        .unwrap();
    assert_eq!(
        code(p.store.composite(MIRA, SHEET).unwrap_err()),
        ErrorCode::AssetUnavailable
    );
    assert_eq!(refused(commit()), ErrorCode::AssetUnavailable);
    // An image layer whose picture left the cache, or that names none.
    p.file("art/mira.png", &png(4, 4, WHITE));
    copy.base_sha256 = leviath_core::mime::sha256_hex(&png(4, 4, WHITE));
    copy.layers[0].kind = LayerKind::Image;
    p.store
        .backend()
        .write_working(&key, SHEET, Some(&copy), crate::backend::WriteToken::new())
        .unwrap();
    assert_eq!(
        code(p.store.composite(MIRA, SHEET).unwrap_err()),
        ErrorCode::AssetUnavailable
    );
    copy.layers[0].payload = json!({"blob": "0".repeat(64)});
    p.store
        .backend()
        .write_working(&key, SHEET, Some(&copy), crate::backend::WriteToken::new())
        .unwrap();
    assert_eq!(
        code(p.store.composite(MIRA, SHEET).unwrap_err()),
        ErrorCode::AssetUnavailable
    );
    // Reads of what is not there.
    assert!(p.store.composite("character/zed", SHEET).is_err());
    assert!(p.store.layers("character/zed", SHEET).is_err());
    character(&p.store, "tomas", "Tomas");
    assert!(p.store.layers("character/tomas", SHEET).unwrap().is_empty());
    assert!(p.store.composite("character/tomas", SHEET).is_err());
}

#[test]
fn a_composite_without_a_copy_is_the_file() {
    let p = drawn();
    assert_eq!(pixel(&p.store, 1, 1), WHITE);
    assert_eq!(p.store.working_copy(MIRA, SHEET).unwrap(), None);
}

#[test]
fn undoing_a_commit_after_the_file_changed_is_refused() {
    let p = drawn();
    p.store
        .apply(env(add(
            MIRA,
            "a",
            LayerKind::Strokes,
            dot([0, 0], "#ff0000"),
            true,
        )))
        .unwrap();
    let before = file(&p);
    let done = p.store.apply(env(commit())).unwrap();
    p.file("art/mira.png", &png(4, 4, GREEN));
    let seq = done.seq.unwrap();
    assert_eq!(
        code(p.store.undo(seq, Actor::User, false).unwrap_err()),
        ErrorCode::StaleWorkingCopy
    );
    // With the old bytes gone from the cache, even forcing can't.
    let old = leviath_core::mime::sha256_hex(&before);
    let blob = p.root().join(".polywright/local/blobs").join(&old);
    std::fs::remove_file(blob).unwrap();
    assert_eq!(
        code(p.store.undo(seq, Actor::User, true).unwrap_err()),
        ErrorCode::AssetUnavailable
    );
}

#[test]
fn undo_refuses_priors_that_name_nothing() {
    let p = drawn();
    let bad = |prior: Prior| {
        p.store
            .log()
            .append(|seq, at| {
                Entry::Mutation(Box::new(crate::log::MutationEntry {
                    seq,
                    at,
                    actor: Actor::User,
                    origin: Origin::System,
                    mutation: commit(),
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
    let working = bad(Prior::Working {
        key: "nope".into(),
        slot: SHEET.into(),
        copy: None,
        after_rev: None,
    });
    assert!(p.store.undo(working, Actor::User, true).is_err());
    let file = bad(Prior::File {
        path: "../x".into(),
        sha256: String::new(),
        after_sha256: String::new(),
        existed: true,
    });
    assert!(p.store.undo(file, Actor::User, true).is_err());
    // Removing a copy that is already gone.
    let gone = bad(Prior::Working {
        key: MIRA.into(),
        slot: SHEET.into(),
        copy: None,
        after_rev: None,
    });
    p.store.undo(gone, Actor::User, false).unwrap();
    // A copy put back alone takes its flag from the file now, and one
    // whose slot has no file is stale.
    let base =
        leviath_core::mime::sha256_hex(&std::fs::read(p.root().join("art/mira.png")).unwrap());
    for (slot, stale) in [(SHEET, false), ("extras", true)] {
        let alone = bad(Prior::Working {
            key: MIRA.into(),
            slot: slot.into(),
            copy: Some(Box::new(WorkingCopy {
                stale: !stale,
                ..WorkingCopy::over(&base)
            })),
            after_rev: None,
        });
        p.store.undo(alone, Actor::User, true).unwrap();
        let copy = p.store.working_copy(MIRA, slot).unwrap().unwrap();
        assert_eq!(copy.stale, stale, "{slot}");
    }
    let item = crate::log::Prior::Working {
        key: MIRA.into(),
        slot: SHEET.into(),
        copy: Some(Box::new(WorkingCopy::default())),
        after_rev: None,
    };
    assert_eq!(item.item(MIRA), None);
}

#[test]
fn merging_moves_the_duplicates_copies_onto_the_survivor() {
    let p = drawn();
    // Tomas's sheet is the same picture, Ana's another one.
    character(&p.store, "tomas", "Tomas");
    sheet(&p, "tomas", "art/tomas.png", WHITE);
    character(&p.store, "ana", "Ana");
    sheet(&p, "ana", "art/ana.png", GREEN);
    let tomas = "character/tomas";
    for (item, id) in [(MIRA, "a"), (tomas, "a"), (tomas, "b")] {
        p.store
            .apply(env(add(
                item,
                id,
                LayerKind::Strokes,
                dot([0, 0], "#ff0000"),
                true,
            )))
            .unwrap();
    }
    let merged = p
        .store
        .apply(env(Mutation::MergeItems {
            survivor: MIRA.into(),
            duplicate: tomas.into(),
        }))
        .unwrap();
    assert!(merged.kept_working.is_empty());
    let ids: Vec<String> = p
        .store
        .layers(MIRA, SHEET)
        .unwrap()
        .into_iter()
        .map(|l| l.id)
        .collect();
    assert_eq!(ids, ["a", "a-tomas", "b"]);
    assert_eq!(
        p.store
            .backend()
            .load_working(&ItemKey::parse(tomas).unwrap(), SHEET)
            .unwrap(),
        None
    );
    // Undo puts both back.
    p.store
        .undo(merged.seq.unwrap(), Actor::User, false)
        .unwrap();
    assert_eq!(p.store.layers(tomas, SHEET).unwrap().len(), 2);
    assert_eq!(p.store.layers(MIRA, SHEET).unwrap().len(), 1);
    // A copy over another picture stays on the duplicate, reported.
    p.store
        .apply(env(add(
            "character/ana",
            "c",
            LayerKind::Strokes,
            dot([0, 0], "#ff0000"),
            true,
        )))
        .unwrap();
    let merged = p
        .store
        .apply(env(Mutation::MergeItems {
            survivor: MIRA.into(),
            duplicate: "character/ana".into(),
        }))
        .unwrap();
    assert_eq!(merged.kept_working, ["character/ana#sheet"]);
    // A survivor without a copy takes the duplicate's whole.
    p.store
        .apply(env(Mutation::DiscardWorkingCopy {
            item: MIRA.into(),
            slot: SHEET.into(),
        }))
        .unwrap();
    p.store
        .apply(env(Mutation::MergeItems {
            survivor: MIRA.into(),
            duplicate: tomas.into(),
        }))
        .unwrap();
    assert_eq!(p.store.layers(MIRA, SHEET).unwrap().len(), 2);
}

#[test]
fn a_slot_whose_first_file_is_an_index_shows_its_picture() {
    use crate::item::PartRef;
    use crate::testing::Seed;
    use panel_spec::path::ProjectPath;

    let p = project();
    character(&p.store, "mira", "Mira");
    p.file("art/mira.json", br#"{"frames": 1}"#);
    p.file("art/mira.png", &png(4, 4, RED));
    let key = ItemKey::parse(MIRA).unwrap();
    let mut record = p.store.backend().load_item(&key).unwrap().unwrap();
    let registry = leviath_core::mime::MimeRegistry::builtin();
    for (path, bytes) in [
        ("art/mira.json", br#"{"frames": 1}"#.to_vec()),
        ("art/mira.png", png(4, 4, RED)),
    ] {
        let path = ProjectPath::new(path).unwrap();
        record
            .parts
            .push(PartRef::detect("extras", path, bytes, &registry));
    }
    p.store.backend().save_item(&record).unwrap();
    let picture = p.store.composite(MIRA, "extras").unwrap();
    assert_eq!((picture.width, picture.height), (4, 4));
}

/// Mira with three tiles in her `extras` slot: red, blue, green files.
fn tiled() -> Project {
    use crate::item::PartRef;
    use crate::testing::Seed;
    use panel_spec::path::ProjectPath;

    let p = project();
    character(&p.store, "mira", "Mira");
    let key = ItemKey::parse(MIRA).unwrap();
    let mut record = p.store.backend().load_item(&key).unwrap().unwrap();
    let registry = leviath_core::mime::MimeRegistry::builtin();
    for (path, color) in [
        ("art/a.png", RED),
        ("art/b.png", BLUE),
        ("art/c.png", GREEN),
    ] {
        let bytes = png(4, 4, color);
        p.file(path, &bytes);
        let path = ProjectPath::new(path).unwrap();
        record
            .parts
            .push(PartRef::detect("extras", path, bytes, &registry));
    }
    p.store.backend().save_item(&record).unwrap();
    p
}

#[test]
fn each_file_of_a_slot_that_holds_many_is_edited_on_its_own() {
    let p = tiled();
    let second = || "extras#2".to_owned();
    // Each file by its address; the slot alone is its first.
    assert_eq!(
        p.store.composite(MIRA, "extras").unwrap().get([0, 0]),
        Some(RED)
    );
    assert_eq!(
        p.store.composite(MIRA, &second()).unwrap().get([0, 0]),
        Some(BLUE)
    );
    assert_eq!(
        p.store.composite(MIRA, "extras#3").unwrap().get([0, 0]),
        Some(GREEN)
    );
    assert!(p.store.composite(MIRA, "extras#4").is_err());
    // A layer on the second file is the second file's working copy alone.
    p.store
        .apply(env(Mutation::AddEditLayer {
            item: MIRA.into(),
            slot: second(),
            layer: EditLayer {
                id: "s1".into(),
                kind: LayerKind::Strokes,
                payload: dot([0, 0], "#ff0000"),
                visible: true,
            },
        }))
        .unwrap();
    assert_eq!(
        p.store.composite(MIRA, &second()).unwrap().get([0, 0]),
        Some(RED)
    );
    assert!(p.store.working_copy(MIRA, "extras").unwrap().is_none());
    let key = ItemKey::parse(MIRA).unwrap();
    let record = p.store.backend().load_item(&key).unwrap().unwrap();
    let catalog = p.store.catalog().unwrap();
    let shown = slice_item(
        &record,
        &catalog,
        Some(p.root()),
        &crate::kind::contracts::files::unlinked,
    );
    let layers: Vec<usize> = shown
        .parts
        .iter()
        .map(|part| {
            part.working
                .as_ref()
                .map_or(0, |working| working.layers.len())
        })
        .collect();
    assert_eq!(layers, [0, 1, 0]);
    // Saving writes the second file, and the slot keeps its name.
    let before_a = std::fs::read(p.root().join("art/a.png")).unwrap();
    let before_b = std::fs::read(p.root().join("art/b.png")).unwrap();
    let saved = p
        .store
        .apply(env(Mutation::CommitAsset {
            item: MIRA.into(),
            slot: second(),
        }))
        .unwrap();
    assert_eq!(std::fs::read(p.root().join("art/a.png")).unwrap(), before_a);
    assert_ne!(std::fs::read(p.root().join("art/b.png")).unwrap(), before_b);
    let record = p.store.backend().load_item(&key).unwrap().unwrap();
    assert!(record.parts.iter().all(|part| part.slot == "extras"));
    assert!(p.store.working_copy(MIRA, &second()).unwrap().is_none());
    // Undone, the second file is as it was.
    p.store
        .undo(saved.seq.unwrap(), Actor::User, false)
        .unwrap();
    assert_eq!(std::fs::read(p.root().join("art/b.png")).unwrap(), before_b);
}

/// Mira's `extras` slot as live run 9's sprites keep it: the frame index
/// first, naming the sheet, then the sheet, a white 4 by 4 picture.
fn indexed() -> Project {
    use crate::item::PartRef;
    use crate::testing::Seed;
    use panel_spec::path::ProjectPath;

    let p = project();
    character(&p.store, "mira", "Mira");
    let key = ItemKey::parse(MIRA).unwrap();
    let mut record = p.store.backend().load_item(&key).unwrap().unwrap();
    let registry = leviath_core::mime::MimeRegistry::builtin();
    let index = br#"{"sheet": "mira.png", "frames": 1}"#.to_vec();
    for (path, bytes) in [("art/mira.json", index), ("art/mira.png", png(4, 4, WHITE))] {
        p.file(path, &bytes);
        let path = ProjectPath::new(path).unwrap();
        record
            .parts
            .push(PartRef::detect("extras", path, bytes, &registry));
    }
    p.store.backend().save_item(&record).unwrap();
    p
}

#[test]
fn undoing_a_save_of_a_sheet_behind_its_index_leaves_the_copy_current() {
    let p = indexed();
    let strokes = Mutation::AddEditLayer {
        item: MIRA.into(),
        slot: "extras".into(),
        layer: EditLayer {
            id: "s1".into(),
            kind: LayerKind::Strokes,
            payload: dot([0, 0], "#ff0000"),
            visible: true,
        },
    };
    p.store.apply(env(strokes)).unwrap();
    // Neither the watcher nor the conflict check calls the copy stale: its
    // base is the sheet, not the index before it.
    assert!(!p.store.mark_stale_if_changed(MIRA, "extras").unwrap());
    assert!(p.store.stale_conflict(MIRA, "extras").is_none());
    let saved = p
        .store
        .apply(env(Mutation::CommitAsset {
            item: MIRA.into(),
            slot: "extras".into(),
        }))
        .unwrap();
    p.store
        .undo(saved.seq.unwrap(), Actor::User, false)
        .unwrap();
    let copy = p.store.working_copy(MIRA, "extras").unwrap().unwrap();
    assert_eq!(copy.layers.len(), 1, "the strokes are back");
    assert!(
        !copy.stale,
        "the file is the copy's base again, so Save is not held"
    );
    assert!(p.store.stale_conflict(MIRA, "extras").is_none());
    assert!(!p.store.mark_stale_if_changed(MIRA, "extras").unwrap());
}
