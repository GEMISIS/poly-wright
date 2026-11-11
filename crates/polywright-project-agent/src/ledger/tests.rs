//! A ledger reads what it kept, and never writes over a file it can't read.

use std::collections::BTreeMap;

use polywright_core::MARKER_DIR;

use super::{Ledger, UNREADABLE};

type Counts = BTreeMap<String, u32>;

#[test]
fn a_ledger_keeps_what_it_holds_across_a_reopen() {
    let project = polywright_testkit::TempProject::new();
    let ledger: Ledger<Counts> = Ledger::new(project.path(), "local/counts.json", "counts");
    assert!(ledger.lock().is_empty(), "no file yet");
    assert!(!ledger.unread(), "a missing file is an empty ledger");
    let mut held = ledger.lock();
    held.insert("a".to_owned(), 1);
    ledger.save(&held);
    drop(held);
    let reopened: Ledger<Counts> = Ledger::new(project.path(), "local/counts.json", "counts");
    assert_eq!(reopened.lock().get("a"), Some(&1));
}

#[test]
fn an_unreadable_ledger_is_set_aside_and_never_written_over() {
    let project = polywright_testkit::TempProject::new();
    let local = project.path().join(MARKER_DIR).join("local");
    std::fs::create_dir_all(&local).unwrap();
    let file = local.join("counts.json");
    std::fs::write(&file, "{ not a ledger").unwrap();
    let ledger: Ledger<Counts> = Ledger::new(project.path(), "local/counts.json", "counts");
    assert!(ledger.lock().is_empty());
    assert!(ledger.unread(), "what it held is not known");
    let aside = local.join(format!("counts.json.{UNREADABLE}"));
    assert_eq!(std::fs::read_to_string(&aside).unwrap(), "{ not a ledger");
    // It writes its own once the unreadable one is aside.
    ledger.save(&Counts::from([("b".to_owned(), 2)]));
    assert!(std::fs::read_to_string(&file).unwrap().contains("\"b\""));
    // When it can't be set aside, it is left as it was: nothing is written.
    std::fs::remove_file(&aside).unwrap();
    std::fs::create_dir_all(aside.join("taken")).unwrap();
    std::fs::write(&file, "[1, 2").unwrap();
    let stuck: Ledger<Counts> = Ledger::new(project.path(), "local/counts.json", "counts");
    stuck.save(&Counts::from([("c".to_owned(), 3)]));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "[1, 2");
}

#[test]
fn a_ledger_that_cant_be_made_json_or_written_is_said_in_the_log() {
    let project = polywright_testkit::TempProject::new();
    let path = project.path().join("taken");
    std::fs::create_dir_all(path.join("inside")).unwrap();
    let (file, bytes) = super::LedgerFile::open(path.clone(), "counts", &|_| true);
    assert_eq!(bytes, None);
    file.write(None);
    file.write(Some(b"{}".to_vec()));
    assert!(path.is_dir(), "nothing was written over the folder");
}
