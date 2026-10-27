use polywright_testkit::{TempProject, tracing_guard, wait_until};
use serde_json::json;

use super::*;

fn writes(runtime: &tokio::runtime::Runtime, wait_ms: u64) -> Arc<Debounced> {
    let writes = Debounced::new(crate::pipeui::Jobs::untold(runtime.handle().clone()));
    writes.wait_ms.store(wait_ms, Ordering::SeqCst);
    Arc::new(writes)
}

fn key(panel: &str, key: &str, attach: Option<&str>, storage: Storage) -> StateKey {
    StateKey {
        panel: panel.to_owned(),
        key: key.to_owned(),
        attach: attach.map(|path| ProjectPath::new(path).unwrap()),
        storage,
    }
}

#[test]
fn writes_wait_for_changes_to_settle_and_reads_see_them() {
    let _trace = tracing_guard();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let temp = TempProject::named("t");
    let writes = writes(&runtime, 30);
    let path = temp.path().join("deep/a.json");
    writes.put(path.clone(), Some(b"1".to_vec()));
    writes.put(path.clone(), Some(b"2".to_vec()));
    assert_eq!(writes.pending(&path), Some(Some(b"2".to_vec())));
    assert_eq!(writes.read(&path).unwrap(), Some(b"2".to_vec()));
    wait_until("the write lands", &mut || path.exists());
    wait_until("nothing waits", &mut || writes.pending(&path).is_none());
    assert_eq!(std::fs::read(&path).unwrap(), b"2");
    assert_eq!(writes.read(&path).unwrap(), Some(b"2".to_vec()));
    writes.put(path.clone(), None);
    assert_eq!(
        writes.read(&path).unwrap(),
        None,
        "a removal waiting reads as none"
    );
    wait_until("the removal lands", &mut || !path.exists());
    assert_eq!(writes.read(&path).unwrap(), None);
    let folder = writes.read(temp.path()).unwrap_err();
    assert_eq!(folder.kind, PortErrorKind::Io);
}

#[test]
fn a_flush_writes_at_once_and_failures_are_only_logged() {
    let _trace = tracing_guard();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let temp = TempProject::named("t").with_file("file", "x");
    let writes = writes(&runtime, 30);
    let path = temp.path().join("a.json");
    writes.put(path.clone(), Some(b"now".to_vec()));
    writes.put(temp.path().join("file/below.json"), Some(b"x".to_vec()));
    writes.put(temp.path().join("never.json"), None);
    writes.flush();
    assert_eq!(std::fs::read(&path).unwrap(), b"now");
    assert!(writes.pending(&path).is_none());
    // The waits end with nothing left to write.
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(std::fs::read(&path).unwrap(), b"now");
}

#[test]
fn state_files_are_kept_by_panel_key_storage_and_attachment() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let temp = TempProject::named("t");
    let state = PolyState::new(temp.path(), writes(&runtime, 60_000));
    let local = key("tests", "history", None, Storage::Local);
    let shared = key("tests", "history", None, Storage::Shared);
    let attached = key("deploy", "last", Some("deploy.config.json"), Storage::Local);
    assert_eq!(state.load(&local).unwrap(), None);
    state.save(&local, &json!([1])).unwrap();
    state.save(&shared, &json!([2])).unwrap();
    state.save(&attached, &json!({"ok": true})).unwrap();
    assert_eq!(state.load(&local).unwrap(), Some(json!([1])));
    state.writes.flush();
    let root = temp.path().join(".polywright");
    let file = |relative: &str| std::fs::read_to_string(root.join(relative)).unwrap();
    assert_eq!(file("local/pipeui/state/tests/history.json"), "[\n  1\n]\n");
    assert_eq!(file("pipeui/state/tests/history.json"), "[\n  2\n]\n");
    let attached_file = "local/pipeui/attached/deploy.config.json.d/deploy--last.json";
    assert!(file(attached_file).contains("\"ok\": true"));
    assert_eq!(state.load(&shared).unwrap(), Some(json!([2])));
    state.remove(&shared).unwrap();
    assert_eq!(state.load(&shared).unwrap(), None);
    std::fs::write(root.join("local/pipeui/state/tests/history.json"), "{").unwrap();
    let broken = state.load(&local).unwrap_err();
    assert!(broken.message.contains("isn't JSON"), "{broken}");
    let folder = key("tests", "folder", None, Storage::Local);
    std::fs::create_dir_all(root.join("local/pipeui/state/tests/folder.json")).unwrap();
    assert_eq!(state.load(&folder).unwrap_err().kind, PortErrorKind::Io);
}

