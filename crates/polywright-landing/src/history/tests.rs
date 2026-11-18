use std::fs;

use polywright_core::clock::Timestamp;
use polywright_testkit::TempProject;

use super::*;

fn task(id: &str) -> TaskId {
    TaskId(id.to_string())
}

fn hash(text: &str) -> Option<String> {
    Some(text.to_string())
}

#[test]
fn a_file_noted_twice_keeps_its_first_before_and_its_last_after() {
    let mut record = Record::new(&task("t1"));
    let started = record.at;
    record.note("a.js", hash("a0"), hash("a1"));
    record.note("a.js", hash("ignored"), hash("a2"));
    assert!(record.at >= started);
    assert_eq!(
        record.files,
        [Entry {
            path: "a.js".to_string(),
            before: hash("a0"),
            after: hash("a2"),
        }]
    );
}

#[test]
fn a_summary_lists_each_change_by_path() {
    let mut record = Record::new(&task("t1"));
    record.note("z.md", hash("z"), None);
    record.note("m.css", None, hash("m"));
    record.note("a.js", hash("a0"), hash("a1"));
    record.note("gone.txt", None, None);
    record.undone = true;
    let summary = record.summary();
    assert_eq!(summary.task, task("t1"));
    assert_eq!(summary.at, record.at);
    assert!(summary.undone);
    assert_eq!(
        summary.files,
        [
            FileChange::Modified("a.js".to_string()),
            FileChange::Added("m.css".to_string()),
            FileChange::Deleted("z.md".to_string()),
        ]
    );
}

#[test]
fn records_are_kept_and_read_back() {
    let temp = TempProject::new();
    let dir = temp.path();
    assert_eq!(load(dir, &task("t1")), Ok(None));
    let mut record = Record::new(&task("t1"));
    record.note("a.js", None, hash("a"));
    save(dir, &record).unwrap();
    assert_eq!(load(dir, &task("t1")), Ok(Some(record)));
}

#[test]
fn a_record_that_cannot_be_read_says_so() {
    let temp = TempProject::new()
        .with_file("history/t1.json", "{ not json")
        .with_dir("history/t2.json");
    let dir = temp.path();
    let error = load(dir, &task("t1")).unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with("couldn't read history/t1.json: ")
    );
    let error = load(dir, &task("t2")).unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with("couldn't read history/t2.json: ")
    );
    let blocked = TempProject::new().with_file("history", "a file");
    let error = save(blocked.path(), &Record::new(&task("t1"))).unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with("couldn't write history/t1.json: ")
    );
}

#[test]
fn every_record_comes_newest_first_and_unreadable_ones_are_skipped() {
    let temp = TempProject::new();
    let dir = temp.path();
    assert_eq!(all(dir), Ok(Vec::new()), "nothing landed yet");
    let at = |secs| Timestamp::from_unix(secs, 0).unwrap();
    for (id, secs) in [("t1", 100), ("t2", 300), ("t3", 200), ("t4", 200)] {
        let mut record = Record::new(&task(id));
        record.at = at(secs);
        save(dir, &record).unwrap();
    }
    fs::write(dir.join("history/broken.json"), "nope").unwrap();
    fs::write(dir.join("history/.t5.json.polywright-1-1"), "{}").unwrap();
    fs::write(dir.join("history/notes.txt"), "ignored").unwrap();
    let order: Vec<String> = all(dir)
        .unwrap()
        .into_iter()
        .map(|record| record.task.0)
        .collect();
    assert_eq!(order, ["t2", "t4", "t3", "t1"]);
}

#[test]
fn a_history_that_is_not_a_folder_cannot_be_read() {
    let temp = TempProject::new().with_file("history", "a file");
    let error = all(temp.path()).unwrap_err();
    assert!(error.to_string().starts_with("couldn't read history: "));
}

#[test]
fn contents_are_kept_once_by_hash() {
    let temp = TempProject::new();
    let dir = temp.path();
    let first = keep(dir, b"hello\n").unwrap();
    assert_eq!(first, fingerprint(b"hello\n"));
    assert_eq!(keep(dir, b"hello\n").unwrap(), first, "kept once");
    let stored = dir.join(BLOBS).join(first.get(..2).unwrap()).join(&first);
    assert_eq!(fs::read(stored).unwrap(), b"hello\n");
    assert_eq!(keep_some(dir, None), Ok(None));
    assert_eq!(keep_some(dir, Some(b"hello\n")), Ok(Some(first.clone())));
    assert_eq!(fetch(dir, Some(&first)), Ok(Some(b"hello\n".to_vec())));
    assert_eq!(fetch(dir, None), Ok(None));
    let missing = fingerprint(b"never kept");
    let error = fetch(dir, Some(&missing)).unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with(&format!("couldn't read blobs/{missing}: "))
    );
}

#[test]
fn contents_that_cannot_be_kept_say_so() {
    let temp = TempProject::new().with_file("blobs", "a file");
    let error = keep(temp.path(), b"x").unwrap_err();
    assert!(
        error.to_string().starts_with("couldn't write blobs/"),
        "{error}"
    );
}

#[test]
fn a_change_names_its_file() {
    assert_eq!(changed_path(&FileChange::Added("a".to_string())), "a");
    assert_eq!(changed_path(&FileChange::Modified("b".to_string())), "b");
    assert_eq!(changed_path(&FileChange::Deleted("c".to_string())), "c");
}
