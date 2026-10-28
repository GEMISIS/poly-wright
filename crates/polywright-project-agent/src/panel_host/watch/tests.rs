use std::time::Instant;

use notify::EventKind;
use notify_debouncer_full::DebouncedEvent;
use polywright_testkit::{TempProject, tracing_guard, wait_until};

use super::*;

type Seens = Arc<Mutex<Vec<Seen>>>;

fn recorder() -> (OnSeen, Seens) {
    let seens: Seens = Arc::default();
    let into = seens.clone();
    (Arc::new(move |seen| into.lock().unwrap().push(seen)), seens)
}

fn shared(root: &Path, on_seen: OnSeen) -> Arc<Shared> {
    Arc::new(Shared {
        root: root.to_path_buf(),
        on_seen,
        live: AtomicBool::new(true),
        noise: Mutex::new(Noise::of(root)),
    })
}

fn event(paths: &[&Path]) -> DebouncedEvent {
    let mut event = notify::Event::new(EventKind::Any);
    for path in paths {
        event = event.add_path(path.to_path_buf());
    }
    DebouncedEvent::new(event, Instant::now())
}

fn seen_of(paths: &[&str]) -> Seen {
    let noise = Noise::of(Path::new("/polywright-no-such-project"));
    let mut seen = Seen::default();
    for path in paths {
        classify(path, &noise, &mut seen);
    }
    seen
}

#[test]
fn build_output_caches_and_what_the_project_ignores_go_nowhere() {
    let seen = seen_of(&[
        "target/debug/app",
        "web/dist/main.js",
        "build/out.o",
        ".venv/lib/x.py",
        "src/__pycache__/a.pyc",
        ".next/cache/x",
        "src/main.rs",
        "src/main.rs",
        ".polywright/items/note/a.yaml",
        ".polywright/items/note/a.yaml",
    ]);
    // Each once, however often a batch names it.
    assert_eq!(seen.files, ["src/main.rs"]);
    assert_eq!(seen.records.len(), 1);
    // The project's .gitignore, read again when it changes.
    let temp = TempProject::named("t");
    let root = dunce::canonicalize(temp.path()).unwrap();
    let (on_seen, seens) = recorder();
    let shared = shared(&root, on_seen);
    shared.deliver(vec!["out/a.txt".to_owned()], false);
    assert_eq!(seens.lock().unwrap()[0].files, ["out/a.txt"]);
    std::fs::write(root.join(GITIGNORE), "out/\n*.log\n").unwrap();
    let batch = [".gitignore", "out/a.txt", "run.log", "notes.md"].map(str::to_owned);
    shared.deliver(batch.to_vec(), false);
    assert_eq!(seens.lock().unwrap()[1].files, [".gitignore", "notes.md"]);
    // Ignored, a polled batch still checks the parts' files.
    shared.deliver(vec!["out/b.txt".to_owned()], true);
    assert!(seens.lock().unwrap()[2].polled);
    assert!(seens.lock().unwrap()[2].files.is_empty());
}

#[test]
fn paths_are_sorted_into_panels_the_workspace_and_records() {
    let seen = seen_of(&[
        ".polywright/workspace.yaml",
        ".polywright/panels/brand.yaml",
        ".polywright/local/panels/mine.yaml",
        ".polywright/panels/Bad.yaml",
        ".polywright/panels/old.json",
        ".polywright/items/note/a.yaml",
        ".polywright/kinds/note.yaml",
        ".polywright/local/session/brand.json",
    ]);
    assert!(seen.workspace);
    let panels = BTreeSet::from(["brand".to_owned(), "mine".to_owned()]);
    assert_eq!(seen.panels, panels);
    assert_eq!(
        seen.records,
        [
            PathBuf::from(".polywright/items/note/a.yaml"),
            PathBuf::from(".polywright/kinds/note.yaml")
        ]
    );
    // Tasks and agents, which panels read as items, each once.
    let core = seen_of(&[
        ".polywright/tasks/task_1.json",
        ".polywright/tasks/task_1.json",
        ".polywright/agents/coder.toml",
        ".polywright/tasks/notes.txt",
    ]);
    assert_eq!(core.core, ["task/task_1", "agent/coder"]);
    assert!(seen_of(&[".polywright", ".git/HEAD", "web/node_modules/x.js"]).is_empty());
    assert_eq!(
        seen_of(&["README.md", "art/a.png"]).files,
        ["README.md", "art/a.png"]
    );
}

