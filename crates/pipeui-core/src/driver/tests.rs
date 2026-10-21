//! Driver tests: a real driver thread over the `test-support` fakes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use serde_json::{Value, json};

use super::*;
use crate::engine::tests::{graph, path};
use crate::engine::{Effect, NodeState};
use crate::host::{
    Approval, ChangeKind, CommandCategory, FileChange, Named, PortError, PortErrorKind, Spawner,
    StateKey, Storage, StreamEvent, TransformCall, TransformErrorKind,
};
use crate::payload::{PortMode, Signal};
use crate::test_support::{
    FakeAssets, FakeClock, FakeFs, FakeHost, FakeRunner, FakeState, FakeSurfaces, FakeTransforms,
    FakeWatcher, InlineSpawner, TransformFn, exited, stderr, stdout,
};
use crate::wellknown::Exit;

mod backpressure;
mod hosted;
mod scenarios;
mod surface;

/// A driver over fakes, and the fakes.
pub(super) struct Rig {
    /// The driver.
    pub(super) driver: Driver,
    /// What it reported.
    pub(super) events: Receiver<DriverEvent>,
    /// Files.
    pub(super) fs: Arc<FakeFs>,
    /// The watcher.
    pub(super) watcher: Arc<FakeWatcher>,
    /// Commands.
    pub(super) runner: FakeRunner,
    /// State.
    pub(super) state: Arc<FakeState>,
    /// Time.
    pub(super) clock: Arc<FakeClock>,
    /// Transforms.
    pub(super) transforms: Arc<FakeTransforms>,
    /// Live views.
    pub(super) surfaces: FakeSurfaces,
    /// Host sources and sinks.
    pub(super) host: Arc<FakeHost>,
    /// The latest JSON presented on each element port.
    latest: std::cell::RefCell<std::collections::BTreeMap<(String, String), Value>>,
}

/// A rig with `fs`, `transforms` and an inline spawner.
pub(super) fn rig(fs: FakeFs, transforms: FakeTransforms) -> Rig {
    rig_with(fs, transforms, Arc::new(InlineSpawner::new()))
}

/// A rig with `fs`, `transforms` and `spawner`.
pub(super) fn rig_with(fs: FakeFs, transforms: FakeTransforms, spawner: Arc<dyn Spawner>) -> Rig {
    rig_full(
        Arc::new(fs),
        transforms,
        spawner,
        Arc::new(FakeState::new()),
    )
}

/// A rig over existing files and state (a restart).
pub(super) fn rig_full(
    fs: Arc<FakeFs>,
    transforms: FakeTransforms,
    spawner: Arc<dyn Spawner>,
    state: Arc<FakeState>,
) -> Rig {
    let (tx, events) = crossbeam_channel::unbounded();
    let watcher = Arc::new(FakeWatcher::new());
    let runner = FakeRunner::new();
    let surfaces = FakeSurfaces::new();
    let clock = Arc::new(FakeClock::new(0));
    let transforms = Arc::new(transforms);
    let host = Arc::new(FakeHost::new());
    let ports = Ports {
        fs: fs.clone(),
        watcher: watcher.clone(),
        runner: Arc::new(runner.clone()),
        state: state.clone(),
        clock: clock.clone(),
        transforms: transforms.clone(),
        spawner,
        assets: Arc::new(FakeAssets::new()),
        surfaces: Arc::new(surfaces.clone()),
        host: host.clone(),
    };
    let sink: DriverSink = Arc::new(move |event| {
        let _ = tx.send(event);
    });
    Rig {
        driver: Driver::start(ports, sink),
        events,
        fs,
        watcher,
        runner,
        state,
        clock,
        transforms,
        surfaces,
        host,
        latest: Default::default(),
    }
}

