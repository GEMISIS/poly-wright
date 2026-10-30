//! External edits found by the store's checks: polls, the watcher's
//! paths, renames, hand-edited records, our own writes, and commits.

use std::path::PathBuf;

use leviath_core::mime::sha256_hex;
use panel_spec::error::ErrorCode;
use panel_spec::slice::{Actor, Mutation};

use super::*;
use crate::fixture_tests::{Project, drawn, env, memory, project};
use crate::log::Entry;
use crate::working::tests::png;

const MIRA: &str = "character/mira";
const PATH: &str = "art/mira.png";
const BLUE: [u8; 4] = [0, 0, 255, 255];

/// The actor of the newest log entry.
fn last_actor(p: &Project) -> Actor {
    match p.store.log().entries().unwrap().pop().unwrap() {
        Entry::Mutation(entry) => entry.actor,
        other => panic!("{other:?}"),
    }
}

/// Mira's sheet's recorded path.
fn recorded_path(p: &Project) -> String {
    let key = ItemKey::parse(MIRA).unwrap();
    let record = p.store.backend().load_item(&key).unwrap().unwrap();
    record.parts[0].path.to_string()
}

#[test]
fn a_poll_finds_an_edit_once_and_marks_the_copy_stale() {
    let p = project();
    drawn(&p);
    assert!(p.store.check_files().is_empty(), "nothing changed yet");
    let blue = png(4, 4, BLUE);
    p.file(PATH, &blue);
    let report = p.store.check_files();
    assert_eq!(report.edits.len(), 1);
    let edit = &report.edits[0];
    assert_eq!((edit.item.as_str(), edit.path.as_str()), (MIRA, PATH));
    assert_eq!(edit.sha256, sha256_hex(&blue));
    assert!(!edit.ours);
    assert_eq!(
        report.stale,
        [StaleCopy {
            item: MIRA.into(),
            slot: "sheet".into()
        }]
    );
    assert_eq!(last_actor(&p), Actor::External);
    assert!(p.store.check_files().is_empty(), "applied once");
    assert_eq!(p.store.stale_copies(), report.stale);
}

#[test]
fn our_own_commits_never_come_back_as_external() {
    let p = project();
    drawn(&p);
    p.store.check_files();
    p.store
        .apply(env(Mutation::CommitAsset {
            item: MIRA.into(),
            slot: "sheet".into(),
        }))
        .unwrap();
    assert!(p.store.check_files().is_empty());
    assert!(p.store.files_seen(&[PATH.to_owned()]).is_empty());
}

#[test]
fn a_commit_first_records_an_outside_change_and_is_held_as_stale() {
    let p = project();
    drawn(&p);
    p.file(PATH, &png(4, 4, BLUE));
    let refusal = p
        .store
        .apply(env(Mutation::CommitAsset {
            item: MIRA.into(),
            slot: "sheet".into(),
        }))
        .unwrap_err();
    assert_eq!(refusal.code(), ErrorCode::StaleWorkingCopy);
    let edits = p.store.log().entries().unwrap().into_iter().filter(|entry| {
        matches!(entry, Entry::Mutation(e) if matches!(e.mutation, Mutation::ExternalEdit { .. }))
    });
    assert_eq!(edits.count(), 1);
}

#[test]
fn a_write_we_expected_is_ours() {
    let p = project();
    drawn(&p);
    p.file(PATH, &png(4, 4, BLUE));
    p.store
        .expect_writes(&[PATH.to_owned(), "missing.txt".to_owned()]);
    let report = p.store.check_item_files(MIRA);
    assert!(report.edits[0].ours);
    assert_eq!(last_actor(&p), Actor::System);
    assert!(p.store.watch().expected.is_empty());
}

#[test]
fn a_write_we_expected_that_another_overwrote_is_forgotten() {
    let p = project();
    drawn(&p);
    let blue = png(4, 4, BLUE);
    p.file(PATH, &blue);
    p.store.expect_writes(&[PATH.to_owned()]);
    // Another program writes the file before the watcher looks.
    p.file(PATH, &png(4, 4, [0, 255, 0, 255]));
    assert!(!p.store.check_item_files(MIRA).edits[0].ours);
    assert!(p.store.watch().expected.is_empty());
    // So the file coming back to what we wrote is not taken as ours.
    p.file(PATH, &blue);
    assert!(!p.store.check_item_files(MIRA).edits[0].ours);
}