#[test]
fn notifications_under_the_root_are_delivered_until_the_hub_stops() {
    let _trace = tracing_guard();
    let temp = TempProject::named("t");
    let root = dunce::canonicalize(temp.path()).unwrap();
    let (on_seen, seens) = recorder();
    let shared = shared(&root, on_seen);
    let panel = root.join(".polywright/panels/brand.yaml");
    let outside = std::env::temp_dir().join("elsewhere.yaml");
    notified(&shared, Ok(vec![event(&[&panel, &outside, &root])]));
    notified(&shared, Err(vec![notify::Error::generic("lost")]));
    // Noise delivers nothing.
    notified(&shared, Ok(vec![event(&[&root.join(".git/HEAD")])]));
    assert_eq!(seens.lock().unwrap().len(), 1);
    assert!(seens.lock().unwrap()[0].panels.contains("brand"));
    shared.live.store(false, Ordering::SeqCst);
    notified(&shared, Ok(vec![event(&[&panel])]));
    assert_eq!(
        seens.lock().unwrap().len(),
        1,
        "a stopped hub delivers nothing"
    );
}

#[test]
fn polling_compares_stamps() {
    let stamp = |len| Some((None, len));
    let before = BTreeMap::from([
        ("same".to_owned(), stamp(1)),
        ("changed".to_owned(), stamp(1)),
        ("gone".to_owned(), stamp(1)),
    ]);
    let after = BTreeMap::from([
        ("same".to_owned(), stamp(1)),
        ("changed".to_owned(), stamp(2)),
        ("new".to_owned(), stamp(1)),
    ]);
    assert_eq!(diff(&before, &after), ["changed", "new", "gone"]);
}

#[test]
fn a_polling_hub_sees_panels_and_records_until_it_stops() {
    let _trace = tracing_guard();
    let temp = TempProject::named("t")
        .with_file(".polywright/panels/brand.yaml", "panel_id: brand\n")
        .with_file(".polywright/workspace.yaml", "");
    let (on_seen, seens) = recorder();
    let hub = Hub::start(temp.path(), on_seen, Some(Duration::from_millis(20)));
    let record = temp.path().join(".polywright/items/note/a.yaml");
    std::fs::create_dir_all(record.parent().unwrap()).unwrap();
    std::fs::write(&record, "fields: {}\n").unwrap();
    std::fs::write(
        temp.path().join(".polywright/panels/brand.yaml"),
        "panel_id: brand\ntitle: B\n",
    )
    .unwrap();
    wait_until("the poll sees both", &mut || {
        let seens = seens.lock().unwrap();
        let panel = seens.iter().any(|seen| seen.panels.contains("brand"));
        let item = seens.iter().any(|seen| !seen.records.is_empty());
        panel && item
    });
    hub.stop();
    let seen = seens.lock().unwrap().len();
    std::fs::write(
        temp.path().join(".polywright/workspace.yaml"),
        "panels: []\n",
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(seens.lock().unwrap().len(), seen, "stopped");
}

#[test]
fn the_os_notifications_start_and_stop_with_the_hub() {
    let temp = TempProject::named("t").with_dir(".polywright/panels");
    let (on_seen, seens) = recorder();
    let hub = Hub::start(temp.path(), on_seen, None);
    assert!(hub.debouncer.lock().unwrap().is_some(), "the OS watches");
    // What the debouncer hands its handler reaches the hub's callback.
    let mut handle = handler(Arc::clone(&hub.shared));
    let file = hub.shared.root.join(".polywright/panels/brand.yaml");
    handle(Ok(vec![event(&[&file])]));
    assert!(
        seens
            .lock()
            .unwrap()
            .iter()
            .any(|seen| seen.panels.contains("brand"))
    );
    hub.stop();
    assert!(hub.debouncer.lock().unwrap().is_none(), "stopped");
    let delivered = seens.lock().unwrap().len();
    handle(Ok(vec![event(&[&file])]));
    assert_eq!(
        seens.lock().unwrap().len(),
        delivered,
        "nothing after it stops"
    );
}

#[test]
fn a_hub_polls_where_the_os_cant_watch() {
    let _trace = tracing_guard();
    let temp = TempProject::named("t");
    let missing = temp.path().join("not-there");
    let (on_seen, _) = recorder();
    let hub = Hub::start(&missing, on_seen, None);
    assert!(hub.debouncer.lock().unwrap().is_none(), "it polls instead");
    hub.stop();
}
