//! Transforms: value mode (latest wins), lines mode, results, cancel.

use super::*;
use crate::host::{Named, TransformCall, TransformErrorKind};

/// One run the effects asked for.
fn called(effects: &[Effect]) -> (RunId, TransformCall) {
    match &asks(effects)[..] {
        [Effect::RunTransform { run, call, .. }] => (*run, call.clone()),
        other => panic!("{other:?}"),
    }
}

/// A named JSON payload.
fn named(port: &str, value: Value) -> Named {
    Named {
        port: port.to_owned(),
        payload: Payload::json(&value),
    }
}

/// A value transform with inputs `a` (fires), `b` (sampled) and optional
/// `c`, and outputs of every mode.
fn value_graph() -> Compiled {
    graph()
        .element(
            "in",
            &[
                ("a", PortMode::Value),
                ("b", PortMode::Value),
                ("c", PortMode::Value),
            ],
        )
        .transform(
            "t",
            json!({
                "kind": "js", "src": "t.js",
                "in": {"a": "application/json", "b": "application/json",
                       "c": {"mime": "application/json", "optional": true}},
                "out": {"v": "application/json",
                        "e": {"mime": "application/json", "mode": "event"},
                        "s": {"mime": "text/plain", "mode": "stream"}},
                "fire": ["a"]
            }),
        )
        .element("out", &[])
        .edge("in.a", "t.a")
        .edge("in.b", "t.b")
        .edge("in.c", "t.c")
        .edge("t.v", "out.v")
        .edge("t.e", "out.e")
        .edge("t.s", "out.s")
        .build()
}

#[test]
fn a_value_transform_runs_when_ready_and_fired_with_every_input() {
    let (mut engine, _) = open(value_graph());
    // Fired before it is prepared: waits.
    assert_eq!(asks(&engine.input(element("in", "a", json!(1)))), vec![]);
    // Prepared, but `b` has no value yet.
    let effects = engine.input(Input::TransformReady {
        node: "t".to_owned(),
        error: None,
    });
    assert_eq!(asks(&effects), vec![]);
    // The fire waits for `b`, which completes the inputs and runs it.
    let effects = engine.input(element("in", "b", json!(2)));
    let (first, call) = called(&effects);
    assert_eq!(
        call,
        TransformCall::Value(vec![named("a", json!(1)), named("b", json!(2))])
    );
    assert_eq!(
        states(&effects),
        vec![("t".to_owned(), NodeState::Running(first))]
    );
    let effects = engine.input(Input::TransformDone {
        run: first,
        result: Ok(vec![]),
    });
    assert_eq!(asks(&effects), vec![]);
    // A sampled input alone doesn't run it. Inputs come in the order they
    // last arrived, the latest last.
    assert_eq!(asks(&engine.input(element("in", "b", json!(2)))), vec![]);
    let effects = engine.input(element("in", "a", json!(3)));
    let (run, call) = called(&effects);
    assert_eq!(
        call,
        TransformCall::Value(vec![named("b", json!(2)), named("a", json!(3))])
    );
    // While it runs, newer fires wait; only the latest goes next.
    assert_eq!(asks(&engine.input(element("in", "a", json!(4)))), vec![]);
    assert_eq!(asks(&engine.input(element("in", "c", json!(9)))), vec![]);
    assert_eq!(asks(&engine.input(element("in", "a", json!(5)))), vec![]);
    let outputs = vec![
        named("v", json!("value")),
        named("e", json!("event")),
        Named {
            port: "s".to_owned(),
            payload: Payload::text("chunk"),
        },
        named("undeclared", json!(0)),
    ];
    let effects = engine.input(Input::TransformDone {
        run,
        result: Ok(outputs),
    });
    assert_eq!(json_at(&effects, "out.v"), vec![json!("value")]);
    assert_eq!(json_at(&effects, "out.e"), vec![json!("event")]);
    assert_eq!(signals(&effects, "out.s"), vec![chunk("chunk")]);
    let (_, call) = called(&effects);
    assert_eq!(
        call,
        TransformCall::Value(vec![
            named("b", json!(2)),
            named("c", json!(9)),
            named("a", json!(5))
        ])
    );
    // A result for a run that isn't in flight is ignored.
    assert_eq!(
        engine.input(Input::TransformDone {
            run,
            result: Ok(vec![])
        }),
        vec![]
    );
}

