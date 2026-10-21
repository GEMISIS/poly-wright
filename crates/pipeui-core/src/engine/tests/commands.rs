//! Commands: params, approvals, output, exit, on_busy, cancel.

use super::*;
use crate::host::{CommandCategory, OutStream, PortErrorKind};

/// A button wired to `cmd` (declared by `def`), with probes on its outputs.
fn command_graph(def: Value) -> G {
    graph()
        .element("form", &[("value", PortMode::Value)])
        .element("text", &[("value", PortMode::Value)])
        .element(
            "button",
            &[("click", PortMode::Event), ("stop", PortMode::Event)],
        )
        .command("cmd", def)
        .element("out", &[])
        .edge("button.click", "cmd.run")
        .edge("button.stop", "cmd.cancel")
        .edge("cmd.stdout", "out.stdout")
        .edge("cmd.stderr", "out.stderr")
        .edge("cmd.output", "out.output")
        .edge("cmd.exit", "out.exit")
        .edge("cmd.state", "out.state")
}

/// A click on the button.
fn click() -> Input {
    element("button", "click", json!({"type": "click"}))
}

/// The one run the effects asked for.
fn requested(effects: &[Effect]) -> (RunId, ResolvedCommand) {
    match &asks(effects)[..] {
        [Effect::RequestRun { run, command, .. }] => (*run, command.clone()),
        other => panic!("{other:?}"),
    }
}

/// The `state` values presented, without timestamps.
fn run_states(effects: &[Effect]) -> Vec<Value> {
    json_at(effects, "out.state")
        .into_iter()
        .map(|mut state| {
            let object = state.as_object_mut().unwrap();
            object.remove("started_ms");
            object.remove("ended_ms");
            object.remove("exit");
            state
        })
        .collect()
}

#[test]
fn a_click_requests_a_run_with_params_substituted() {
    let def = json!({
        "title": "Deploy",
        "argv": ["npx", "cdk", "deploy", "{stack}", "--region={region}", "{{literal}}"],
        "cwd": "infra",
        "env": {"AWS_PROFILE": "{profile}", "PLAIN": "x"},
        "params": {
            "stack": {"from": "form.value", "pointer": "/stack", "pattern": "[a-z-]+"},
            "region": {"from": "form.value", "pointer": "/region", "enum": ["us-east-1", "eu-west-1"]},
            "profile": {"from": "text.value", "pattern": ".+"},
            "count": {"from": "form.value", "pointer": "/count", "pattern": "[0-9]+"},
            "dry": {"from": "form.value", "pointer": "/dry", "enum": ["true", "false"]}
        },
        "category": "external",
        "timeout_s": 60
    });
    let (mut engine, _) = open(command_graph(def).build());
    engine.input(element(
        "form",
        "value",
        json!({"stack": "web-prod", "region": "eu-west-1", "count": 3, "dry": false}),
    ));
    engine.input(Input::Element(ElementEvent {
        node: "text".to_owned(),
        port: "value".to_owned(),
        signal: Payload::text("dev"),
    }));
    let effects = engine.input(click());
    let (run, command) = requested(&effects);
    assert_eq!(run, RunId(1));
    let template = match &engine.compiled().nodes["cmd"].kind {
        NodeKind::Command(def) => def.template_hash(),
        _ => unreachable!(),
    };
    assert_eq!(
        command,
        ResolvedCommand {
            panel: "panel".to_owned(),
            node: "cmd".to_owned(),
            title: "Deploy".to_owned(),
            argv: [
                "npx",
                "cdk",
                "deploy",
                "web-prod",
                "--region=eu-west-1",
                "{literal}"
            ]
            .map(str::to_owned)
            .to_vec(),
            cwd: Some(path("infra")),
            env: [("AWS_PROFILE", "dev"), ("PLAIN", "x")]
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .into(),
            category: CommandCategory::External,
            timeout_ms: Some(60_000),
            template,
        }
    );
    assert_eq!(
        states(&effects),
        vec![("cmd".to_owned(), NodeState::Waiting)]
    );
}