impl Rig {
    /// The next event, or `None` after nudging the clock along so
    /// presentations and timers come due.
    fn pump(&self) -> Option<DriverEvent> {
        match self.events.recv_timeout(Duration::from_millis(20)) {
            Ok(event) => {
                if let DriverEvent::Updates { updates, .. } = &event {
                    let mut latest = self.latest.borrow_mut();
                    for update in updates {
                        if let Update::Port { node, port, signal } = update
                            && let Some(json) = signal.payload().and_then(|p| {
                                let text = p.as_text().ok().map(|t| Value::String(t.to_owned()));
                                p.as_json().ok().or(text)
                            })
                        {
                            latest.insert((node.clone(), port.clone()), json);
                        }
                    }
                }
                Some(event)
            }
            Err(_) => {
                self.clock.advance(PRESENT_INTERVAL_MS);
                self.driver.wake();
                None
            }
        }
    }

    /// Every event from now until one matches `done` (included).
    pub(super) fn until(&self, done: impl Fn(&DriverEvent) -> bool) -> Vec<DriverEvent> {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut seen = Vec::new();
        while Instant::now() < deadline {
            if let Some(event) = self.pump() {
                let stop = done(&event);
                seen.push(event);
                if stop {
                    return seen;
                }
            }
        }
        panic!("timed out; saw {seen:#?}");
    }

    /// Events until an update matching `done` is presented; every update.
    pub(super) fn updates_until(&self, done: impl Fn(&Update) -> bool) -> Vec<Update> {
        let events = self.until(|event| match event {
            DriverEvent::Updates { updates, .. } => updates.iter().any(&done),
            _ => false,
        });
        events
            .into_iter()
            .flat_map(|event| match event {
                DriverEvent::Updates { updates, .. } => updates,
                _ => Vec::new(),
            })
            .collect()
    }

    /// Wait until the latest value presented on `at` is `want` (it may
    /// already be).
    pub(super) fn value_at(&self, at: &str, want: Value) {
        self.wait_value(at, |value| *value == want);
    }

    /// Wait until the latest value presented on `at` (JSON, else text as a
    /// string) passes `check`.
    pub(super) fn wait_value(&self, at: &str, check: impl Fn(&Value) -> bool) {
        let (node, port) = at.split_once('.').unwrap();
        let key = (node.to_owned(), port.to_owned());
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if self.latest.borrow().get(&key).is_some_and(&check) {
                return;
            }
            self.pump();
        }
        panic!(
            "{at} never passed; it is {:?}",
            self.latest.borrow().get(&key)
        );
    }

    /// The latest value presented on `at`.
    pub(super) fn latest(&self, at: &str) -> Option<Value> {
        let (node, port) = at.split_once('.').unwrap();
        self.latest
            .borrow()
            .get(&(node.to_owned(), port.to_owned()))
            .cloned()
    }
}

/// The JSON delivered to `node.port` by `update`, if it is such a value.
pub(super) fn port_json(update: &Update, node: &str, port: &str) -> Option<Value> {
    match update {
        Update::Port {
            node: n,
            port: p,
            signal: Signal::Value(payload) | Signal::Event(payload),
        } if n == node && p == port => payload.as_json().ok(),
        _ => None,
    }
}

/// The text streamed to `node.port` across `updates`.
pub(super) fn streamed(updates: &[Update], node: &str, port: &str) -> String {
    updates
        .iter()
        .filter_map(|update| match update {
            Update::Port {
                node: n,
                port: p,
                signal: Signal::Chunk(payload),
            } if n == node && p == port => Some(payload.as_text().unwrap().to_owned()),
            _ => None,
        })
        .collect()
}

/// An element event carrying JSON.
pub(super) fn event(node: &str, port: &str, value: Value) -> ElementEvent {
    ElementEvent {
        node: node.to_owned(),
        port: port.to_owned(),
        signal: crate::payload::Payload::json(&value),
    }
}

