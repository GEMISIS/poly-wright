//! The loop's internals, for paths a correct engine never takes.

use std::sync::{Arc, Mutex};

use serde_json::json;

use super::*;
use crate::driver::DriverEvent;
use crate::engine::tests::graph;
use crate::host::{CommandRunner, TransformCall};
use crate::test_support::{
    FakeAssets, FakeClock, FakeFs, FakeRunner, FakeState, FakeSurfaces, FakeTransforms,
    FakeWatcher, InlineSpawner,
};

/// A loop (not running) over fakes, its watcher, and what it reported.
fn looped() -> (Loop, Arc<FakeWatcher>, Arc<Mutex<Vec<DriverEvent>>>) {
    looped_with(Arc::new(crate::host::NoHostNodes))
}

/// [`looped`], with `host`'s sources and sinks.
fn looped_with(
    host: Arc<dyn crate::host::HostNodes>,
) -> (Loop, Arc<FakeWatcher>, Arc<Mutex<Vec<DriverEvent>>>) {
    let watcher = Arc::new(FakeWatcher::new());
    let ports = Ports {
        fs: Arc::new(FakeFs::new()),
        watcher: watcher.clone(),
        runner: Arc::new(FakeRunner::new()),
        state: Arc::new(FakeState::new()),
        clock: Arc::new(FakeClock::new(0)),
        transforms: Arc::new(FakeTransforms::new()),
        spawner: Arc::new(InlineSpawner::new()),
        assets: Arc::new(FakeAssets::new()),
        surfaces: Arc::new(FakeSurfaces::new()),
        host,
    };
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink_seen = seen.clone();
    let sink: DriverSink = Arc::new(move |event| sink_seen.lock().unwrap().push(event));
    let (_, control) = crossbeam_channel::unbounded();
    (Loop::new(ports, sink, control), watcher, seen)
}

#[test]
fn a_second_watch_for_a_node_replaces_the_first() {
    let (mut worker, watcher, _) = looped();
    let watch = || Effect::Watch {
        node: "n".to_owned(),
        globs: vec!["a".to_owned()],
    };
    worker.effect("p", watch());
    worker.effect("p", watch());
    assert_eq!(watcher.active(), 1);
}

#[test]
fn a_second_subscription_for_a_node_replaces_the_first() {
    let host = Arc::new(crate::test_support::FakeHost::new());
    let (mut worker, _, _) = looped_with(host.clone());
    let call = crate::host::HostCall {
        panel: "p".to_owned(),
        node: "n".to_owned(),
        kind: "records".to_owned(),
        config: serde_json::Map::new(),
        bound: Vec::new(),
        by_user: false,
    };
    worker.effect("p", Effect::Subscribe(call.clone()));
    worker.effect("p", Effect::Subscribe(call));
    assert_eq!(host.subscribed().len(), 1);
}

#[test]
fn running_a_transform_that_isnt_prepared_fails_the_call() {
    let (mut worker, _, _) = looped();
    worker.on_control(Control::Open {
        panel: "p".to_owned(),
        compiled: Box::new(graph().build()),
        mode: EngineMode::Live,
    });
    let run = RunId(7);
    worker.effect(
        "p",
        Effect::RunTransform {
            run,
            node: "t".to_owned(),
            call: TransformCall::Value(Vec::new()),
        },
    );
    match worker.data.try_recv() {
        Ok(Data::Ran(panel, node, ran, None, Err(error))) => {
            assert_eq!((panel.as_str(), node.as_str(), ran), ("p", "t", run));
            assert_eq!(error.message, "the transform isn't prepared");
        }
        _ => panic!("expected a failed call"),
    }
}

#[test]
fn late_results_for_closed_panels_and_cancels_of_unknown_runs_are_harmless() {
    let (mut worker, _, seen) = looped();
    worker.on_data(Data::Prepared(
        "gone".to_owned(),
        "t".to_owned(),
        Err(TransformError::new(TransformErrorKind::Interface, "x")),
    ));
    worker.on_data(Data::Problem("gone".to_owned(), "x".to_owned()));
    worker.on_data(Data::Ran(
        "gone".to_owned(),
        "t".to_owned(),
        RunId(1),
        None,
        Ok(Vec::new()),
    ));
    // A cancel before the process is known: it is cancelled when it is.
    worker.cancel(RunId(2));
    let runner = FakeRunner::new();
    runner.hold(&["x"], Vec::new());
    let command = ResolvedCommand {
        panel: "gone".to_owned(),
        node: "c".to_owned(),
        title: "x".to_owned(),
        argv: vec!["x".to_owned()],
        cwd: None,
        env: Default::default(),
        category: crate::host::CommandCategory::Make,
        timeout_ms: None,
        template: crate::payload::ContentHash(0),
    };
    let sink: StreamSink = Arc::new(|_| {});
    let handle = runner.spawn(RunId(2), &command, sink).unwrap();
    worker.on_data(Data::Spawned("gone".to_owned(), RunId(2), Ok(handle)));
    assert_eq!(runner.cancelled(), vec![RunId(2)]);
    assert!(worker.runs.contains_key(&RunId(2)));
    worker.with_panel("gone", Box::new(|_| {}));
    assert_eq!(seen.lock().unwrap().len(), 0);
    let _ = json!(null);
}

#[test]
fn cancelling_a_running_transform_cancels_its_token() {
    let (mut worker, _, _) = looped();
    let token = CancelToken::new();
    worker.tokens.insert(RunId(3), token.clone());
    worker.cancel(RunId(3));
    assert!(token.is_cancelled());
}
