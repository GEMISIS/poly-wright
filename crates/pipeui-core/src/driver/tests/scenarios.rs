//! The recipe panels end to end: real documents, compiled, on a driver
//! over fakes (JS transforms replaced by Rust functions that do the same).

use super::*;
use crate::catalog::Catalog;
use crate::compile::compile;
use crate::payload::Payload;
use crate::recipes;

/// A recipe, compiled.
fn recipe(name: &str) -> Compiled {
    let recipe = recipes::get(name).unwrap();
    compile(&recipe.document(), &Catalog::baseline(), &recipe.reader()).unwrap()
}

/// A named JSON output.
fn out(port: &str, value: Value) -> Named {
    Named {
        port: port.to_owned(),
        payload: Payload::json(&value),
    }
}

/// The value of input `port` in a value call.
fn input(call: &TransformCall, port: &str) -> Option<Value> {
    match call {
        TransformCall::Value(inputs) => inputs
            .iter()
            .find(|named| named.port == port)
            .map(|named| named.payload.as_json().unwrap()),
        TransformCall::Lines { .. } => None,
    }
}

/// `summarize.js`, in Rust, for a report that is a list of problems.
fn summarize() -> TransformFn {
    Arc::new(|call: &TransformCall| {
        let report = input(call, "report").unwrap();
        let history = input(call, "history").unwrap_or(json!([]));
        let count = report.as_array().map_or(0, Vec::len);
        let status = match count {
            0 => json!({"level": "ok", "text": "No problems"}),
            1 => json!({"level": "error", "text": "1 problem"}),
            n => json!({"level": "error", "text": format!("{n} problems")}),
        };
        let mut next = history.as_array().unwrap().clone();
        next.push(json!({"run": format!("#{}", next.len() + 1), "problems": count}));
        Ok(vec![
            out("status", status),
            out("problems", json!({"rows": report})),
            out("history", Value::Array(next)),
        ])
    })
}

/// `when-watching.js`, in Rust. Its `run` output is a value port, so each
/// signal must differ from the last to get through (the real script
/// includes the change; a count stands in for it here).
fn when_watching() -> TransformFn {
    let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    Arc::new(move |call: &TransformCall| {
        if input(call, "watch") == Some(json!(true)) {
            let n = count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            return Ok(vec![out("run", json!({"type": "changed", "value": n}))]);
        }
        Ok(vec![])
    })
}

/// A check's report: `problems` problems.
fn report(problems: usize) -> String {
    let problem = json!({"where": "chapter-2.md:14", "message": "\"teh\" is misspelt"});
    Value::Array(vec![problem; problems]).to_string()
}

/// The check's argv.
const CHECK: [&str; 2] = ["./check", "--json"];

/// The Checks transforms.
fn checks_transforms() -> FakeTransforms {
    FakeTransforms::new()
        .with("summarize", summarize())
        .with("when-watching", when_watching())
}

#[test]
fn checks_run_summarize_and_keep_history_across_a_restart() {
    let fs = Arc::new(FakeFs::new());
    let state = Arc::new(FakeState::new());
    let rig = rig_full(
        fs.clone(),
        checks_transforms(),
        Arc::new(InlineSpawner::new()),
        state.clone(),
    );
    rig.runner.script(
        &CHECK,
        vec![
            stderr("chapter-2.md: 1 problem\n"),
            stdout(&report(1)),
            exited(1),
        ],
    );
    rig.driver
        .open("checks", recipe("check-runner"), EngineMode::Live);
    rig.value_at("on-save.value", json!(false));
    rig.driver
        .element("checks", event("run", "click", json!({"type": "click"})));
    let updates = rig.updates_until(|u| matches!(u, Update::Port { port, .. } if port == "append"));
    assert_eq!(
        streamed(&updates, "log", "append"),
        "chapter-2.md: 1 problem\n"
    );
    rig.value_at(
        "status.value",
        json!({"level": "error", "text": "1 problem"}),
    );
    rig.wait_value("trend.value", |v| v["labels"] == json!(["#1"]));
    let key = StateKey {
        panel: "checks".to_owned(),
        key: "history".to_owned(),
        attach: None,
        storage: Storage::Local,
    };
    assert_eq!(state.get(&key), Some(json!([{"run": "#1", "problems": 1}])));
    rig.driver.shutdown().join().unwrap();

    // A restart: the history comes back from state before any run.
    let rig = rig_full(
        fs,
        checks_transforms(),
        Arc::new(InlineSpawner::new()),
        state.clone(),
    );
    rig.driver
        .open("checks", recipe("check-runner"), EngineMode::Live);
    rig.wait_value("trend.value", |v| v["labels"] == json!(["#1"]));
    rig.value_at("on-save.value", json!(false));
    rig.runner
        .script(&CHECK, vec![stdout(&report(0)), exited(0)]);
    rig.driver
        .element("checks", event("run", "click", json!({"type": "click"})));
    rig.value_at(
        "status.value",
        json!({"level": "ok", "text": "No problems"}),
    );
    rig.wait_value("trend.value", |v| v["labels"] == json!(["#1", "#2"]));
}