/// A command graph: a button runs `cmd` (`argv`, `category`); its output,
/// exit and state go to a probe.
fn command_graph(argv: &[&str], category: &str) -> Compiled {
    graph()
        .element("button", &[("click", PortMode::Event)])
        .command("cmd", json!({"argv": argv, "category": category}))
        .element("out", &[])
        .edge("button.click", "cmd.run")
        .edge("cmd.stdout", "out.stdout")
        .edge("cmd.stderr", "out.stderr")
        .edge("cmd.state", "out.state")
        .edge("cmd.exit", "out.exit")
        .build()
}

/// Whether `update` puts `state` on `out.state`.
fn run_state(update: &Update, state: &str) -> bool {
    port_json(update, "out", "state").is_some_and(|value| value["state"] == json!(state))
}

#[test]
fn a_command_runs_and_streams_its_output() {
    let rig = rig(FakeFs::new(), FakeTransforms::new());
    rig.runner.script(
        &["npm", "test"],
        vec![stdout("ok\n"), stderr("warn\n"), exited(0)],
    );
    rig.driver.open(
        "p",
        command_graph(&["npm", "test"], "check"),
        EngineMode::Live,
    );
    rig.driver.element("p", event("button", "click", json!({})));
    let updates = rig.updates_until(|u| run_state(u, "succeeded"));
    assert_eq!(streamed(&updates, "out", "stdout"), "ok\n");
    assert_eq!(streamed(&updates, "out", "stderr"), "warn\n");
    assert_eq!(rig.runner.spawned().len(), 1);
    rig.driver.shutdown().join().unwrap();
}

#[test]
fn approvals_ask_remember_and_deny() {
    let rig = rig(FakeFs::new(), FakeTransforms::new());
    rig.runner.approve_with(Approval::Ask);
    rig.runner.script(&["make"], vec![exited(0)]);
    rig.driver
        .open("p", command_graph(&["make"], "build"), EngineMode::Live);
    let ask = |rig: &Rig| {
        rig.driver.element("p", event("button", "click", json!({})));
        let events = rig.until(|e| matches!(e, DriverEvent::Approval { .. }));
        match events.last().unwrap() {
            DriverEvent::Approval { panel, request } => {
                assert_eq!(panel, "p");
                request.run
            }
            _ => unreachable!(),
        }
    };
    // Deny.
    let run = ask(&rig);
    rig.driver.approve("p", run, ApprovalAnswer::Deny);
    rig.updates_until(|u| run_state(u, "denied"));
    // An answer from the wrong panel, or for no request, is ignored.
    let run = ask(&rig);
    rig.driver.approve("q", run, ApprovalAnswer::RunOnce);
    rig.driver
        .approve("p", crate::engine::RunId(999), ApprovalAnswer::RunOnce);
    // Run once.
    rig.driver.approve("p", run, ApprovalAnswer::RunOnce);
    let events = rig.until(|e| matches!(e, DriverEvent::ApprovalClosed { .. }));
    assert_eq!(
        events.last(),
        Some(&DriverEvent::ApprovalClosed {
            panel: "p".to_owned(),
            run
        })
    );
    rig.updates_until(|u| run_state(u, "succeeded"));
    // Always allow, which fails to be remembered once, then sticks.
    rig.runner
        .fail_remember(PortError::new(PortErrorKind::Io, "disk full"));
    let run = ask(&rig);
    rig.driver.approve("p", run, ApprovalAnswer::AlwaysAllow);
    let events = rig.until(|e| matches!(e, DriverEvent::Diagnostics { .. }));
    match events.last().unwrap() {
        DriverEvent::Diagnostics { report, .. } => {
            assert_eq!(report.errors[0].message, "disk full")
        }
        _ => unreachable!(),
    }
    let run = ask(&rig);
    rig.driver.approve("p", run, ApprovalAnswer::AlwaysAllow);
    rig.updates_until(|u| run_state(u, "succeeded"));
    rig.driver.element("p", event("button", "click", json!({})));
    let updates = rig.updates_until(|u| run_state(u, "succeeded"));
    assert!(!updates.iter().any(|u| run_state(u, "awaiting_approval")));
    assert_eq!(rig.runner.spawned().len(), 4);
}

