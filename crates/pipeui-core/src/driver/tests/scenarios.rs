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

/// `summarize.js`, in Rust.
fn summarize() -> TransformFn {
    Arc::new(|call: &TransformCall| {
        let report = input(call, "report").unwrap();
        let history = input(call, "history").unwrap_or(json!([]));
        let failed = report["numFailedTests"].as_u64().unwrap_or(0);
        let passed = report["numPassedTests"].as_u64().unwrap_or(0);
        let status = if failed > 0 {
            json!({"level": "error", "text": format!("{failed} failing"), "detail": format!("{passed} passing")})
        } else {
            json!({"level": "ok", "text": "0 failing"})
        };
        let mut next = history.as_array().unwrap().clone();
        next.push(
            json!({"run": format!("run {}", next.len() + 1), "passed": passed, "failed": failed}),
        );
        Ok(vec![
            out("status", status),
            out("failures", json!({"rows": []})),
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

/// A Jest report with `failed` failures.
fn report(failed: u64) -> String {
    json!({"numFailedTests": failed, "numPassedTests": 2, "startTime": 0, "testResults": []})
        .to_string()
}

/// The Test health transforms.
fn test_health_transforms() -> FakeTransforms {
    FakeTransforms::new()
        .with("summarize", summarize())
        .with("when-watching", when_watching())
}

#[test]
fn test_health_runs_summarizes_and_keeps_history_across_a_restart() {
    let fs = Arc::new(FakeFs::new());
    let state = Arc::new(FakeState::new());
    let rig = rig_full(
        fs.clone(),
        test_health_transforms(),
        Arc::new(InlineSpawner::new()),
        state.clone(),
    );
    rig.runner.script(
        &["npx", "jest", "--json"],
        vec![
            stderr("FAIL src/a.test.js\n"),
            stdout(&report(1)),
            exited(1),
        ],
    );
    rig.driver
        .open("test-health", recipe("test-runner"), EngineMode::Live);
    rig.value_at("on-save.value", json!(false));
    rig.driver.element(
        "test-health",
        event("run", "click", json!({"type": "click"})),
    );
    let updates = rig.updates_until(|u| matches!(u, Update::Port { port, .. } if port == "append"));
    assert_eq!(streamed(&updates, "log", "append"), "FAIL src/a.test.js\n");
    rig.value_at(
        "status.value",
        json!({"level": "error", "text": "1 failing", "detail": "2 passing"}),
    );
    rig.wait_value("trend.value", |v| v["labels"] == json!(["run 1"]));
    let key = StateKey {
        panel: "test-health".to_owned(),
        key: "history".to_owned(),
        attach: None,
        storage: Storage::Local,
    };
    assert_eq!(
        state.get(&key),
        Some(json!([{"run": "run 1", "passed": 2, "failed": 1}]))
    );
    rig.driver.shutdown().join().unwrap();

    // A restart: the history comes back from state before any run.
    let rig = rig_full(
        fs,
        test_health_transforms(),
        Arc::new(InlineSpawner::new()),
        state.clone(),
    );
    rig.driver
        .open("test-health", recipe("test-runner"), EngineMode::Live);
    rig.wait_value("trend.value", |v| v["labels"] == json!(["run 1"]));
    rig.value_at("on-save.value", json!(false));
    rig.runner.script(
        &["npx", "jest", "--json"],
        vec![stdout(&report(0)), exited(0)],
    );
    rig.driver.element(
        "test-health",
        event("run", "click", json!({"type": "click"})),
    );
    rig.value_at("status.value", json!({"level": "ok", "text": "0 failing"}));
    rig.wait_value("trend.value", |v| v["labels"] == json!(["run 1", "run 2"]));
}

#[test]
fn test_health_runs_on_save_with_a_loop_guard() {
    let rig = rig(FakeFs::new(), test_health_transforms());
    rig.runner.script(
        &["npx", "jest", "--json"],
        vec![stdout(&report(0)), exited(0)],
    );
    rig.driver
        .open("test-health", recipe("test-runner"), EngineMode::Live);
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
        .element("test-health", event("on-save", "value", json!(true)));
    rig.value_at("on-save.value", json!(true));
    assert_eq!(rig.runner.spawned().len(), 0);
    // On: a save runs the tests after the debounce.
    change();
    rig.clock.advance(600);
    rig.driver.wake();
    rig.value_at("status.value", json!({"level": "ok", "text": "0 failing"}));
    rig.wait_value("busy.value", |v| v["state"] == json!("succeeded"));
    let first = rig.latest("busy.value").unwrap()["run"].clone();
    assert_eq!(rig.runner.spawned().len(), 1);
    // The run's own writes come back within the guard: no second run.
    change();
    rig.clock.advance(600);
    rig.driver.wake();
    rig.driver.replay("test-health");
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

/// `stack-view.js`, in Rust.
fn stack_view() -> TransformFn {
    Arc::new(|call: &TransformCall| {
        let stack = input(call, "stack").unwrap();
        let first = &stack["Stacks"][0];
        let status = first["StackStatus"].as_str().unwrap().to_owned();
        Ok(vec![
            out("outputs", json!({"rows": first["Outputs"]})),
            out("health", json!({"level": "ok", "text": status})),
            out(
                "last",
                json!({"stack": first["StackName"], "status": status}),
            ),
        ])
    })
}

/// `cfn-progress.js`, in Rust: the share of lines that say COMPLETE.
fn cfn_progress() -> TransformFn {
    Arc::new(|call: &TransformCall| match call {
        TransformCall::Lines { lines, .. } => {
            let done = lines.iter().filter(|l| l.contains("COMPLETE")).count();
            Ok(vec![out(
                "progress",
                json!({"value": done as f64 / lines.len() as f64}),
            )])
        }
        TransformCall::Value(_) => Ok(vec![]),
    })
}

/// A valid deploy config.
const CONFIG: &str =
    r#"{"account": "123456789012", "region": "us-east-1", "stack": "Site", "profile": "dev"}"#;

/// The Deploy rig, with the config on disk.
fn deploy_rig() -> Rig {
    let transforms = FakeTransforms::new()
        .with("stack-view", stack_view())
        .with("cfn-progress", cfn_progress());
    let rig = rig(FakeFs::new().with("deploy.config.json", CONFIG), transforms);
    rig.runner.approve_with(Approval::Ask);
    rig.driver
        .open("deploy", recipe("deploy-runner"), EngineMode::Live);
    rig.value_at("config.value", serde_json::from_str(CONFIG).unwrap());
    rig
}

/// An outside edit of the config.
fn edit(rig: &Rig, text: &str) {
    rig.fs.set("deploy.config.json", text.as_bytes());
    rig.watcher.change(vec![FileChange {
        path: path("deploy.config.json"),
        kind: ChangeKind::Modified,
    }]);
}

#[test]
fn deploy_form_follows_outside_edits_refuses_invalid_saves_and_detects_conflicts() {
    let rig = deploy_rig();
    // An outside edit re-renders the form.
    let edited = CONFIG.replace("Site", "Shop");
    edit(&rig, &edited);
    rig.value_at("config.value", serde_json::from_str(&edited).unwrap());
    // An invalid save is refused with errors on the form.
    let mut bad: Value = serde_json::from_str(CONFIG).unwrap();
    bad["account"] = json!("nope");
    rig.driver.element("deploy", event("config", "submit", bad));
    rig.wait_value("config.errors", |_| true);
    let errors = rig.latest("config.errors").unwrap();
    assert_eq!(errors["errors"][0]["pointer"], json!("/account"));
    assert_eq!(
        rig.fs.text("deploy.config.json").as_deref(),
        Some(edited.as_str())
    );
    // While the form is dirty, an outside edit makes a save a conflict.
    rig.driver
        .element("deploy", event("config", "dirty", json!(true)));
    let outside = CONFIG.replace("dev", "ops");
    edit(&rig, &outside);
    rig.value_at("config.value", serde_json::from_str(&outside).unwrap());
    let mine = CONFIG.replace("us-east-1", "eu-west-1");
    rig.driver.element(
        "deploy",
        event("config", "submit", serde_json::from_str(&mine).unwrap()),
    );
    rig.clock.advance(400);
    rig.driver.wake();
    rig.value_at("config.conflict", serde_json::from_str(&outside).unwrap());
    assert_eq!(
        rig.fs.text("deploy.config.json").as_deref(),
        Some(outside.as_str())
    );
    // Saving again overwrites, pretty-printed.
    rig.driver.element(
        "deploy",
        event("config", "submit", serde_json::from_str(&mine).unwrap()),
    );
    rig.clock.advance(400);
    rig.driver.wake();
    rig.value_at("config.conflict", Value::Null);
    let written: Value = serde_json::from_str(&rig.fs.text("deploy.config.json").unwrap()).unwrap();
    assert_eq!(written, serde_json::from_str::<Value>(&mine).unwrap());
    assert!(
        rig.fs
            .text("deploy.config.json")
            .unwrap()
            .contains("\n  \"account\"")
    );
}

#[test]
fn deploy_refuses_a_bad_param_asks_streams_and_cancels() {
    let rig = deploy_rig();
    // A region that breaks the param's pattern is refused before asking.
    edit(&rig, &CONFIG.replace("us-east-1", "Mars; rm -rf /"));
    rig.wait_value("config.value", |v| v["region"] != json!("us-east-1"));
    rig.driver.element(
        "deploy",
        event("deploy-btn", "click", json!({"type": "click"})),
    );
    let updates = rig
        .updates_until(|u| matches!(u, Update::Issue { node, issue: Some(_) } if node == "deploy"));
    let issue = updates.iter().find_map(|u| match u {
        Update::Issue {
            node,
            issue: Some(d),
        } if node == "deploy" => Some(d.message.clone()),
        _ => None,
    });
    assert!(issue.unwrap().contains("doesn't match"));
    assert_eq!(rig.runner.spawned(), vec![]);
    // A good config: deploy asks (external), streams, and is cancelled.
    edit(&rig, CONFIG);
    rig.value_at("config.value", serde_json::from_str(CONFIG).unwrap());
    rig.runner.hold(
        &[
            "npx",
            "cdk",
            "deploy",
            "Site",
            "--require-approval",
            "never",
            "--progress",
            "events",
        ],
        vec![stderr(
            "Site | 0/2 | CREATE_IN_PROGRESS\nSite | 1/2 | CREATE_COMPLETE\n",
        )],
    );
    rig.driver.element(
        "deploy",
        event("deploy-btn", "click", json!({"type": "click"})),
    );
    let events = rig.until(|e| matches!(e, DriverEvent::Approval { .. }));
    let DriverEvent::Approval { request, .. } = events.last().unwrap() else {
        unreachable!()
    };
    assert!(!request.can_remember());
    assert_eq!(request.command.env["AWS_REGION"], "us-east-1");
    rig.driver
        .approve("deploy", request.run, ApprovalAnswer::RunOnce);
    let updates = rig.updates_until(|u| matches!(u, Update::Port { port, .. } if port == "append"));
    assert!(streamed(&updates, "log", "append").contains("CREATE_COMPLETE"));
    rig.value_at("progress.value", json!({"value": 0.5}));
    rig.driver.element(
        "deploy",
        event("cancel-btn", "click", json!({"type": "click"})),
    );
    rig.wait_value("deploy-btn.busy", |v| v["state"] == json!("cancelled"));
    assert_eq!(rig.runner.cancelled(), vec![request.run]);
}

#[test]
fn deploy_describe_fills_outputs_and_keeps_the_last_state_with_the_config() {
    let rig = deploy_rig();
    let described = json!({"Stacks": [{"StackName": "Site", "StackStatus": "UPDATE_COMPLETE",
        "Outputs": [{"OutputKey": "Url", "OutputValue": "https://example.com"}]}]});
    rig.runner.script(
        &[
            "aws",
            "cloudformation",
            "describe-stacks",
            "--stack-name",
            "Site",
            "--output",
            "json",
        ],
        vec![stdout(&described.to_string()), exited(0)],
    );
    rig.driver.element(
        "deploy",
        event("describe-btn", "click", json!({"type": "click"})),
    );
    let events = rig.until(|e| matches!(e, DriverEvent::Approval { .. }));
    let DriverEvent::Approval { request, .. } = events.last().unwrap() else {
        unreachable!()
    };
    rig.driver
        .approve("deploy", request.run, ApprovalAnswer::RunOnce);
    rig.value_at(
        "health.value",
        json!({"level": "ok", "text": "UPDATE_COMPLETE"}),
    );
    let key = StateKey {
        panel: "deploy".to_owned(),
        key: "last-deploy".to_owned(),
        attach: Some(path("deploy.config.json")),
        storage: Storage::Local,
    };
    rig.value_at("last.value", json!("Site: UPDATE_COMPLETE"));
    assert_eq!(
        rig.state.get(&key),
        Some(json!({"stack": "Site", "status": "UPDATE_COMPLETE"}))
    );
}