#[test]
fn the_watchers_paths_check_only_those_files() {
    let p = project();
    drawn(&p);
    p.file(PATH, &png(4, 4, BLUE));
    assert!(p.store.files_seen(&["other.txt".to_owned()]).is_empty());
    assert_eq!(p.store.files_seen(&[PATH.to_owned()]).edits.len(), 1);
}

#[test]
fn a_moved_file_is_followed() {
    let p = project();
    drawn(&p);
    let bytes = std::fs::read(p.root().join(PATH)).unwrap();
    std::fs::create_dir_all(p.root().join("pics")).unwrap();
    std::fs::rename(p.root().join(PATH), p.root().join("pics/mira.png")).unwrap();
    let report = p
        .store
        .files_seen(&[PATH.to_owned(), "pics/mira.png".to_owned()]);
    assert_eq!(report.moved, [MIRA]);
    assert!(report.edits.is_empty());
    assert_eq!(recorded_path(&p), "pics/mira.png");
    assert_eq!(last_actor(&p), Actor::External);
    // A folder that moved carries its files.
    std::fs::rename(p.root().join("pics"), p.root().join("art2")).unwrap();
    let report = p.store.files_seen(&["pics".to_owned(), "art2".to_owned()]);
    assert_eq!(report.moved, [MIRA]);
    assert_eq!(recorded_path(&p), "art2/mira.png");
    // A file gone with nothing like it elsewhere is orphaned, not moved.
    std::fs::write(p.root().join("art2/other.png"), b"other").unwrap();
    std::fs::remove_file(p.root().join("art2/mira.png")).unwrap();
    let report = p
        .store
        .files_seen(&["art2/mira.png".to_owned(), "art2/other.png".to_owned()]);
    assert!(report.is_empty());
    let _ = bytes;
}

#[test]
fn a_hand_edited_record_is_checked_and_badged_never_dropped() {
    let p = project();
    drawn(&p);
    let record = p.root().join(".polywright/items/character/mira.yaml");
    let good = std::fs::read_to_string(&record).unwrap();
    std::fs::write(&record, "id: [not, valid").unwrap();
    let relative = PathBuf::from(".polywright/items/character/mira.yaml");
    let heard = p.store.subscribe();
    let report = p.store.records_seen(std::slice::from_ref(&relative));
    assert_eq!(report.problems.len(), 1);
    let problem = &report.problems[0];
    assert_eq!(problem.item.as_deref(), Some(MIRA));
    assert!(problem.message.contains("doesn't read"), "{problem:?}");
    assert_eq!(heard.try_recv().unwrap().keys, [MIRA]);
    assert!(record.exists(), "kept as it is");
    assert_eq!(p.store.record_problems(), report.problems);
    assert_eq!(p.store.validate_records(), report.problems);
    // A record that parses but doesn't fit its kind.
    std::fs::write(&record, good.replace("name: Mira", "name: 7")).unwrap();
    let report = p.store.records_seen(std::slice::from_ref(&relative));
    assert!(
        report.problems[0].message.contains("fit its kind"),
        "{report:?}"
    );
    // One that holds another item.
    std::fs::write(&record, good.replace("id: mira", "id: other")).unwrap();
    let report = p.store.records_seen(std::slice::from_ref(&relative));
    assert!(report.problems[0].message.contains("holds"), "{report:?}");
    // Fixed: the badge goes.
    std::fs::write(&record, &good).unwrap();
    assert!(
        p.store
            .records_seen(std::slice::from_ref(&record))
            .problems
            .is_empty()
    );
    assert!(p.store.record_problems().is_empty());
    // Removed: nothing to badge.
    std::fs::remove_file(&record).unwrap();
    assert!(p.store.records_seen(&[relative]).problems.is_empty());
}

#[test]
fn a_hand_edited_record_naming_another_version_is_an_edit() {
    let p = project();
    drawn(&p);
    p.store.check_files();
    let record = p.root().join(".polywright/items/character/mira.yaml");
    let text = std::fs::read_to_string(&record).unwrap();
    let key = ItemKey::parse(MIRA).unwrap();
    let sha = p.store.backend().load_item(&key).unwrap().unwrap().parts[0]
        .blob
        .sha256
        .clone();
    std::fs::write(&record, text.replace(&sha, &"0".repeat(64))).unwrap();
    let report = p
        .store
        .records_seen(&[PathBuf::from(".polywright/items/character/mira.yaml")]);
    assert_eq!(report.edits.len(), 1, "{report:?}");
}