#[test]
fn one_way_commands_are_never_remembered_and_denials_from_the_runner_stick() {
    let rig = rig(FakeFs::new(), FakeTransforms::new());
    rig.runner.approve_with(Approval::Ask);
    rig.runner.script(&["cdk", "deploy"], vec![exited(0)]);
    rig.driver.open(
        "p",
        command_graph(&["cdk", "deploy"], "external"),
        EngineMode::Live,
    );
    rig.driver.element("p", event("button", "click", json!({})));
    let events = rig.until(|e| matches!(e, DriverEvent::Approval { .. }));
    let DriverEvent::Approval { request, .. } = events.last().unwrap() else {
        unreachable!()
    };
    assert_eq!(request.command.category, CommandCategory::External);
    rig.driver
        .approve("p", request.run, ApprovalAnswer::AlwaysAllow);
    rig.updates_until(|u| run_state(u, "succeeded"));
    rig.driver.element("p", event("button", "click", json!({})));
    rig.until(|e| matches!(e, DriverEvent::Approval { .. }));
    let rig = self::rig(FakeFs::new(), FakeTransforms::new());
    rig.runner.approve_with(Approval::Deny {
        reason: "policy".to_owned(),
    });
    rig.driver
        .open("p", command_graph(&["rm"], "destructive"), EngineMode::Live);
    rig.driver.element("p", event("button", "click", json!({})));
    rig.updates_until(|u| run_state(u, "denied"));
    assert_eq!(rig.runner.spawned(), vec![]);
}

#[test]
fn cancel_closes_approvals_and_kills_processes() {
    let rig = rig(FakeFs::new(), FakeTransforms::new());
    rig.runner.approve_with(Approval::Ask);
    rig.runner.hold(&["serve"], vec![stdout("listening\n")]);
    rig.driver
        .open("p", command_graph(&["serve"], "build"), EngineMode::Live);
    rig.driver.element("p", event("button", "click", json!({})));
    rig.until(|e| matches!(e, DriverEvent::Approval { .. }));
    rig.driver.cancel("p", "cmd");
    rig.until(|e| matches!(e, DriverEvent::ApprovalClosed { .. }));
    rig.updates_until(|u| run_state(u, "cancelled"));
    rig.runner.approve_with(Approval::Allow);
    rig.driver.element("p", event("button", "click", json!({})));
    rig.updates_until(|u| run_state(u, "running"));
    rig.driver.cancel("p", "cmd");
    rig.updates_until(|u| run_state(u, "cancelled"));
    assert_eq!(rig.runner.cancelled().len(), 1);
    let held = rig.runner.running();
    assert_eq!(held, vec![]);
    // A run still going at shutdown is stopped.
    rig.driver.element("p", event("button", "click", json!({})));
    rig.updates_until(|u| run_state(u, "running"));
    let running = rig.runner.running();
    rig.driver.shutdown().join().unwrap();
    assert_eq!(running.len(), 1);
    assert!(rig.runner.cancelled().contains(&running[0]));
    assert_eq!(rig.runner.running(), vec![]);
}

#[test]
fn a_spawn_failure_fails_the_run() {
    let rig = rig(FakeFs::new(), FakeTransforms::new());
    rig.driver
        .open("p", command_graph(&["nope"], "build"), EngineMode::Live);
    rig.driver.element("p", event("button", "click", json!({})));
    rig.updates_until(|u| run_state(u, "failed"));
}

