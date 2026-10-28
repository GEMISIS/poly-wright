use polywright_testkit::{TempProject, tracing_guard, wait_until};

use super::*;

fn jobs(runtime: &tokio::runtime::Runtime) -> Jobs {
    Jobs::untold(runtime.handle().clone())
}

#[test]
fn writes_wait_for_changes_to_settle_and_reads_see_them() {
    let _trace = tracing_guard();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let temp = TempProject::named("t");
    let writes = Debounced::new(jobs(&runtime));
    writes.wait_ms.store(30, Ordering::SeqCst);
    let path = temp.path().join("deep/a.json");
    writes.put(path.clone(), b"1".to_vec());
    writes.put(path.clone(), b"2".to_vec());
    assert_eq!(writes.read(&path).unwrap(), Some(b"2".to_vec()));
    wait_until("the write lands", &mut || path.exists());
    wait_until("nothing waits", &mut || lock(&writes.waiting).is_empty());
    assert_eq!(std::fs::read(&path).unwrap(), b"2");
    assert_eq!(writes.read(&path).unwrap(), Some(b"2".to_vec()));
    assert_eq!(writes.read(&temp.path().join("none.json")).unwrap(), None);
    assert!(writes.read(temp.path()).is_err(), "a folder can't be read");
}

#[test]
fn a_flush_writes_at_once_and_failures_are_only_logged() {
    let _trace = tracing_guard();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let temp = TempProject::named("t").with_file("file", "x");
    let writes = Debounced::new(jobs(&runtime));
    writes.wait_ms.store(30, Ordering::SeqCst);
    let path = temp.path().join("a.json");
    writes.put(path.clone(), b"now".to_vec());
    writes.put(temp.path().join("file/below.json"), b"x".to_vec());
    writes.flush();
    assert_eq!(std::fs::read(&path).unwrap(), b"now");
    // The waits end with nothing left to write.
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(std::fs::read(&path).unwrap(), b"now");
    // One that fails on its own is only logged.
    writes.put(temp.path().join("file/later.json"), b"x".to_vec());
    std::thread::sleep(Duration::from_millis(150));
}

#[test]
fn view_state_is_kept_per_panel_under_local_session() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let temp = TempProject::named("t");
    let sessions = Sessions::new(temp.path(), jobs(&runtime));
    assert_eq!(sessions.load("brand"), None);
    let mut state = ViewState::default();
    state.select("asset", vec!["brand_asset/a".to_owned()]);
    sessions.save("brand", &state);
    assert_eq!(
        sessions.load("brand"),
        Some(state.clone()),
        "seen while waiting"
    );
    sessions.writes.flush();
    let file = temp.path().join(".polywright/local/session/brand.json");
    assert_eq!(sessions.file("brand"), Some(file.clone()));
    assert!(std::fs::read_to_string(&file).unwrap().ends_with("}\n"));
    assert_eq!(
        Sessions::new(temp.path(), jobs(&runtime)).load("brand"),
        Some(state.clone())
    );
    // A bad id names no file; a broken file is no state.
    assert_eq!(sessions.file("../x"), None);
    sessions.save("../x", &state);
    assert_eq!(sessions.load("../x"), None);
    std::fs::write(&file, "{").unwrap();
    assert_eq!(
        Sessions::new(temp.path(), jobs(&runtime)).load("brand"),
        None
    );
}
