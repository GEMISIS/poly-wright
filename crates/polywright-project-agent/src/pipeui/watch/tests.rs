use std::time::Instant;

use notify::event::{AccessKind, CreateKind, DataChange, RemoveKind};
use polywright_testkit::{TempProject, every, tracing_guard, wait_until};

use super::*;

type Batches = Arc<Mutex<Vec<Vec<FileChange>>>>;
type Seens = Arc<Mutex<Vec<Seen>>>;

fn recorder() -> (OnSeen, Seens) {
    let seens: Seens = Arc::default();
    let into = seens.clone();
    (Arc::new(move |seen| into.lock().unwrap().push(seen)), seens)
}

fn batches() -> (ChangeSink, Batches) {
    let batches: Batches = Arc::default();
    let into = batches.clone();
    (
        Arc::new(move |batch| into.lock().unwrap().push(batch)),
        batches,
    )
}

fn shared(root: &Path, on_seen: OnSeen) -> Arc<Shared> {
    Arc::new(Shared {
        root: root.to_path_buf(),
        subs: Mutex::default(),
        next: AtomicU64::new(0),
        on_seen,
        live: AtomicBool::new(true),
    })
}

fn event(kind: EventKind, paths: &[&str]) -> DebouncedEvent {
    let mut event = notify::Event::new(kind);
    for path in paths {
        event = event.add_path(PathBuf::from(path));
    }
    DebouncedEvent::new(event, Instant::now())
}

fn path(text: &str) -> ProjectPath {
    ProjectPath::new(text).unwrap()
}

#[test]
fn paths_are_sorted_into_files_panels_and_noise() {
    assert_eq!(classify("src/a.rs"), Class::File);
    assert_eq!(classify(".git/HEAD"), Class::Ignored);
    assert_eq!(classify("a/.GIT/x"), Class::Ignored);
    assert_eq!(classify("web/node_modules/x.js"), Class::Ignored);
    assert_eq!(classify(".polywright/workspace.toml"), Class::Workspace);
    assert_eq!(
        classify(".polywright/panels/tests.json"),
        Class::Panel("tests".into())
    );
    assert_eq!(
        classify(".polywright/panels/tests/transforms/a.js"),
        Class::Panel("tests".into())
    );
    assert_eq!(
        classify(".polywright/local/panels/mine.json"),
        Class::Panel("mine".into())
    );
    assert_eq!(classify(".polywright/panels/Bad.json"), Class::Ignored);
    assert_eq!(
        classify(".polywright/local/pipeui/state/x.json"),
        Class::Ignored
    );
}

#[test]
fn notifications_become_changes_under_the_root() {
    let root = Path::new("/p");
    let exists = |path: &Path| path.to_string_lossy().contains("here");
    let events = [
        event(
            EventKind::Create(CreateKind::File),
            &["/p/new.md", "/elsewhere/x"],
        ),
        event(EventKind::Remove(RemoveKind::File), &["/p/old.md"]),
        event(
            EventKind::Modify(ModifyKind::Data(DataChange::Content)),
            &["/p/here.md"],
        ),
        event(
            EventKind::Modify(ModifyKind::Data(DataChange::Any)),
            &["/p/gone.md"],
        ),
        event(EventKind::Access(AccessKind::Any), &["/p/read.md"]),
        event(
            EventKind::Modify(ModifyKind::Name(RenameMode::Any)),
            &["/p/here2.md"],
        ),
        event(
            EventKind::Modify(ModifyKind::Name(RenameMode::From)),
            &["/p/moved.md"],
        ),
        event(
            EventKind::Modify(ModifyKind::Name(RenameMode::Both)),
            &["/p/a.md", "/p/b.md"],
        ),
        event(
            EventKind::Modify(ModifyKind::Name(RenameMode::Both)),
            &["/x/a.md", "/p/in.md"],
        ),
        event(
            EventKind::Modify(ModifyKind::Name(RenameMode::Both)),
            &["/p/out.md", "/x/b"],
        ),
        event(
            EventKind::Modify(ModifyKind::Name(RenameMode::Both)),
            &["/x/a", "/x/b"],
        ),
        event(EventKind::Other, &["/p"]),
    ];
    let raw = changes(root, &events, &exists);
    assert_eq!(
        raw,
        [
            ("new.md".to_owned(), RawKind::Created),
            ("old.md".to_owned(), RawKind::Removed),
            ("here.md".to_owned(), RawKind::Modified),
            ("gone.md".to_owned(), RawKind::Removed),
            ("here2.md".to_owned(), RawKind::Created),
            ("moved.md".to_owned(), RawKind::Removed),
            ("b.md".to_owned(), RawKind::Renamed("a.md".to_owned())),
            ("in.md".to_owned(), RawKind::Created),
            ("out.md".to_owned(), RawKind::Removed),
        ]
    );
}