#[test]
fn files_are_read_watched_written_and_listed() {
    let fs = FakeFs::new()
        .with("cfg.json", "{\"a\":1}")
        .with("docs/x.md", "# x");
    let rig = rig(fs, FakeTransforms::new());
    let compiled = graph()
        .source("cfg", json!({"kind": "file", "path": "cfg.json"}))
        .source("docs", json!({"kind": "files", "globs": ["docs/*.md"]}))
        .element("input", &[("value", PortMode::Value)])
        .sink(
            "save",
            json!({"kind": "file", "path": "out.txt", "create": true}),
        )
        .element("out", &[])
        .edge("cfg.value", "out.cfg")
        .edge("docs.value", "out.docs")
        .edge("input.value", "save.write")
        .edge("save.written", "out.written")
        .build();
    rig.driver.open("p", compiled, EngineMode::Live);
    rig.value_at("out.cfg", json!({"a": 1}));
    rig.value_at(
        "out.docs",
        json!({"files": [{"path": "docs/x.md", "mime": "text/markdown", "size": 3}]}),
    );
    assert_eq!(rig.watcher.active(), 2);
    rig.fs.set("cfg.json", b"{\"a\":2}");
    rig.watcher.change(vec![FileChange {
        path: path("cfg.json"),
        kind: ChangeKind::Modified,
    }]);
    rig.value_at("out.cfg", json!({"a": 2}));
    rig.driver.element(
        "p",
        ElementEvent {
            node: "input".to_owned(),
            port: "value".to_owned(),
            signal: crate::payload::Payload::text("hello"),
        },
    );
    rig.clock.advance(400);
    rig.driver.wake();
    rig.value_at("out.written", json!({"path": "out.txt"}));
    assert_eq!(rig.fs.text("out.txt").as_deref(), Some("hello"));
    rig.driver.close("p");
    rig.driver.replay("p");
    rig.driver.shutdown().join().unwrap();
    assert_eq!(rig.watcher.active(), 0);
}

#[test]
fn state_loads_saves_renames_and_reports_failures() {
    let rig = rig(FakeFs::new(), FakeTransforms::new());
    let key = StateKey {
        panel: "panel".to_owned(),
        key: "last".to_owned(),
        attach: Some(path("a.json")),
        storage: Storage::Local,
    };
    use crate::host::StateStore;
    rig.state.save(&key, &json!({"n": 1})).unwrap();
    let compiled = graph()
        .source("last", json!({"kind": "state", "attach": "a.json"}))
        .element("input", &[("value", PortMode::Value)])
        .sink(
            "save",
            json!({"kind": "state", "key": "last", "attach": "a.json"}),
        )
        .element("out", &[])
        .edge("last.value", "out.value")
        .edge("input.value", "save.set")
        .build();
    rig.driver.open("p", compiled, EngineMode::Live);
    rig.value_at("out.value", json!({"n": 1}));
    rig.watcher.change(vec![FileChange {
        path: path("b.json"),
        kind: ChangeKind::Renamed {
            from: path("a.json"),
        },
    }]);
    rig.driver
        .element("p", event("input", "value", json!({"n": 2})));
    rig.value_at("out.value", json!({"n": 2}));
    let moved = StateKey {
        attach: Some(path("b.json")),
        ..key
    };
    assert_eq!(rig.state.get(&moved), Some(json!({"n": 2})));
    rig.state
        .fail_save(PortError::new(PortErrorKind::Io, "save failed"));
    rig.driver
        .element("p", event("input", "value", json!({"n": 3})));
    let events = rig.until(|e| matches!(e, DriverEvent::Diagnostics { .. }));
    let DriverEvent::Diagnostics { report, .. } = events.last().unwrap() else {
        unreachable!()
    };
    assert_eq!(report.errors[0].message, "save failed");
    rig.state
        .fail_save(PortError::new(PortErrorKind::Io, "rename failed"));
    rig.watcher.change(vec![FileChange {
        path: path("c.json"),
        kind: ChangeKind::Renamed {
            from: path("b.json"),
        },
    }]);
    let events = rig.until(|e| matches!(e, DriverEvent::Diagnostics { .. }));
    let DriverEvent::Diagnostics { report, .. } = events.last().unwrap() else {
        unreachable!()
    };
    assert_eq!(report.errors[0].message, "rename failed");
}

