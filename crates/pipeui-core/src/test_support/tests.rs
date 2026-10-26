//! The fakes themselves, for what the engine and driver tests don't reach.

use serde_json::json;

use super::*;
use crate::host::{ChangeKind, Storage};

/// A project path.
fn path(text: &str) -> ProjectPath {
    ProjectPath::new(text).unwrap()
}

#[test]
fn the_fake_fs_scripts_failures_and_records_writes() {
    let fs = FakeFs::new().with("a.txt", "a");
    let a = path("a.txt");
    fs.fail_read("a.txt", PortError::new(PortErrorKind::Io, "flaky"));
    assert!(fs.read(&a).is_err());
    assert_eq!(fs.read(&a).unwrap().as_deref(), Some(&b"a"[..]));
    fs.fail_write(WriteError::Port(PortError::new(
        PortErrorKind::Denied,
        "no",
    )));
    assert!(fs.write(&a, b"b", Base::Any).is_err());
    let missing = path("b.txt");
    fs.write(&missing, b"b", Base::Absent).unwrap();
    assert_eq!(
        fs.write(&missing, b"c", Base::Absent),
        Err(WriteError::Conflict {
            current: Some(ContentHash::of(b"b"))
        })
    );
    assert_eq!(fs.writes(), vec![("b.txt".to_owned(), Base::Absent)]);
    fs.fail_list(PortError::new(PortErrorKind::Io, "no"));
    assert!(fs.list(&["*".to_owned()]).is_err());
    fs.remove("a.txt");
    assert_eq!(fs.text("a.txt"), None);
}

#[test]
fn the_fake_watcher_matches_renames_from_their_old_path() {
    let watcher = FakeWatcher::new();
    let (tx, rx) = crossbeam_channel::unbounded();
    let sink: ChangeSink = Arc::new(move |changes| {
        let _ = tx.send(changes);
    });
    let _watch = watcher.watch(&["old/*".to_owned()], sink).unwrap();
    let moved = FileChange {
        path: path("new/a"),
        kind: ChangeKind::Renamed {
            from: path("old/a"),
        },
    };
    watcher.change(vec![moved.clone()]);
    assert_eq!(rx.try_recv(), Ok(vec![moved]));
}

#[test]
fn the_fake_host_delivers_to_live_subscriptions_and_answers_in_order() {
    let host = FakeHost::new();
    let call = |node: &str| HostCall {
        panel: "p".to_owned(),
        node: node.to_owned(),
        kind: "records".to_owned(),
        config: serde_json::Map::new(),
        bound: Vec::new(),
        by_user: false,
    };
    host.fail_subscribe(PortError::new(PortErrorKind::Io, "down"));
    let (tx, rx) = crossbeam_channel::unbounded();
    let output: HostOutput = Arc::new(move |result| {
        let _ = tx.send(result);
    });
    assert!(host.subscribe(&call("a"), output.clone()).is_err());
    let a = host.subscribe(&call("a"), output.clone()).unwrap();
    let _b = host.subscribe(&call("b"), output).unwrap();
    host.emit("a", Ok(Vec::new()));
    assert_eq!(rx.try_recv(), Ok(Ok(Vec::new())));
    a.cancel();
    host.emit("a", Ok(Vec::new()));
    assert!(rx.try_recv().is_err());
    assert_eq!(host.subscribed(), vec![call("b")]);
    let input = Named {
        port: "save".to_owned(),
        payload: Payload::json(&json!(1)),
    };
    let error = PortError::new(PortErrorKind::Invalid, "no");
    host.answer(Err(error.clone()));
    assert_eq!(host.send(&call("s"), &input), Err(error));
    assert_eq!(host.send(&call("s"), &input), Ok(Vec::new()));
    assert_eq!(host.sent().len(), 2);
}

#[test]
fn the_fake_runner_streams_held_runs() {
    let runner = FakeRunner::new();
    runner.hold(&["serve"], Vec::new());
    let (tx, rx) = crossbeam_channel::unbounded();
    let sink: StreamSink = Arc::new(move |event| {
        let _ = tx.send(event);
    });
    let command = ResolvedCommand {
        panel: "p".to_owned(),
        node: "n".to_owned(),
        title: "t".to_owned(),
        argv: vec!["serve".to_owned()],
        cwd: None,
        env: Default::default(),
        category: crate::host::CommandCategory::Make,
        timeout_ms: None,
        template: ContentHash(0),
    };
    let _handle = runner.spawn(RunId(4), &command, sink).unwrap();
    runner.script(&["once"], vec![exited(0)]);
    let quick = ResolvedCommand {
        argv: vec!["once".to_owned()],
        ..command.clone()
    };
    let done: StreamSink = Arc::new(|_| {});
    runner.spawn(RunId(5), &quick, done).unwrap().cancel();
    assert_eq!(runner.cancelled(), vec![RunId(5)]);
    runner.send(RunId(4), stdout("up"));
    runner.send(RunId(4), exited(0));
    runner.send(RunId(4), stdout("late"));
    assert_eq!(
        rx.try_iter().collect::<Vec<_>>(),
        vec![stdout("up"), exited(0)]
    );
    assert_eq!(runner.running(), vec![]);
}