#[test]
fn a_batch_reaches_the_watches_that_match_and_says_what_else_changed() {
    let _trace = tracing_guard();
    let (on_seen, seens) = recorder();
    let shared = shared(Path::new("/p"), on_seen);
    let watcher = HubWatcher(shared.clone());
    let (docs_sink, docs) = batches();
    let (src_sink, src) = batches();
    let _docs = watcher.watch(&["docs/**".to_owned()], docs_sink).unwrap();
    let src_watch = watcher.watch(&["src/*".to_owned()], src_sink).unwrap();
    shared.deliver(vec![
        ("docs/a.md".to_owned(), RawKind::Modified),
        (
            "docs/b.md".to_owned(),
            RawKind::Renamed("old/b.md".to_owned()),
        ),
        ("new.md".to_owned(), RawKind::Renamed("src/x".to_owned())),
        ("bad/./x".to_owned(), RawKind::Created),
        (
            "docs/c.md".to_owned(),
            RawKind::Renamed("../c.md".to_owned()),
        ),
        ("gone.md".to_owned(), RawKind::Removed),
        ("docs/n.md".to_owned(), RawKind::Created),
        (
            ".polywright/panels/tests.json".to_owned(),
            RawKind::Modified,
        ),
        (".polywright/workspace.toml".to_owned(), RawKind::Modified),
        (
            ".polywright/local/panels/mine.json".to_owned(),
            RawKind::Renamed(".polywright/local/panels/old.json".to_owned()),
        ),
        (".git/HEAD".to_owned(), RawKind::Modified),
    ]);
    let docs = docs.lock().unwrap().clone();
    assert_eq!(docs.len(), 1);
    let kinds: Vec<(&str, &ChangeKind)> = docs[0]
        .iter()
        .map(|change| (change.path.as_str(), &change.kind))
        .collect();
    assert_eq!(
        kinds,
        [
            ("docs/a.md", &ChangeKind::Modified),
            (
                "docs/b.md",
                &ChangeKind::Renamed {
                    from: path("old/b.md")
                }
            ),
            ("docs/c.md", &ChangeKind::Created),
            ("docs/n.md", &ChangeKind::Created),
        ]
    );
    let src = src.lock().unwrap().clone();
    assert_eq!(src.len(), 1, "a move out of a watched folder reaches it");
    assert_eq!(src[0][0].path.as_str(), "new.md");
    let seens = seens.lock().unwrap().clone();
    assert_eq!(seens.len(), 1);
    assert_eq!(
        seens[0].files,
        [
            "docs/a.md",
            "docs/b.md",
            "new.md",
            "docs/c.md",
            "gone.md",
            "docs/n.md"
        ]
    );
    assert_eq!(
        seens[0].panels,
        BTreeSet::from(["tests".to_owned(), "mine".to_owned(), "old".to_owned()])
    );
    assert!(seens[0].workspace);
    src_watch.cancel();
    src_watch.cancel();
    assert_eq!(shared.subs().len(), 1);
}

#[test]
fn items_records_reach_only_polywright_s_own_watches() {
    assert_eq!(classify(".polywright/items/shot/a.toml"), Class::Item);
    assert_eq!(classify(".polywright/items/shot"), Class::Ignored);
    let (on_seen, seens) = recorder();
    let shared = shared(Path::new("/p"), on_seen);
    let watcher = HubWatcher(shared.clone());
    let (panel_sink, panel) = batches();
    let (own_sink, own) = batches();
    let _panel = watcher.watch(&["**".to_owned()], panel_sink).unwrap();
    let _own = watcher.watch_owned(&["**".to_owned()], own_sink);
    shared.deliver(vec![
        (
            ".polywright/items/shot/a.toml".to_owned(),
            RawKind::Modified,
        ),
        ("art/a.png".to_owned(), RawKind::Modified),
    ]);
    let paths = |got: &Batches| -> Vec<String> {
        got.lock().unwrap()[0]
            .iter()
            .map(|change| change.path.to_string())
            .collect()
    };
    assert_eq!(paths(&panel), ["art/a.png"]);
    assert_eq!(paths(&own), [".polywright/items/shot/a.toml", "art/a.png"]);
    // A record isn't a project file for the web surfaces.
    assert_eq!(seens.lock().unwrap()[0].files, ["art/a.png"]);
}

#[test]
fn a_polling_hub_sees_items_records() {
    let _trace = tracing_guard();
    let temp = TempProject::named("t").with_file(".polywright/items/shot/a.toml", "id = 'a'");
    let (on_seen, _) = recorder();
    let hub = Hub::start(temp.path(), on_seen, Some(Duration::from_millis(20)));
    let (sink, got) = batches();
    let _watch = hub
        .watcher()
        .watch_owned(&[".polywright/items/shot/*.toml".to_owned()], sink);
    std::thread::sleep(Duration::from_millis(80));
    std::fs::write(
        temp.path().join(".polywright/items/shot/a.toml"),
        "id = 'a'\nkind = 'shot'",
    )
    .unwrap();
    wait_until("the record's change is polled", &mut || {
        !got.lock().unwrap().is_empty()
    });
    hub.stop();
}