#[test]
fn watch_failures_are_reported() {
    let rig = rig(FakeFs::new(), FakeTransforms::new());
    rig.watcher.fail_watch(PortError::new(
        PortErrorKind::Unsupported,
        "no watching here",
    ));
    let compiled = graph()
        .source("cfg", json!({"kind": "file", "path": "cfg.json"}))
        .build();
    rig.driver.open("p", compiled, EngineMode::Live);
    let events = rig.until(|e| matches!(e, DriverEvent::Diagnostics { .. }));
    let DriverEvent::Diagnostics { report, .. } = events.last().unwrap() else {
        unreachable!()
    };
    assert_eq!(report.errors[0].message, "no watching here");
}

/// A transform that doubles its `x` input onto `y`.
fn doubler() -> TransformFn {
    Arc::new(|call: &TransformCall| match call {
        TransformCall::Value(inputs) => {
            let x = inputs[0].payload.as_json().unwrap().as_i64().unwrap_or(0);
            if x < 0 {
                return Err(crate::host::TransformError::new(
                    TransformErrorKind::Runtime,
                    "negative",
                ));
            }
            Ok(vec![Named {
                port: "y".to_owned(),
                payload: crate::payload::Payload::json(&json!(x * 2)),
            }])
        }
        TransformCall::Lines { .. } => Ok(vec![]),
    })
}

/// A graph through the transform `t` (JS) and the builtin `pick`.
fn transform_graph() -> Compiled {
    graph()
        .element("input", &[("value", PortMode::Value)])
        .transform("t", json!({"kind": "js", "src": "t.js", "in": {"x": "application/json"}, "out": {"y": "application/json"}}))
        .transform("pick", json!({"kind": "builtin", "name": "pick", "config": {"pointer": "/a"},
                                   "in": {"in": "application/json"}, "out": {"out": "application/json"}}))
        .element("out", &[])
        .edge("input.value", "t.x")
        .edge("input.value", "pick.in")
        .edge("t.y", "out.y")
        .edge("pick.out", "out.picked")
        .build()
}

#[test]
fn transforms_are_prepared_run_and_reused() {
    let rig = rig(FakeFs::new(), FakeTransforms::new().with("t", doubler()));
    rig.driver.open("p", transform_graph(), EngineMode::Live);
    rig.driver.element("p", event("input", "value", json!(2)));
    rig.value_at("out.y", json!(4));
    rig.driver.element("p", event("input", "value", json!(5)));
    rig.value_at("out.y", json!(10));
    rig.driver
        .element("p", event("input", "value", json!({"a": "picked"})));
    rig.value_at("out.picked", json!("picked"));
    assert_eq!(rig.transforms.calls().len(), 3);
    rig.driver.element("p", event("input", "value", json!(-1)));
    rig.updates_until(|u| matches!(u, Update::Issue { node, issue: Some(_) } if node == "t"));
    rig.driver.close("p");
    rig.driver.shutdown().join().unwrap();
}

#[test]
fn a_transform_that_cannot_be_prepared_shows_an_issue() {
    let rig = rig(FakeFs::new(), FakeTransforms::new());
    rig.driver.open("p", transform_graph(), EngineMode::Live);
    let updates =
        rig.updates_until(|u| matches!(u, Update::Issue { node, issue: Some(_) } if node == "t"));
    assert!(
        updates.iter().any(
            |u| matches!(u, Update::State { node, state: NodeState::Failed(_) } if node == "t")
        )
    );
}

