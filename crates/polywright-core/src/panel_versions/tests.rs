use super::*;

/// Write `text` at `path` under `root`, creating its folders.
fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A project with the panel `a` and two of its assets, and a data file
/// beside them.
fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    put(root, ".polywright/panels/a.yaml", "{\"id\": \"a\"}\n");
    put(root, ".polywright/panels/a/transforms/t.js", "one");
    put(root, ".polywright/panels/a/web/deep/page.html", "<p>");
    put(root, ".polywright/panels/a/data.json", "{}");
    dir
}

#[test]
fn a_state_is_the_panel_file_and_its_versioned_assets_only() {
    let dir = project();
    let state = read_state(dir.path(), PanelStorage::Committed, "a").unwrap();
    assert_eq!(state.panel, "{\"id\": \"a\"}\n");
    let paths: Vec<&str> = state.assets.keys().map(String::as_str).collect();
    assert_eq!(paths, ["transforms/t.js", "web/deep/page.html"]);
    assert_eq!(state.files(), 3);
    assert_eq!(state.bytes(), 12 + 3 + 3);
    assert!(read_state(dir.path(), PanelStorage::Local, "a").is_none());
    assert_eq!(state_hash(dir.path(), PanelStorage::Local, "a"), None);
}

#[cfg(unix)]
#[test]
fn a_link_among_the_assets_is_passed_over() {
    let dir = project();
    let link = dir.path().join(".polywright/panels/a/web/link.html");
    std::os::unix::fs::symlink("/etc/hosts", link).unwrap();
    let state = read_state(dir.path(), PanelStorage::Committed, "a").unwrap();
    assert!(!state.assets.contains_key("web/link.html"));
}

#[test]
fn the_hash_is_short_stable_and_covers_every_file() {
    let dir = project();
    let root = dir.path();
    let hash = state_hash(root, PanelStorage::Committed, "a").unwrap();
    assert_eq!(hash.len(), 8);
    assert!(hash.chars().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(
        state_hash(root, PanelStorage::Committed, "a").unwrap(),
        hash
    );
    put(root, ".polywright/panels/a/transforms/t.js", "two");
    let changed = state_hash(root, PanelStorage::Committed, "a").unwrap();
    assert_ne!(changed, hash);
    put(root, ".polywright/panels/a/data.json", "{\"x\": 1}");
    assert_eq!(
        state_hash(root, PanelStorage::Committed, "a").unwrap(),
        changed
    );
    // A fixed value: the hash must not change between builds.
    let empty = PanelState {
        storage: PanelStorage::Committed,
        panel: String::new(),
        assets: BTreeMap::new(),
    };
    assert_eq!(empty.hash(), "cbf29ce4");
}

#[test]
fn record_keeps_a_new_state_once_and_counts_up() {
    let dir = project();
    let root = dir.path();
    let first = record(root, "a", ChangedBy::Earlier, "").unwrap().unwrap();
    assert_eq!(first.seq, 1);
    assert_eq!(first.summary, "3 files kept");
    assert_eq!(first.files, 3);
    assert_eq!(record(root, "a", ChangedBy::Agent, "").unwrap(), None);
    put(root, ".polywright/panels/a/transforms/t.js", "two");
    let second = record(root, "a", ChangedBy::Agent, "").unwrap().unwrap();
    assert_eq!((second.seq, second.summary.as_str()), (2, "1 file changed"));
    put(
        root,
        ".polywright/panels/a.yaml",
        "{\"id\": \"a\", \"x\": 1}\n",
    );
    std::fs::remove_file(root.join(".polywright/panels/a/web/deep/page.html")).unwrap();
    let title = "Fix it".to_string();
    let third = record(root, "a", ChangedBy::Task { title }, "Restyled")
        .unwrap()
        .unwrap();
    assert_eq!(third.summary, "Restyled");
    let listed = list(root, "a");
    let seqs: Vec<u64> = listed.iter().map(|version| version.seq).collect();
    assert_eq!(seqs, [3, 2, 1]);
    assert_eq!(listed[0], third);
    put(root, ".polywright/panels/a/web/x.css", "a");
    put(root, ".polywright/panels/a/web/y.css", "b");
    let fourth = record(root, "a", ChangedBy::You, "").unwrap().unwrap();
    assert_eq!(fourth.summary, "2 files changed");
}

#[test]
fn a_panel_with_no_file_has_nothing_to_record() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(record(dir.path(), "a", ChangedBy::You, "").unwrap(), None);
    assert!(list(dir.path(), "a").is_empty());
    assert_eq!(load(dir.path(), "a", 1), None);
}