#[test]
fn transform_failures_and_cancels() {
    let (mut engine, _) = open(value_graph());
    let error = TransformError::new(TransformErrorKind::Syntax, "unexpected token");
    let effects = engine.input(Input::TransformReady {
        node: "t".to_owned(),
        error: Some(error),
    });
    assert_eq!(
        issues(&effects),
        vec![(
            "t".to_owned(),
            Some("the transform couldn't be prepared: unexpected token".to_owned())
        )]
    );
    let effects = engine.input(Input::TransformReady {
        node: "t".to_owned(),
        error: None,
    });
    assert_eq!(issues(&effects), vec![("t".to_owned(), None)]);
    engine.input(element("in", "b", json!(1)));
    let (run, _) = called(&engine.input(element("in", "a", json!(1))));
    let mut error = TransformError::new(TransformErrorKind::Runtime, "boom");
    error.line = Some(3);
    let effects = engine.input(Input::TransformDone {
        run,
        result: Err(error),
    });
    assert_eq!(
        issues(&effects),
        vec![("t".to_owned(), Some("line 3: boom".to_owned()))]
    );
    let (run, _) = called(&engine.input(element("in", "a", json!(2))));
    engine.input(element("in", "a", json!(3)));
    let effects = engine.input(Input::Cancel {
        node: "t".to_owned(),
    });
    assert_eq!(effects, vec![Effect::CancelRun { run }]);
    let cancelled = TransformError::new(TransformErrorKind::Cancelled, "cancelled");
    let effects = engine.input(Input::TransformDone {
        run,
        result: Err(cancelled),
    });
    // Cancel dropped the pending fire too.
    assert_eq!(asks(&effects), vec![]);
    assert_eq!(states(&effects), vec![("t".to_owned(), NodeState::Idle)]);
    // Cancelling an idle transform does nothing; a ready for an element is
    // ignored.
    assert_eq!(
        engine.input(Input::Cancel {
            node: "t".to_owned()
        }),
        vec![]
    );
    let ready = Input::TransformReady {
        node: "out".to_owned(),
        error: None,
    };
    assert_eq!(engine.input(ready), vec![]);
}

#[test]
fn a_transform_without_fire_runs_on_every_input() {
    let compiled = graph()
        .element("in", &[("a", PortMode::Value)])
        .transform(
            "t",
            json!({"kind": "js", "src": "t.js", "in": {"a": "application/json"}, "out": {}}),
        )
        .edge("in.a", "t.a")
        .build();
    let (mut engine, _) = open(compiled);
    engine.input(Input::TransformReady {
        node: "t".to_owned(),
        error: None,
    });
    let (_, call) = called(&engine.input(element("in", "a", json!(1))));
    assert_eq!(call, TransformCall::Value(vec![named("a", json!(1))]));
}

/// A lines transform fed by a stream.
fn lines_graph() -> Compiled {
    graph()
        .element(
            "cmd",
            &[("out", PortMode::Stream), ("text", PortMode::Value)],
        )
        .transform(
            "t",
            json!({"kind": "js", "src": "t.js", "mode": "lines",
                   "in": {"lines": {"mime": "text/plain", "mode": "stream"}},
                   "out": {"progress": "application/json"}}),
        )
        .edge("cmd.out", "t.lines")
        .edge("cmd.text", "t.lines")
        .build()
}

/// Stream `text` from the element.
fn stream(text: &str) -> Input {
    Input::Element(ElementEvent {
        node: "cmd".to_owned(),
        port: "out".to_owned(),
        signal: Payload::text(text),
    })
}