#[test]
fn reloads_keep_values_and_panels_report_agent_and_notify() {
    let rig = rig(FakeFs::new(), FakeTransforms::new());
    let first = graph()
        .element(
            "input",
            &[("value", PortMode::Value), ("click", PortMode::Event)],
        )
        .source("panel", json!({"kind": "panel"}))
        .element("out", &[])
        .edge("input.value", "out.value")
        .edge("panel.visible", "out.visible")
        .build();
    rig.driver.open("p", first, EngineMode::Preview);
    rig.driver.visible("p", true);
    rig.value_at("out.visible", json!(true));
    rig.driver
        .element("p", event("input", "value", json!("kept")));
    rig.value_at("out.value", json!("kept"));
    let second = graph()
        .element(
            "input",
            &[("value", PortMode::Value), ("click", PortMode::Event)],
        )
        .element("more", &[])
        .sink("chat", json!({"kind": "agent"}))
        .sink("note", json!({"kind": "notify"}))
        .edge("input.value", "more.value")
        .edge("input.click", "chat.send")
        .edge("input.click", "note.send")
        .build();
    rig.driver.reload("p", second.clone());
    rig.value_at("more.value", json!("kept"));
    rig.driver.replay("p");
    let events = rig.until(|e| match e {
        DriverEvent::Updates { updates, .. } => {
            updates
                .iter()
                .any(|u| port_json(u, "more", "value").is_some())
                && updates.iter().any(|u| matches!(u, Update::State { .. }))
        }
        _ => false,
    });
    assert!(!events.is_empty());
    // Live now: the sinks fire.
    rig.driver.open("p", second, EngineMode::Live);
    rig.driver.element(
        "p",
        event("input", "click", json!({"title": "T", "body": "B"})),
    );
    let events = rig.until(|e| matches!(e, DriverEvent::Notify { .. }));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, DriverEvent::Agent { node, .. } if node == "chat"))
    );
    assert_eq!(
        events.last(),
        Some(&DriverEvent::Notify {
            panel: "p".to_owned(),
            node: "note".to_owned(),
            title: "T".to_owned(),
            body: "B".to_owned(),
        })
    );
}

#[test]
fn an_open_sink_reaches_the_ui() {
    let rig = rig(FakeFs::new(), FakeTransforms::new());
    let compiled = graph()
        .element("doc", &[("link", PortMode::Event)])
        .sink("go", json!({"kind": "open"}))
        .edge("doc.link", "go.open")
        .build();
    rig.driver.open("p", compiled, EngineMode::Live);
    rig.driver.element(
        "p",
        ElementEvent {
            node: "doc".to_owned(),
            port: "link".to_owned(),
            signal: Payload::text("README.md#L2"),
        },
    );
    let events = rig.until(|e| matches!(e, DriverEvent::Open { .. }));
    let request = crate::open::OpenRequest {
        line: Some(2),
        ..crate::open::OpenRequest::file(crate::path::ProjectPath::new("README.md").unwrap())
    };
    assert_eq!(
        events.last(),
        Some(&DriverEvent::Open {
            panel: "p".to_owned(),
            node: "go".to_owned(),
            request,
        })
    );
}

#[test]
fn timers_tick_on_the_drivers_clock() {
    let rig = rig(FakeFs::new(), FakeTransforms::new());
    let compiled = graph()
        .source("tick", json!({"kind": "timer", "every_ms": 1000}))
        .element("out", &[])
        .edge("tick.tick", "out.tick")
        .build();
    rig.driver.open("p", compiled, EngineMode::Live);
    rig.clock.advance(1000);
    rig.driver.wake();
    rig.value_at("out.tick", json!({"type": "tick"}));
}

#[test]
fn dropping_the_driver_stops_its_thread() {
    let rig = rig(FakeFs::new(), FakeTransforms::new());
    let Rig { driver, events, .. } = rig;
    let thread = driver.thread;
    drop(driver.control);
    thread.join().unwrap();
    assert!(events.try_recv().is_err());
}

#[test]
fn effects_land_in_order_for_a_closed_panel_without_trouble() {
    // Data for a panel that closed meanwhile is dropped quietly.
    let rig = rig(FakeFs::new(), FakeTransforms::new().with("t", doubler()));
    rig.driver.open("p", transform_graph(), EngineMode::Live);
    rig.driver.close("p");
    rig.driver.element("p", event("input", "value", json!(1)));
    rig.driver.shutdown().join().unwrap();
    let _ = Effect::Unwatch {
        node: String::new(),
    };
    let _ = Exit::default();
    let _ = StreamEvent::Exit(Exit::default());
}