#[test]
fn a_local_panel_is_recorded_where_it_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), ".polywright/local/panels/b.yaml", "{}\n");
    let version = record(dir.path(), "b", ChangedBy::You, "")
        .unwrap()
        .unwrap();
    assert_eq!(version.storage, PanelStorage::Local);
    assert_eq!(
        load(dir.path(), "b", 1).unwrap().storage,
        PanelStorage::Local
    );
}

#[test]
fn only_the_newest_versions_are_kept() {
    let dir = project();
    let root = dir.path();
    for n in 0..KEEP + 3 {
        put(root, ".polywright/panels/a/transforms/t.js", &n.to_string());
        record(root, "a", ChangedBy::Agent, "").unwrap().unwrap();
    }
    let listed = list(root, "a");
    assert_eq!(listed.len(), KEEP);
    assert_eq!(listed.last().unwrap().seq, 4);
    assert_eq!(load(root, "a", 1), None);
    let newest = load(root, "a", listed[0].seq).unwrap();
    assert_eq!(newest.assets["transforms/t.js"], b"22".to_vec());
}

#[test]
fn a_version_that_cannot_be_written_leaves_nothing_behind() {
    let dir = project();
    let root = dir.path();
    put(root, ".polywright/local/panel-versions/a", "in the way");
    assert!(record(root, "a", ChangedBy::Agent, "").is_err());
    let unreadable = versions_dir(root, "a").join("000001");
    assert!(!unreadable.exists());
}

#[test]
fn a_damaged_version_is_passed_over() {
    let dir = project();
    let root = dir.path();
    record(root, "a", ChangedBy::Agent, "").unwrap().unwrap();
    put(
        root,
        ".polywright/local/panel-versions/a/000007/meta.json",
        "nope",
    );
    put(
        root,
        ".polywright/local/panel-versions/a/notes",
        "not a version",
    );
    std::fs::create_dir_all(versions_dir(root, "a").join("000009")).unwrap();
    assert_eq!(list(root, "a").len(), 1);
    assert_eq!(load(root, "a", 7), None);
    let meta = std::fs::read_to_string(versions_dir(root, "a").join("000001/meta.json")).unwrap();
    put(
        root,
        ".polywright/local/panel-versions/a/000008/meta.json",
        &meta,
    );
    assert_eq!(load(root, "a", 8), None);
}

#[test]
fn a_kept_state_is_put_back_whole() {
    let dir = project();
    let root = dir.path();
    record(root, "a", ChangedBy::Agent, "").unwrap().unwrap();
    let kept = load(root, "a", 1).unwrap();
    put(
        root,
        ".polywright/panels/a.yaml",
        "{\"id\": \"a\", \"v\": 2}\n",
    );
    put(root, ".polywright/panels/a/transforms/new.js", "new");
    put(root, ".polywright/panels/a/transforms/t.js", "changed");
    write_state(root, "a", &kept).unwrap();
    assert_eq!(
        read_state(root, PanelStorage::Committed, "a").unwrap(),
        kept
    );
    // The data beside the assets stays.
    assert!(root.join(".polywright/panels/a/data.json").exists());
}

#[test]
fn putting_back_reports_what_it_could_not_write() {
    let dir = project();
    let root = dir.path();
    let mut kept = read_state(root, PanelStorage::Committed, "a").unwrap();
    kept.assets
        .insert("transforms/t.js/x.js".to_string(), b"x".to_vec());
    assert!(write_state(root, "a", &kept).is_err());
    let blocked = PanelState {
        storage: PanelStorage::Committed,
        panel: String::new(),
        assets: BTreeMap::new(),
    };
    put(
        root,
        ".polywright/panels/c.yaml/x",
        "a folder where the file goes",
    );
    assert!(write_state(root, "c", &blocked).is_err());
}

#[test]
fn who_changed_it_reads_as_words_and_round_trips() {
    let task = ChangedBy::Task {
        title: "Add charts".to_string(),
    };
    assert_eq!(task.words(), "Task “Add charts”");
    assert_eq!(ChangedBy::Agent.words(), "Project Agent");
    assert_eq!(ChangedBy::You.words(), "You");
    assert_eq!(ChangedBy::Earlier.words(), "An earlier change");
    let text = serde_json::to_string(&task).unwrap();
    assert_eq!(text, r#"{"kind":"task","title":"Add charts"}"#);
    assert_eq!(serde_json::from_str::<ChangedBy>(&text).unwrap(), task);
}