/// Request a run of `def` after `form.value` is `form`; the issue raised.
fn refused(def: Value, form: Option<Input>) -> String {
    let (mut engine, _) = open(command_graph(def).build());
    if let Some(form) = form {
        engine.input(form);
    }
    let effects = engine.input(click());
    assert_eq!(asks(&effects), vec![], "{effects:?}");
    assert_eq!(run_states(&effects)[0]["state"], json!("failed"));
    let issues = issues(&effects);
    assert_eq!(issues.len(), 1);
    issues[0].1.clone().unwrap()
}

/// A command with one param `p` read from `form.value` at `pointer`.
fn with_param(param: Value) -> Value {
    json!({"argv": ["echo", "{p}"], "category": "testing", "params": {"p": param}})
}

#[test]
fn bad_params_are_refused_with_an_issue() {
    let form = |value: Value| Some(element("form", "value", value));
    let message = refused(
        with_param(json!({"from": "form.value", "pattern": ".*"})),
        None,
    );
    assert!(message.contains("form.value has no value yet"), "{message}");
    let message = refused(
        with_param(json!({"from": "form.value", "pointer": "/a", "pattern": ".*"})),
        form(json!({"b": 1})),
    );
    assert!(message.contains("has nothing at \"/a\""), "{message}");
    let message = refused(
        with_param(json!({"from": "form.value", "pointer": "/a", "pattern": ".*"})),
        form(json!({"a": [1]})),
    );
    assert!(
        message.contains("is not a string, number or boolean"),
        "{message}"
    );
    let message = refused(
        with_param(json!({"from": "form.value", "pointer": "/a", "pattern": "[a-z]+"})),
        form(json!({"a": "Bad; rm -rf /"})),
    );
    assert!(message.contains("doesn't match"), "{message}");
    let message = refused(
        with_param(json!({"from": "form.value", "pointer": "/a", "pattern": "("})),
        form(json!({"a": "x"})),
    );
    assert!(message.contains("is not a regular expression"), "{message}");
    let message = refused(
        with_param(json!({"from": "form.value", "pointer": "/a", "enum": ["x"]})),
        form(json!({"a": "y"})),
    );
    assert!(message.contains("is not one of"), "{message}");
    // A JSON-typed value that doesn't parse, and text that isn't UTF-8.
    let bad_json = Input::Element(ElementEvent {
        node: "form".to_owned(),
        port: "value".to_owned(),
        signal: Payload::new(Mime::json(), Arc::from(&b"{"[..])),
    });
    let message = refused(
        with_param(json!({"from": "form.value", "pattern": ".*"})),
        Some(bad_json),
    );
    assert!(message.contains("not the JSON expected"), "{message}");
    let binary = Input::Element(ElementEvent {
        node: "form".to_owned(),
        port: "value".to_owned(),
        signal: Payload::new(Mime::text_plain(), Arc::from(&[0xff_u8][..])),
    });
    let message = refused(
        with_param(json!({"from": "form.value", "pattern": ".*"})),
        Some(binary),
    );
    assert!(message.contains("not UTF-8"), "{message}");
}

#[test]
fn a_param_never_turns_an_argument_into_an_option() {
    let form = |value: Value| Some(element("form", "value", value));
    let param = json!({"from": "form.value", "pointer": "/a", "pattern": ".*"});
    for smuggled in [
        "--upload-pack=touch /tmp/x",
        "-rf",
        "-",
        "-1e5",
        "-1.",
        "-.5",
    ] {
        let message = refused(with_param(param.clone()), form(json!({"a": smuggled})));
        assert!(message.contains("would pass an option"), "{message}");
    }
    let run = |def: Value, value: Value| {
        let (mut engine, _) = open(command_graph(def).build());
        engine.input(element("form", "value", value));
        requested(&engine.input(click())).1.argv
    };
    // Negative numbers are values, and an option the declaration writes
    // itself may take any value the pattern allows.
    for number in ["-5", "-2.75"] {
        assert_eq!(
            run(with_param(param.clone()), json!({"a": number})),
            ["echo", number]
        );
    }
    let def = json!({
        "argv": ["echo", "--name={p}"],
        "category": "testing",
        "params": {"p": param}
    });
    assert_eq!(run(def, json!({"a": "-x"})), ["echo", "--name=-x"]);
}

#[test]
fn placeholders_without_values_are_refused() {
    let def = json!({"argv": ["echo", "{nope}"], "category": "testing"});
    let message = refused(def, None);
    assert!(message.contains("{nope}"), "{message}");
    let def = json!({"argv": ["echo"], "env": {"X": "{nope}"}, "category": "testing"});
    let message = refused(def, None);
    assert!(message.contains("{nope}"), "{message}");
}