#[test]
fn checks_run_on_save_with_a_loop_guard() {
    let rig = rig(FakeFs::new(), checks_transforms());
    rig.runner
        .script(&CHECK, vec![stdout(&report(0)), exited(0)]);
    rig.driver
        .open("checks", recipe("check-runner"), EngineMode::Live);
    rig.value_at("on-save.value", json!(false));
    let change = || {
        rig.watcher.change(vec![FileChange {
            path: path("src/a.js"),
            kind: ChangeKind::Modified,
        }]);
    };
    // Off: a save runs nothing.
    change();
    rig.clock.advance(1000);
    rig.driver.wake();
    rig.driver
        .element("checks", event("on-save", "value", json!(true)));
    rig.value_at("on-save.value", json!(true));
    assert_eq!(rig.runner.spawned().len(), 0);
    // On: a save runs the check after the debounce.
    change();
    rig.clock.advance(600);
    rig.driver.wake();
    rig.value_at(
        "status.value",
        json!({"level": "ok", "text": "No problems"}),
    );
    rig.wait_value("busy.value", |v| v["state"] == json!("succeeded"));
    let first = rig.latest("busy.value").unwrap()["run"].clone();
    assert_eq!(rig.runner.spawned().len(), 1);
    // The run's own writes come back within the guard: no second run.
    change();
    rig.clock.advance(600);
    rig.driver.wake();
    rig.driver.replay("checks");
    rig.until(|e| matches!(e, DriverEvent::Updates { .. }));
    assert_eq!(rig.runner.spawned().len(), 1);
    // Past the guard, a save runs again.
    rig.clock.advance(6000);
    change();
    rig.clock.advance(600);
    rig.driver.wake();
    rig.wait_value("busy.value", |v| {
        v["state"] == json!("succeeded") && v["run"] != first
    });
    assert_eq!(rig.runner.spawned().len(), 2);
}

/// `steps.js`, in Rust: the last `step a/b` line's share.
fn steps() -> TransformFn {
    Arc::new(|call: &TransformCall| match call {
        TransformCall::Lines { lines, .. } => {
            let last = lines.iter().rev().find_map(|line| {
                let (done, total) = line
                    .strip_prefix("step ")?
                    .split_once(':')?
                    .0
                    .split_once('/')?;
                Some((done.parse::<f64>().ok()?, total.parse::<f64>().ok()?))
            });
            Ok(last
                .map(|(done, total)| out("progress", json!({"value": done / total})))
                .into_iter()
                .collect())
        }
        TransformCall::Value(_) => Ok(vec![]),
    })
}

/// A valid publish config.
const CONFIG: &str = r#"{"destination": "site", "channel": "draft", "note": ""}"#;

/// The Publish rig, with the config on disk.
fn publish_rig() -> Rig {
    let transforms = FakeTransforms::new().with("steps", steps());
    let rig = rig(
        FakeFs::new().with("publish.config.json", CONFIG),
        transforms,
    );
    rig.runner.approve_with(Approval::Ask);
    rig.driver
        .open("publish", recipe("publish-runner"), EngineMode::Live);
    rig.value_at("config.value", serde_json::from_str(CONFIG).unwrap());
    rig
}

/// An outside edit of the config.
fn edit(rig: &Rig, text: &str) {
    rig.fs.set("publish.config.json", text.as_bytes());
    rig.watcher.change(vec![FileChange {
        path: path("publish.config.json"),
        kind: ChangeKind::Modified,
    }]);
}

#[test]
fn publish_form_follows_outside_edits_refuses_invalid_saves_and_detects_conflicts() {
    let rig = publish_rig();
    // An outside edit re-renders the form.
    let edited = CONFIG.replace("\"site\"", "\"shop\"");
    edit(&rig, &edited);
    rig.value_at("config.value", serde_json::from_str(&edited).unwrap());
    // An invalid save is refused with errors on the form.
    let mut bad: Value = serde_json::from_str(CONFIG).unwrap();
    bad["destination"] = json!("no spaces");
    rig.driver
        .element("publish", event("config", "submit", bad));
    rig.wait_value("config.errors", |_| true);
    let errors = rig.latest("config.errors").unwrap();
    assert_eq!(errors["errors"][0]["pointer"], json!("/destination"));
    assert_eq!(
        rig.fs.text("publish.config.json").as_deref(),
        Some(edited.as_str())
    );
    // While the form is dirty, an outside edit makes a save a conflict.
    rig.driver
        .element("publish", event("config", "dirty", json!(true)));
    let outside = CONFIG.replace("draft", "preview");
    edit(&rig, &outside);
    rig.value_at("config.value", serde_json::from_str(&outside).unwrap());
    let mine = CONFIG.replace("draft", "public");
    rig.driver.element(
        "publish",
        event("config", "submit", serde_json::from_str(&mine).unwrap()),
    );
    rig.clock.advance(400);
    rig.driver.wake();
    rig.value_at("config.conflict", serde_json::from_str(&outside).unwrap());
    assert_eq!(
        rig.fs.text("publish.config.json").as_deref(),
        Some(outside.as_str())
    );
    // Saving again overwrites, pretty-printed.
    rig.driver.element(
        "publish",
        event("config", "submit", serde_json::from_str(&mine).unwrap()),
    );
    rig.clock.advance(400);
    rig.driver.wake();
    rig.value_at("config.conflict", Value::Null);
    let written: Value =
        serde_json::from_str(&rig.fs.text("publish.config.json").unwrap()).unwrap();
    assert_eq!(written, serde_json::from_str::<Value>(&mine).unwrap());
    assert!(
        rig.fs
            .text("publish.config.json")
            .unwrap()
            .contains("\n  \"destination\"")
    );
}