/// The lines of a call.
fn lines_of(call: TransformCall) -> Vec<String> {
    match call {
        TransformCall::Lines { port, lines } => {
            assert_eq!(port, "lines");
            lines
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn lines_mode_batches_and_flushes() {
    let (mut engine, _) = open(lines_graph());
    // Not ready: lines queue.
    assert_eq!(asks(&engine.input(stream("one\r\ntw"))), vec![]);
    let effects = engine.input(Input::TransformReady {
        node: "t".to_owned(),
        error: None,
    });
    let (run, call) = called(&effects);
    assert_eq!(lines_of(call), vec!["one"]);
    // In flight: lines wait; the end flushes the partial line.
    engine.input(stream("o\nthree"));
    engine.emit("cmd", "out", end(None));
    engine.settle();
    assert_eq!(asks(&engine.finish()), vec![]);
    let effects = engine.input(Input::TransformDone {
        run,
        result: Ok(vec![]),
    });
    let (run, call) = called(&effects);
    assert_eq!(lines_of(call), vec!["two", "three"]);
    // A value is split into lines too; an end with nothing partial adds
    // nothing.
    let effects = engine.input(Input::TransformDone {
        run,
        result: Ok(vec![]),
    });
    assert_eq!(asks(&effects), vec![]);
    let effects = engine.input(Input::Element(ElementEvent {
        node: "cmd".to_owned(),
        port: "text".to_owned(),
        signal: Payload::text("a\nb"),
    }));
    let (run, call) = called(&effects);
    assert_eq!(lines_of(call), vec!["a", "b"]);
    engine.emit("cmd", "out", end(None));
    engine.settle();
    engine.finish();
    let effects = engine.input(Input::TransformDone {
        run,
        result: Ok(vec![]),
    });
    assert_eq!(asks(&effects), vec![]);
}

#[test]
fn lines_mode_drops_the_oldest_past_its_queue() {
    let (mut engine, _) = open(lines_graph());
    let many: String = (0..LINES_QUEUE + 10).map(|i| format!("{i}\n")).collect();
    let effects = engine.input(stream(&many));
    let issues = issues(&effects);
    assert_eq!(issues.len(), 1);
    assert!(
        issues[0]
            .1
            .as_ref()
            .unwrap()
            .contains("dropped its 10 oldest lines")
    );
    let effects = engine.input(Input::TransformReady {
        node: "t".to_owned(),
        error: None,
    });
    let (_, call) = called(&effects);
    let lines = lines_of(call);
    assert_eq!(lines.len(), LINES_BATCH);
    assert_eq!(lines[0], "10");
}

#[test]
fn partial_lines_and_events_feed_lines_mode_and_events_fire_value_mode() {
    let compiled = graph()
        .element("cmd", &[("out", PortMode::Stream), ("ev", PortMode::Event)])
        .transform(
            "lines",
            json!({"kind": "js", "src": "l.js", "mode": "lines",
                   "in": {"lines": {"mime": "text/plain", "mode": "stream"}}, "out": {}}),
        )
        .transform(
            "value",
            json!({"kind": "js", "src": "v.js", "in": {"a": "application/json"}, "out": {}}),
        )
        .edge("cmd.out", "lines.lines")
        .edge("cmd.ev", "lines.lines")
        .edge("cmd.ev", "value.a")
        .build();
    let (mut engine, _) = open(compiled);
    engine.input(Input::TransformReady {
        node: "lines".to_owned(),
        error: None,
    });
    engine.input(Input::TransformReady {
        node: "value".to_owned(),
        error: None,
    });
    assert_eq!(asks(&engine.input(stream("par"))), vec![]);
    let effects = engine.input(element("cmd", "ev", json!("x")));
    let calls: Vec<TransformCall> = asks(&effects)
        .into_iter()
        .map(|effect| match effect {
            Effect::RunTransform { call, .. } => call,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        calls,
        vec![
            TransformCall::Lines {
                port: "lines".to_owned(),
                lines: vec!["par\"x\"".to_owned()]
            },
            TransformCall::Value(vec![named("a", json!("x"))]),
        ]
    );
}