#[test]
fn a_run_goes_from_approval_to_exit() {
    let def = json!({"argv": ["npm", "test"], "category": "testing"});
    let (mut engine, _) = open(command_graph(def).build());
    let (run, command) = requested(&engine.input(click()));
    assert_eq!(command.title, "cmd");
    let effects = engine.input(Input::Approval {
        run,
        approval: Approval::Ask,
    });
    assert_eq!(
        run_states(&effects),
        vec![json!({"state": "awaiting_approval", "run": 1})]
    );
    assert_eq!(
        states(&effects),
        vec![("cmd".to_owned(), NodeState::AwaitingApproval(run))]
    );
    engine.input(Input::Tick { now_ms: 10 });
    let effects = engine.input(Input::Approval {
        run,
        approval: Approval::Allow,
    });
    assert_eq!(
        json_at(&effects, "out.state"),
        vec![json!({"state": "running", "run": 1, "started_ms": 10})]
    );
    let chunk = |stream, text: &str| Input::CommandChunk {
        run,
        stream,
        data: Arc::from(text.as_bytes()),
    };
    let effects = engine.input(chunk(OutStream::Stdout, "out"));
    assert_eq!(text_at(&effects, "out.stdout"), "out");
    assert_eq!(text_at(&effects, "out.output"), "out");
    let effects = engine.input(chunk(OutStream::Stderr, "err"));
    assert_eq!(text_at(&effects, "out.stderr"), "err");
    engine.input(Input::Tick { now_ms: 30 });
    let exit = Exit {
        code: Some(0),
        success: true,
        duration_ms: 20,
        ..Exit::default()
    };
    let effects = engine.input(Input::CommandExit {
        run,
        exit: exit.clone(),
    });
    assert_eq!(signals(&effects, "out.stdout"), vec![end(None)]);
    assert_eq!(
        json_at(&effects, "out.exit"),
        vec![serde_json::to_value(&exit).unwrap()]
    );
    assert_eq!(
        json_at(&effects, "out.state"),
        vec![
            json!({"state": "succeeded", "run": 1, "started_ms": 10, "ended_ms": 30,
                    "exit": serde_json::to_value(&exit).unwrap()})
        ]
    );
    assert_eq!(states(&effects), vec![("cmd".to_owned(), NodeState::Ok)]);
    // Inputs for runs that aren't current are ignored.
    assert_eq!(engine.input(chunk(OutStream::Stdout, "late")), vec![]);
    assert_eq!(engine.input(Input::CommandExit { run, exit }), vec![]);
    assert_eq!(
        engine.input(Input::Approval {
            run,
            approval: Approval::Allow
        }),
        vec![]
    );
    let error = PortError::new(PortErrorKind::NotFound, "gone");
    assert_eq!(engine.input(Input::RunFailed { run, error }), vec![]);
}

#[test]
fn failures_denials_and_spawn_errors_end_the_run() {
    let def = json!({"argv": ["npm", "test"], "category": "testing"});
    let (mut engine, _) = open(command_graph(def).build());
    let (run, _) = requested(&engine.input(click()));
    engine.input(Input::Approval {
        run,
        approval: Approval::Allow,
    });
    let exit = Exit {
        code: Some(1),
        ..Exit::default()
    };
    let effects = engine.input(Input::CommandExit { run, exit });
    assert_eq!(
        run_states(&effects),
        vec![json!({"state": "failed", "run": 1})]
    );
    assert_eq!(
        states(&effects),
        vec![(
            "cmd".to_owned(),
            NodeState::Failed("exit code 1".to_owned())
        )]
    );
    let (run, _) = requested(&engine.input(click()));
    let effects = engine.input(Input::CommandExit {
        run,
        exit: Exit::default(),
    });
    assert_eq!(
        states(&effects),
        vec![(
            "cmd".to_owned(),
            NodeState::Failed("exit code none".to_owned())
        )]
    );
    let (run, _) = requested(&engine.input(click()));
    let deny = Approval::Deny {
        reason: "policy".to_owned(),
    };
    let effects = engine.input(Input::Approval {
        run,
        approval: deny,
    });
    assert_eq!(
        run_states(&effects),
        vec![json!({"state": "denied", "run": 3, "message": "policy"})]
    );
    let (run, _) = requested(&engine.input(click()));
    let error = PortError::new(PortErrorKind::NotFound, "no such program");
    let effects = engine.input(Input::RunFailed { run, error });
    assert_eq!(
        signals(&effects, "out.stdout"),
        vec![end(Some("no such program"))]
    );
    assert_eq!(
        issues(&effects),
        vec![("cmd".to_owned(), Some("no such program".to_owned()))]
    );
    // The next good start clears the issue.
    let effects = engine.input(click());
    assert_eq!(issues(&effects), vec![("cmd".to_owned(), None)]);
}

