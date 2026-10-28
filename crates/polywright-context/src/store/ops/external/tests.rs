//! External edits, rebasing and forking stale working copies, through the
//! store.

use leviath_core::mime::sha256_hex;
use panel_spec::error::ErrorCode;
use panel_spec::raster::Raster;
use panel_spec::slice::{Actor, EditLayer, LayerKind, Mutation, Origin};
use serde_json::json;

use super::split_path;
use crate::fixture_tests::{Project, drawn, env, project, version};
use crate::item::ItemKey;
use crate::store::{Envelope, Refusal};
use crate::working::decode;
use crate::working::tests::png;

const MIRA: &str = "character/mira";
const SHEET: &str = "sheet";
const PATH: &str = "art/mira.png";
const WHITE: [u8; 4] = [255, 255, 255, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

/// The watcher's edit of Mira's sheet to `bytes`.
fn edit(bytes: &[u8]) -> Envelope {
    Envelope::new(
        Mutation::ExternalEdit {
            item: MIRA.into(),
            path: PATH.into(),
            sha256: sha256_hex(bytes),
        },
        Actor::External,
        Origin::Watcher,
    )
}

/// The code of `result`'s refusal.
fn refused<T: std::fmt::Debug>(result: Result<T, Refusal>) -> ErrorCode {
    result.unwrap_err().code()
}

/// Mira's sheet's recorded SHA-256.
fn recorded(p: &Project) -> String {
    let key = ItemKey::parse(MIRA).unwrap();
    let record = p.store.backend().load_item(&key).unwrap().unwrap();
    record.parts[0].blob.sha256.clone()
}

#[test]
fn an_external_edit_takes_the_file_and_leaves_the_copy_stale() {
    let p = project();
    drawn(&p);
    let v = version(p.store.backend(), MIRA);
    let blue = png(4, 4, BLUE);
    p.file(PATH, &blue);
    let applied = p.store.apply(edit(&blue)).unwrap();
    assert!(applied.seq.is_some());
    assert_eq!(applied.versions[MIRA], v + 1);
    assert_eq!(recorded(&p), sha256_hex(&blue));
    let copy = p.store.working_copy(MIRA, SHEET).unwrap().unwrap();
    assert!(copy.stale);
    // Explained now: nothing more to write.
    assert_eq!(p.store.apply(edit(&blue)).unwrap().seq, None);
    // Undoing it is refused: change the file back instead.
    let undo = p.store.undo(applied.seq.unwrap(), Actor::User, false);
    assert_eq!(refused(undo), ErrorCode::MutationNotPermitted);
}

#[test]
fn an_external_edit_without_a_copy_only_takes_the_file() {
    let p = project();
    drawn(&p);
    p.store
        .apply(env(Mutation::DiscardWorkingCopy {
            item: MIRA.into(),
            slot: SHEET.into(),
        }))
        .unwrap();
    let blue = png(4, 4, BLUE);
    p.file(PATH, &blue);
    p.store.apply(edit(&blue)).unwrap();
    assert!(p.store.working_copy(MIRA, SHEET).unwrap().is_none());
}

#[test]
fn an_external_edit_is_refused_for_others_and_for_what_is_not_there() {
    let p = project();
    drawn(&p);
    let blue = png(4, 4, BLUE);
    p.file(PATH, &blue);
    let mut by_user = edit(&blue);
    by_user.actor = Actor::User;
    assert_eq!(
        refused(p.store.apply(by_user)),
        ErrorCode::MutationNotPermitted
    );
    let elsewhere = Envelope::new(
        Mutation::ExternalEdit {
            item: MIRA.into(),
            path: "art/other.png".into(),
            sha256: "x".into(),
        },
        Actor::System,
        Origin::System,
    );
    assert_eq!(
        refused(p.store.apply(elsewhere)),
        ErrorCode::AssetUnavailable
    );
    // It changed again since the watcher looked.
    let refusal = p.store.apply(edit(b"something else")).unwrap_err();
    assert!(matches!(refusal, Refusal::Failed { .. }), "{refusal:?}");
    std::fs::remove_file(p.root().join(PATH)).unwrap();
    assert_eq!(
        refused(p.store.apply(edit(&blue))),
        ErrorCode::AssetUnavailable
    );
}

#[test]
fn a_rebase_moves_the_copy_onto_the_new_file() {
    let p = project();
    drawn(&p);
    let blue = png(4, 4, BLUE);
    p.file(PATH, &blue);
    p.store.apply(edit(&blue)).unwrap();
    let rebase = || {
        env(Mutation::RebaseWorkingCopy {
            item: MIRA.into(),
            slot: SHEET.into(),
        })
    };
    let applied = p.store.apply(rebase()).unwrap();
    assert!(applied.seq.is_some());
    let copy = p.store.working_copy(MIRA, SHEET).unwrap().unwrap();
    assert!(!copy.stale);
    assert_eq!(copy.base_sha256, sha256_hex(&blue));
    assert_eq!(copy.layers.len(), 1, "the layers stay");
    // The new base is kept, for a later fork.
    assert!(
        p.store
            .backend()
            .load_blob(&sha256_hex(&blue))
            .unwrap()
            .is_some()
    );
    // Already there: nothing to write.
    assert_eq!(p.store.apply(rebase()).unwrap().seq, None);
    // The red dot now sits on blue.
    let shown = p.store.composite(MIRA, SHEET).unwrap();
    assert_eq!(shown.get([0, 0]), Some([255, 0, 0, 255]));
    assert_eq!(shown.get([1, 1]), Some(BLUE));
}

#[test]
fn a_fork_keeps_the_edits_as_a_variant_from_the_old_version() {
    let p = project();
    drawn(&p);
    let blue = png(4, 4, BLUE);
    p.file(PATH, &blue);
    p.store.apply(edit(&blue)).unwrap();
    let fork = |id: Option<&str>| {
        env(Mutation::ForkWorkingCopy {
            item: MIRA.into(),
            slot: SHEET.into(),
            id: id.map(str::to_owned),
        })
    };
    let applied = p.store.apply(fork(None)).unwrap();
    assert_eq!(applied.created.as_deref(), Some("character/mira-variant"));
    assert!(p.store.working_copy(MIRA, SHEET).unwrap().is_none());
    let key = ItemKey::parse("character/mira-variant").unwrap();
    let variant = p.store.backend().load_item(&key).unwrap().unwrap();
    assert_eq!(variant.fields["name"], "Mira");
    assert_eq!(variant.refs[0].name, "variant_of");
    assert_eq!(variant.refs[0].key().to_string(), MIRA);
    assert_eq!(variant.parts[0].path.as_str(), "art/mira-variant.png");
    let bytes = std::fs::read(p.root().join("art/mira-variant.png")).unwrap();
    let picture: Raster = decode(&bytes).unwrap();
    assert_eq!(picture.get([0, 0]), Some([255, 0, 0, 255]));
    assert_eq!(
        picture.get([1, 1]),
        Some(WHITE),
        "made from the old version"
    );
    // The original keeps the new file.
    assert_eq!(std::fs::read(p.root().join(PATH)).unwrap(), blue);
    // A second fork picks the next name; a named one must be free.
    p.store
        .apply(env(Mutation::AddEditLayer {
            item: MIRA.into(),
            slot: SHEET.into(),
            layer: EditLayer {
                id: "s2".into(),
                kind: LayerKind::Strokes,
                payload: json!({"ops": []}),
                visible: true,
            },
        }))
        .unwrap();
    assert_eq!(
        refused(p.store.apply(fork(Some("mira-variant")))),
        ErrorCode::SchemaViolation
    );
    let second = p.store.apply(fork(None)).unwrap();
    assert_eq!(second.created.as_deref(), Some("character/mira-variant-2"));
    assert!(p.root().join("art/mira-variant-2.png").exists());
}

#[test]
fn undoing_a_fork_removes_the_variant_s_file_too() {
    let p = project();
    drawn(&p);
    let blue = png(4, 4, BLUE);
    p.file(PATH, &blue);
    p.store.apply(edit(&blue)).unwrap();
    let fork = env(Mutation::ForkWorkingCopy {
        item: MIRA.into(),
        slot: SHEET.into(),
        id: None,
    });
    let applied = p.store.apply(fork.clone()).unwrap();
    let variant = p.root().join("art/mira-variant.png");
    assert!(variant.exists());
    let undone = p
        .store
        .undo(applied.seq.unwrap(), Actor::User, false)
        .unwrap();
    assert!(!variant.exists(), "no empty file is left behind");
    // So the next fork takes the first name again.
    assert_eq!(
        p.store.apply(fork.clone()).unwrap().created.as_deref(),
        Some("character/mira-variant")
    );
    // Undoing the undo now that a variant is back is held.
    let redo = p.store.undo(undone.seq.unwrap(), Actor::User, false);
    assert!(redo.is_err());
}

#[test]
fn an_external_revert_clears_the_stale_flag() {
    let p = project();
    drawn(&p);
    let white = std::fs::read(p.root().join(PATH)).unwrap();
    let blue = png(4, 4, BLUE);
    p.file(PATH, &blue);
    p.store.apply(edit(&blue)).unwrap();
    assert!(p.store.working_copy(MIRA, SHEET).unwrap().unwrap().stale);
    // Changed back in the editor: the copy sits on the file again.
    p.file(PATH, &white);
    p.store.apply(edit(&white)).unwrap();
    let copy = p.store.working_copy(MIRA, SHEET).unwrap().unwrap();
    assert!(!copy.stale);
}

#[test]
fn a_named_fork_and_one_whose_base_is_not_kept() {
    let p = project();
    drawn(&p);
    let applied = p
        .store
        .apply(env(Mutation::ForkWorkingCopy {
            item: MIRA.into(),
            slot: SHEET.into(),
            id: Some("alt".into()),
        }))
        .unwrap();
    assert_eq!(applied.created.as_deref(), Some("character/alt"));
    assert!(p.root().join("art/mira-alt.png").exists());
    // A copy over a version nobody kept can't be forked.
    p.store
        .apply(env(Mutation::AddEditLayer {
            item: MIRA.into(),
            slot: SHEET.into(),
            layer: EditLayer {
                id: "s1".into(),
                kind: LayerKind::Strokes,
                payload: json!({"ops": []}),
                visible: true,
            },
        }))
        .unwrap();
    let key = ItemKey::parse(MIRA).unwrap();
    let mut copy = p.store.working_copy(MIRA, SHEET).unwrap().unwrap();
    copy.base_sha256 = "0".repeat(64);
    crate::working::save(Some(p.root()), &key, SHEET, Some(&copy)).unwrap();
    let fork = env(Mutation::ForkWorkingCopy {
        item: MIRA.into(),
        slot: SHEET.into(),
        id: None,
    });
    assert_eq!(refused(p.store.apply(fork)), ErrorCode::AssetUnavailable);
}

#[test]
fn paths_split_into_folder_stem_and_extension() {
    assert_eq!(split_path("art/a.png"), ("art/", "a", ".png"));
    assert_eq!(split_path("a"), ("", "a", ""));
    assert_eq!(split_path("d/.hidden"), ("d/", ".hidden", ""));
    assert_eq!(split_path("a.tar.gz"), ("", "a.tar", ".gz"));
}

#[test]
fn a_bad_variant_name_is_refused() {
    let p = project();
    drawn(&p);
    let fork = env(Mutation::ForkWorkingCopy {
        item: MIRA.into(),
        slot: SHEET.into(),
        id: Some("x/../../../y".into()),
    });
    let code = refused(p.store.apply(fork));
    assert!(code == ErrorCode::AssetUnavailable, "{code:?}");
}

#[test]
fn a_variant_whose_id_is_not_an_id_is_refused() {
    let p = project();
    drawn(&p);
    let fork = env(Mutation::ForkWorkingCopy {
        item: MIRA.into(),
        slot: SHEET.into(),
        id: Some("Not An Id".into()),
    });
    assert_eq!(refused(p.store.apply(fork)), ErrorCode::BindingUnresolvable);
}

#[test]
fn a_variant_that_does_not_fit_its_kind_is_refused() {
    use crate::testing::Seed;
    let p = project();
    drawn(&p);
    let key = ItemKey::parse(MIRA).unwrap();
    let mut record = p.store.backend().load_item(&key).unwrap().unwrap();
    record.fields.insert("age".into(), json!("old"));
    p.store.backend().save_item(&record).unwrap();
    let fork = env(Mutation::ForkWorkingCopy {
        item: MIRA.into(),
        slot: SHEET.into(),
        id: None,
    });
    assert_eq!(refused(p.store.apply(fork)), ErrorCode::SchemaViolation);
}

#[test]
fn a_slot_the_item_has_no_file_in_cannot_be_rebased_or_forked() {
    let p = project();
    drawn(&p);
    let rebase = env(Mutation::RebaseWorkingCopy {
        item: MIRA.into(),
        slot: "extras".into(),
    });
    assert_eq!(refused(p.store.apply(rebase)), ErrorCode::AssetUnavailable);
    let fork = env(Mutation::ForkWorkingCopy {
        item: MIRA.into(),
        slot: "extras".into(),
        id: None,
    });
    assert_eq!(refused(p.store.apply(fork)), ErrorCode::AssetUnavailable);
}