#[test]
fn publish_refuses_a_bad_param_asks_streams_and_cancels() {
    let rig = publish_rig();
    // A destination that breaks the param's pattern is refused before asking.
    edit(&rig, &CONFIG.replace("\"site\"", "\"site; rm -rf /\""));
    rig.wait_value("config.value", |v| v["destination"] != json!("site"));
    rig.driver.element(
        "publish",
        event("publish-btn", "click", json!({"type": "click"})),
    );
    let updates = rig.updates_until(
        |u| matches!(u, Update::Issue { node, issue: Some(_) } if node == "publish"),
    );
    let issue = updates.iter().find_map(|u| match u {
        Update::Issue {
            node,
            issue: Some(d),
        } if node == "publish" => Some(d.message.clone()),
        _ => None,
    });
    assert!(issue.unwrap().contains("doesn't match"));
    assert_eq!(rig.runner.spawned(), vec![]);
    // A good config: publishing asks (external), streams, and is cancelled.
    edit(&rig, CONFIG);
    rig.value_at("config.value", serde_json::from_str(CONFIG).unwrap());
    let argv = ["./publish", "--to", "site", "--channel", "draft"];
    rig.runner.hold(
        &argv,
        vec![stdout("step 0/2: packing\nstep 1/2: uploading\n")],
    );
    rig.driver.element(
        "publish",
        event("publish-btn", "click", json!({"type": "click"})),
    );
    let events = rig.until(|e| matches!(e, DriverEvent::Approval { .. }));
    let DriverEvent::Approval { request, .. } = events.last().unwrap() else {
        unreachable!()
    };
    assert!(!request.can_remember());
    assert_eq!(request.command.argv, argv);
    rig.driver
        .approve("publish", request.run, ApprovalAnswer::RunOnce);
    let updates = rig.updates_until(|u| matches!(u, Update::Port { port, .. } if port == "append"));
    assert!(streamed(&updates, "log", "append").contains("uploading"));
    rig.value_at("progress.value", json!({"value": 0.5}));
    rig.driver.element(
        "publish",
        event("cancel-btn", "click", json!({"type": "click"})),
    );
    rig.wait_value("publish-btn.busy", |v| v["state"] == json!("cancelled"));
    assert_eq!(rig.runner.cancelled(), vec![request.run]);
}

#[test]
fn publish_previews_locally_and_keeps_the_last_outcome_with_the_config() {
    let rig = publish_rig();
    // The preview is a check: a two-way door the user may always allow.
    let preview = [
        "./publish",
        "--dry-run",
        "--to",
        "site",
        "--channel",
        "draft",
    ];
    rig.runner
        .script(&preview, vec![stdout("would publish 3 files\n"), exited(0)]);
    rig.driver.element(
        "publish",
        event("preview-btn", "click", json!({"type": "click"})),
    );
    let events = rig.until(|e| matches!(e, DriverEvent::Approval { .. }));
    let DriverEvent::Approval { request, .. } = events.last().unwrap() else {
        unreachable!()
    };
    assert!(request.can_remember());
    rig.driver
        .approve("publish", request.run, ApprovalAnswer::RunOnce);
    let updates = rig.updates_until(|u| matches!(u, Update::Port { port, .. } if port == "append"));
    assert!(streamed(&updates, "log", "append").contains("would publish"));
    // Publishing: its run state lands on the badge and with the config.
    rig.runner.script(
        &["./publish", "--to", "site", "--channel", "draft"],
        vec![exited(0)],
    );
    rig.driver.element(
        "publish",
        event("publish-btn", "click", json!({"type": "click"})),
    );
    let events = rig.until(|e| matches!(e, DriverEvent::Approval { .. }));
    let DriverEvent::Approval { request, .. } = events.last().unwrap() else {
        unreachable!()
    };
    rig.driver
        .approve("publish", request.run, ApprovalAnswer::RunOnce);
    rig.wait_value("outcome.value", |v| v["state"] == json!("succeeded"));
    rig.value_at("last.value", json!("Last publish: succeeded"));
    let key = StateKey {
        panel: "publish".to_owned(),
        key: "last-publish".to_owned(),
        attach: Some(path("publish.config.json")),
        storage: Storage::Local,
    };
    assert_eq!(rig.state.get(&key).unwrap()["state"], json!("succeeded"));
}