#[test]
fn on_busy_ignores_queues_or_restarts() {
    let def = |on_busy: &str| json!({"argv": ["make"], "category": "build", "on_busy": on_busy});
    // Ignore.
    let (mut engine, _) = open(command_graph(def("ignore")).build());
    let (run, _) = requested(&engine.input(click()));
    assert_eq!(asks(&engine.input(click())), vec![]);
    // Queue: one more run after this one.
    let (mut engine, _) = open(command_graph(def("queue")).build());
    let (run_a, _) = requested(&engine.input(click()));
    engine.input(Input::Approval {
        run: run_a,
        approval: Approval::Allow,
    });
    assert_eq!(asks(&engine.input(click())), vec![]);
    assert_eq!(asks(&engine.input(click())), vec![]);
    let exit = Exit {
        code: Some(0),
        success: true,
        ..Exit::default()
    };
    let effects = engine.input(Input::CommandExit { run: run_a, exit });
    let (run_b, _) = requested(&effects);
    assert_ne!(run_a, run_b);
    // Restart: cancel, end the streams with an error, start again.
    let (mut engine, _) = open(command_graph(def("restart")).build());
    let (old, _) = requested(&engine.input(click()));
    engine.input(Input::Approval {
        run: old,
        approval: Approval::Allow,
    });
    let effects = engine.input(click());
    assert_eq!(asks(&effects)[0], Effect::CancelRun { run: old });
    assert_eq!(
        signals(&effects, "out.stdout"),
        vec![end(Some("restarted"))]
    );
    assert!(matches!(asks(&effects)[1], Effect::RequestRun { .. }));
    // The old run's exit is ignored.
    assert_eq!(
        engine.input(Input::CommandExit {
            run: old,
            exit: Exit::default()
        }),
        vec![]
    );
    let _ = run;
}

#[test]
fn cancel_stops_a_run_and_forgets_the_queue() {
    let def = json!({"argv": ["make"], "category": "build", "on_busy": "queue"});
    let (mut engine, _) = open(command_graph(def).build());
    // Nothing running: nothing to do.
    assert_eq!(engine.input(element("button", "stop", json!({}))), vec![]);
    // Awaiting approval: it ends at once.
    let (run, _) = requested(&engine.input(click()));
    engine.input(Input::Approval {
        run,
        approval: Approval::Ask,
    });
    let effects = engine.input(Input::Cancel {
        node: "cmd".to_owned(),
    });
    assert_eq!(asks(&effects), vec![Effect::CancelRun { run }]);
    assert_eq!(
        run_states(&effects),
        vec![json!({"state": "cancelled", "run": 1})]
    );
    // Running: it ends with its exit, and the queued run is dropped.
    let (run, _) = requested(&engine.input(click()));
    engine.input(Input::Approval {
        run,
        approval: Approval::Allow,
    });
    engine.input(click());
    let effects = engine.input(element("button", "stop", json!({})));
    assert_eq!(asks(&effects), vec![Effect::CancelRun { run }]);
    let exit = Exit {
        cancelled: true,
        ..Exit::default()
    };
    let effects = engine.input(Input::CommandExit { run, exit });
    assert_eq!(
        signals(&effects, "out.stdout"),
        vec![end(Some("cancelled"))]
    );
    assert_eq!(
        run_states(&effects),
        vec![json!({"state": "cancelled", "run": 2})]
    );
    assert_eq!(states(&effects), vec![("cmd".to_owned(), NodeState::Idle)]);
    assert_eq!(asks(&effects), vec![]);
}