#[test]
fn nothing_is_delivered_for_noise_an_empty_batch_or_a_stopped_hub() {
    let (on_seen, seens) = recorder();
    let shared = shared(Path::new("/p"), on_seen);
    shared.deliver(Vec::new());
    shared.deliver(vec![(".git/HEAD".to_owned(), RawKind::Modified)]);
    assert!(seens.lock().unwrap().is_empty());
    shared.live.store(false, Ordering::SeqCst);
    shared.deliver(vec![("a.md".to_owned(), RawKind::Modified)]);
    assert!(seens.lock().unwrap().is_empty());
}

#[test]
fn notifications_and_their_failures_are_handled() {
    let _trace = tracing_guard();
    let temp = TempProject::named("t").with_file("a.md", "a");
    let root = dunce::canonicalize(temp.path()).unwrap();
    let (on_seen, seens) = recorder();
    let shared = shared(&root, on_seen);
    let created = root.join("a.md").to_string_lossy().into_owned();
    let gone = root.join("b.md").to_string_lossy().into_owned();
    let events = vec![
        event(EventKind::Any, &[&created]),
        event(EventKind::Any, &[&gone]),
    ];
    notified(&shared, Ok(events));
    notified(&shared, Err(vec![notify::Error::generic("lost")]));
    let seens = seens.lock().unwrap().clone();
    assert_eq!(seens.len(), 1);
    assert_eq!(seens[0].files, ["a.md", "b.md"]);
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
    assert_eq!(
        diff(&before, &after),
        [
            ("changed".to_owned(), RawKind::Modified),
            ("new".to_owned(), RawKind::Created),
            ("gone".to_owned(), RawKind::Removed),
        ]
    );
}

#[test]
fn a_polling_hub_sees_watched_files_and_panels_until_it_stops() {
    let _trace = tracing_guard();
    let temp = TempProject::named("t")
        .with_file("docs/a.md", "a")
        .with_file(".polywright/panels/tests.json", "{}")
        .with_file(".polywright/workspace.toml", "");
    let (on_seen, seens) = recorder();
    let hub = Hub::start(temp.path(), on_seen, Some(Duration::from_millis(20)));
    let (sink, got) = batches();
    let _watch = hub.watcher().watch(&["docs/**".to_owned()], sink).unwrap();
    // Let a poll see the watched file as it is.
    std::thread::sleep(Duration::from_millis(80));
    std::fs::write(temp.path().join("docs/a.md"), "longer").unwrap();
    wait_until("the change is polled", &mut || {
        !got.lock().unwrap().is_empty()
    });
    std::fs::write(temp.path().join(".polywright/panels/tests.json"), "{ }").unwrap();
    wait_until("the panel is polled", &mut || {
        seens
            .lock()
            .unwrap()
            .iter()
            .any(|seen| seen.panels.contains("tests"))
    });
    hub.stop();
    std::thread::sleep(Duration::from_millis(80));
    let count = got.lock().unwrap().len();
    std::fs::write(temp.path().join("docs/a.md"), "after stopping").unwrap();
    std::thread::sleep(Duration::from_millis(80));
    assert_eq!(got.lock().unwrap().len(), count);
}

#[test]
fn a_polling_hub_sees_project_files_no_panel_watches() {
    let _trace = tracing_guard();
    let temp = TempProject::named("t").with_file("art/logo.png", "png");
    let (on_seen, seens) = recorder();
    let hub = Hub::start(temp.path(), on_seen, Some(Duration::from_millis(20)));
    std::fs::write(temp.path().join("art/logo.png"), "a new png").unwrap();
    std::fs::create_dir_all(temp.path().join("site")).unwrap();
    std::fs::write(temp.path().join("site/index.html"), "<p>").unwrap();
    wait_until("the picture and the page are polled", &mut || {
        let seens = seens.lock().unwrap();
        let files: Vec<&String> = seens.iter().flat_map(|seen| &seen.files).collect();
        files.contains(&&"art/logo.png".to_owned())
            && files.contains(&&"site/index.html".to_owned())
    });
    hub.stop();
}

#[test]
fn the_os_notifies_a_hub_of_changes() {
    let _trace = tracing_guard();
    let temp = TempProject::named("t").with_file("docs/a.md", "a");
    let (on_seen, seens) = recorder();
    let hub = Hub::start(temp.path(), on_seen, None);
    let (sink, got) = batches();
    let _watch = hub.watcher().watch(&["docs/**".to_owned()], sink).unwrap();
    // FSEvents may report what happened just before it started; wait for
    // this write's own notification.
    std::thread::sleep(Duration::from_millis(200));
    // Under load the OS may not be live yet and lose the first write, so keep
    // writing fresh content until it reports.
    let file = temp.path().join("docs/b.md");
    let mut rewrite = every(Duration::from_millis(250), |n| {
        std::fs::write(&file, format!("b{n}")).unwrap();
    });
    wait_until("the OS reports the new file", &mut || {
        rewrite();
        got.lock()
            .unwrap()
            .iter()
            .flatten()
            .any(|change| change.path.as_str() == "docs/b.md")
    });
    assert!(
        seens
            .lock()
            .unwrap()
            .iter()
            .any(|seen| seen.files.contains(&"docs/b.md".to_owned()))
    );
    hub.stop();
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