#[test]
fn a_key_that_cant_name_a_file_is_refused() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let temp = TempProject::named("t");
    let state = PolyState::new(temp.path(), writes(&runtime, 60_000));
    for (panel, name) in [("Bad", "k"), ("p", "a/b"), ("p", ".hidden"), ("p", "")] {
        let bad = key(panel, name, None, Storage::Local);
        assert_eq!(state.load(&bad).unwrap_err().kind, PortErrorKind::Invalid);
        assert!(state.save(&bad, &json!(1)).is_err());
        assert!(state.remove(&bad).is_err());
    }
    assert!(valid_key("on-save.v2_x"));
    assert!(!valid_key(&"k".repeat(65)));
}

#[test]
fn ui_state_is_kept_on_this_machine() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let temp = TempProject::named("t");
    let state = PolyState::new(temp.path(), writes(&runtime, 60_000));
    assert_eq!(state.load_ui("tests"), None);
    state.save_ui("tests", &json!({"tab": 2}));
    assert_eq!(state.load_ui("tests"), Some(json!({"tab": 2})));
    state.writes.flush();
    let path = temp.path().join(".polywright/local/pipeui/ui/tests.json");
    assert_eq!(state.ui_file("tests"), path);
    std::fs::write(&path, "not json").unwrap();
    assert_eq!(state.load_ui("tests"), None);
}

#[test]
fn attached_state_follows_its_file_and_is_orphaned_when_it_goes() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let temp = TempProject::named("t")
        .with_file("a.json", "{}")
        .with_file("b.json", "{}");
    let state = PolyState::new(temp.path(), writes(&runtime, 60_000));
    let local = key("p", "k", Some("a.json"), Storage::Local);
    let shared = key("p", "s", Some("a.json"), Storage::Shared);
    state.save(&local, &json!(1)).unwrap();
    state.save(&shared, &json!(2)).unwrap();
    state
        .save(&key("q", "k", Some("b.json"), Storage::Local), &json!(3))
        .unwrap();
    state.writes.flush();
    assert_eq!(state.orphans("p").unwrap(), []);
    let (from, to) = (
        ProjectPath::new("a.json").unwrap(),
        ProjectPath::new("c.json").unwrap(),
    );
    state.rename(&from, &to).unwrap();
    let moved = key("p", "k", Some("c.json"), Storage::Local);
    assert_eq!(state.load(&moved).unwrap(), Some(json!(1)));
    assert_eq!(state.load(&local).unwrap(), None);
    state.rename(&from, &to).unwrap();
    // c.json doesn't exist: both of p's values are orphaned, q's isn't.
    let orphans = state.orphans("p").unwrap();
    let keys: Vec<(&str, Storage)> = orphans
        .iter()
        .map(|k| (k.key.as_str(), k.storage))
        .collect();
    assert_eq!(keys, [("k", Storage::Local), ("s", Storage::Shared)]);
    assert_eq!(orphans[0].attach.as_ref().unwrap().as_str(), "c.json");
    assert_eq!(state.orphans("q").unwrap(), []);
}

#[test]
fn orphans_skip_what_isnt_an_attachment() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let top = ".polywright/local/pipeui/attached";
    let temp = TempProject::named("t")
        .with_file(&format!("{top}/p--loose.json"), "1")
        .with_file(&format!("{top}/.git.d/p--k.json"), "1")
        .with_file(&format!("{top}/gone.md.d/p--k.json"), "1")
        .with_file(&format!("{top}/gone.md.d/notes.txt"), "1");
    let state = PolyState::new(temp.path(), writes(&runtime, 60_000));
    let orphans = state.orphans("p").unwrap();
    assert_eq!(orphans.len(), 1, "{orphans:?}");
    assert_eq!(orphans[0].attach.as_ref().unwrap().as_str(), "gone.md");
}

#[test]
fn a_rename_that_cant_move_says_why() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let top = ".polywright/local/pipeui/attached";
    let temp = TempProject::named("t")
        .with_file(&format!("{top}/a.json.d/p--k.json"), "1")
        .with_file(&format!("{top}/b.json.d/p--k.json/inside"), "1")
        .with_file(&format!("{top}/c.json.d"), "a file");
    let state = PolyState::new(temp.path(), writes(&runtime, 60_000));
    let path = |text: &str| ProjectPath::new(text).unwrap();
    assert!(state.rename(&path("a.json"), &path("b.json")).is_err());
    assert!(state.rename(&path("a.json"), &path("c.json")).is_err());
}