#[test]
fn records_that_are_not_items_are_left_alone() {
    let p = project();
    let paths = [
        PathBuf::from(".polywright/kinds/character.yaml"),
        PathBuf::from(".polywright/items/character/notes.txt"),
        PathBuf::from(".polywright/items/Bad Kind/a.yaml"),
        PathBuf::from("/elsewhere/a.yaml"),
    ];
    std::fs::create_dir_all(p.root().join(".polywright/items/Bad Kind")).unwrap();
    std::fs::write(p.root().join(".polywright/items/Bad Kind/a.yaml"), "x").unwrap();
    let report = p.store.records_seen(&paths);
    assert_eq!(report.problems.len(), 1, "a bad kind folder is named");
    assert!(report.problems[0].message.contains("doesn't name"));
}

#[test]
fn a_store_in_memory_checks_nothing() {
    let store = memory();
    assert!(store.check_files().is_empty());
    assert!(store.files_seen(&[PATH.to_owned()]).is_empty());
    assert!(store.records_seen(&[PathBuf::from("a")]).is_empty());
    assert!(store.validate_records().is_empty());
    store.expect_writes(&[PATH.to_owned()]);
    assert!(store.check_item_files("not a key").is_empty());
    assert!(store.stale_copies().is_empty());
}

#[test]
fn an_edit_that_is_refused_is_looked_at_again() {
    let p = project();
    drawn(&p);
    // A refused edit (the file changed again since it was hashed) is
    // forgotten, so the next check hashes it again.
    p.file(PATH, &png(4, 4, BLUE));
    p.store.watch().prints.changed(p.root(), PATH, "stale");
    let key = ItemKey::parse(MIRA).unwrap();
    let record = p.store.backend().load_item(&key).unwrap().unwrap();
    let mut report = Report::default();
    p.store
        .apply_edit(&record, "sheet", PATH, "not the sha".into(), &mut report);
    assert!(report.is_empty());
    assert_eq!(p.store.watch().prints.known(PATH), None);
}

#[test]
fn an_edit_already_explained_says_nothing() {
    let p = project();
    drawn(&p);
    let key = ItemKey::parse(MIRA).unwrap();
    let record = p.store.backend().load_item(&key).unwrap().unwrap();
    let sha = record.parts[0].blob.sha256.clone();
    let mut report = Report::default();
    p.store.apply_edit(&record, "sheet", PATH, sha, &mut report);
    assert!(report.is_empty());
}

#[test]
fn a_part_that_cannot_follow_its_file_stays_put() {
    use crate::testing::Seed;
    let p = project();
    drawn(&p);
    let key = ItemKey::parse(MIRA).unwrap();
    let mut record = p.store.backend().load_item(&key).unwrap().unwrap();
    record.fields.insert("name".into(), serde_json::json!(7));
    p.store.backend().save_item(&record).unwrap();
    std::fs::rename(p.root().join(PATH), p.root().join("moved.png")).unwrap();
    let report = p
        .store
        .files_seen(&[PATH.to_owned(), "moved.png".to_owned()]);
    assert!(report.moved.is_empty());
    assert_eq!(recorded_path(&p), PATH);
}

#[test]
fn record_paths_too_deep_or_unreadable() {
    let p = project();
    drawn(&p);
    let deep = PathBuf::from(".polywright/items/character/a/b.yaml");
    assert!(p.store.records_seen(&[deep]).problems.is_empty());
    std::fs::create_dir_all(p.root().join(".polywright/items/character/dir.yaml")).unwrap();
    let dir = PathBuf::from(".polywright/items/character/dir.yaml");
    let report = p.store.records_seen(&[dir]);
    assert_eq!(report.problems.len(), 1);
    assert!(
        report.problems[0].message.contains("could not access"),
        "{report:?}"
    );
}

#[test]
fn a_copy_that_is_not_stale_is_not_reported() {
    let p = project();
    drawn(&p);
    assert!(p.store.stale_copies().is_empty());
}