#[test]
fn the_fake_state_scripts_failures_removes_and_lists_orphans() {
    let state = FakeState::new();
    let key = StateKey {
        panel: "p".to_owned(),
        key: "k".to_owned(),
        attach: Some(path("a.json")),
        storage: Storage::Local,
    };
    let plain = StateKey {
        attach: None,
        ..key.clone()
    };
    state.save(&key, &json!(1)).unwrap();
    state.save(&plain, &json!(2)).unwrap();
    assert_eq!(state.keys(), vec![key.clone(), plain.clone()]);
    state.fail_load(PortError::new(PortErrorKind::Io, "no"));
    assert!(state.load(&key).is_err());
    assert_eq!(state.orphans("p"), Ok(vec![]));
    state.set_gone(&path("a.json"), true);
    assert_eq!(state.orphans("p"), Ok(vec![key.clone()]));
    assert_eq!(state.orphans("q"), Ok(vec![]));
    state.set_gone(&path("a.json"), false);
    assert_eq!(state.orphans("p"), Ok(vec![]));
    state.rename(&path("a.json"), &path("b.json")).unwrap();
    let key = StateKey {
        attach: Some(path("b.json")),
        ..key
    };
    assert_eq!(state.get(&key), Some(json!(1)));
    assert_eq!(state.get(&plain), Some(json!(2)));
    state.fail_save(PortError::new(PortErrorKind::Io, "no"));
    assert!(state.remove(&key).is_err());
    state.remove(&key).unwrap();
    assert_eq!(state.get(&key), None);
}

#[test]
fn the_clock_spawner_assets_and_transforms() {
    let clock = FakeClock::new(5);
    assert_eq!(clock.wall_ms(), 5 + WALL_OFFSET_MS);
    let spawner = InlineSpawner::new();
    spawner.spawn("job", Box::new(|| {}));
    assert_eq!(spawner.names(), vec!["job".to_owned()]);
    let assets = FakeAssets::new().with("p", "t.js", "x");
    assert_eq!(
        assets.read("p", "t.js").unwrap().as_deref(),
        Some(&b"x"[..])
    );
    assert_eq!(assets.read("p", "u.js"), Ok(None));
    let calls: Calls = Arc::default();
    let run: TransformFn = Arc::new(|_| Ok(Vec::new()));
    let mut transform = FakeTransform::new("t", run, calls.clone());
    let cancel = CancelToken::new();
    assert_eq!(
        transform.run(TransformCall::Value(Vec::new()), &cancel),
        Ok(Vec::new())
    );
    cancel.cancel();
    let error = transform
        .run(TransformCall::Value(Vec::new()), &cancel)
        .unwrap_err();
    assert_eq!(error.kind, TransformErrorKind::Cancelled);
    assert_eq!(lock(&calls).len(), 1);
}

#[test]
fn the_fake_surfaces_record_sessions_sends_and_closes() {
    let surfaces = FakeSurfaces::new();
    surfaces.env("PIPEUI_VIEW", "unix:/s");
    let request = SurfaceRequest {
        panel: "p".to_owned(),
        node: "game".to_owned(),
        run: RunId(1),
        options: crate::doc::SurfaceOptions::default(),
        ports: crate::doc::DeclaredPorts::default(),
    };
    let seen: Arc<Mutex<Vec<SurfaceEvent>>> = Arc::default();
    let into = seen.clone();
    let sink: SurfaceSink = Arc::new(move |event| lock(&into).push(event));
    surfaces.fail_open(PortError::new(PortErrorKind::Unsupported, "no views"));
    assert!(surfaces.open(&request, sink.clone()).is_err());
    let env = surfaces.open(&request, sink).unwrap();
    assert_eq!(env["PIPEUI_VIEW"], "unix:/s");
    assert_eq!(surfaces.opened(), [request]);
    let payload = Payload::text("x");
    surfaces.send(RunId(1), "size", &payload);
    surfaces.send(RunId(2), "size", &payload);
    assert_eq!(surfaces.sent(), [(RunId(1), "size".to_owned(), payload)]);
    assert!(surfaces.report(RunId(1), SurfaceEvent::Title("t".to_owned())));
    assert_eq!(lock(&seen).len(), 1);
    surfaces.close(RunId(1));
    assert!(!surfaces.report(RunId(1), SurfaceEvent::Title("t".to_owned())));
    assert_eq!(surfaces.closed(), [RunId(1)]);
}
