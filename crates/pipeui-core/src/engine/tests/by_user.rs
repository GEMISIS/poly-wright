//! Only the user starts work: what reaches a port only the user may send
//! to comes from an element event, or from a transform's result or a host
//! sink's answer that one set off, and never by a pipe that could carry
//! anything else.

use super::hosted::{NoAssets, host_catalog};
use super::*;
use crate::diag::Code;
use crate::host::Named;

/// `doc`'s panel compiled against the test host's catalog.
fn compiled(pipes: Value) -> Compiled {
    let doc = json!({
        "pipeui": 1, "id": "panel", "title": "Panel",
        "ui": {"kind": "column", "children": [
            {"kind": "table", "id": "list"},
            {"kind": "button", "id": "make", "label": "Make"},
            {"kind": "text_input", "id": "name", "label": "Name"}
        ]},
        "sources": {"rows": {"kind": "records", "of": "shot"}},
        "transforms": {"open": {"kind": "builtin", "name": "selection"}},
        "sinks": {
            "gen": {"kind": "start", "title": "Generate post video"},
            "again": {"kind": "start"}
        },
        "pipes": pipes
    });
    crate::compile::compile(&doc, &host_catalog(), &NoAssets)
        .unwrap_or_else(|report| panic!("{report}"))
}

/// The host calls the effects asked for: each sink, port and whether the
/// user's doing sent it.
fn sends(effects: &[Effect]) -> Vec<(String, String, bool)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::HostSend { call, input, .. } => {
                Some((call.node.clone(), input.port.clone(), call.by_user))
            }
            _ => None,
        })
        .collect()
}

/// The runtime diagnostics of code [`Code::NotByUser`] the effects report.
fn stopped(effects: &[Effect]) -> Vec<String> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Diagnostic(diagnostic) if diagnostic.code == Code::NotByUser => {
                Some(diagnostic.message.clone())
            }
            _ => None,
        })
        .collect()
}

/// What the records source delivered.
fn rows(value: Value) -> Input {
    let mime = crate::Mime::parse(super::hosted::RECORDS_MIME).unwrap();
    Input::Host {
        node: "rows".to_owned(),
        result: Ok(vec![Named {
            port: "value".to_owned(),
            payload: Payload::json_as(mime, &value),
        }]),
    }
}

#[test]
fn a_click_starts_work_and_what_it_starts_answers_as_the_user() {
    let (mut engine, _) = open(compiled(json!([
        {"from": "make.click", "to": "gen.go"},
        {"from": "gen.started", "to": "again.go"}
    ])));
    let effects = engine.input(element("make", "click", json!({"type": "click"})));
    assert_eq!(
        sends(&effects),
        vec![("gen".to_owned(), "go".to_owned(), true)]
    );
    let run = match &asks(&effects)[..] {
        [Effect::HostSend { run, .. }] => *run,
        other => panic!("{other:?}"),
    };
    let effects = engine.input(Input::HostDone {
        run,
        result: Ok(vec![Named {
            port: "started".to_owned(),
            payload: Payload::json(&json!({"task": "t1"})),
        }]),
    });
    assert_eq!(
        sends(&effects),
        vec![("again".to_owned(), "go".to_owned(), true)]
    );
    assert_eq!(stopped(&effects), Vec::<String>::new());
}

#[test]
fn a_refresh_never_starts_work_and_the_panel_says_so_once() {
    let (mut engine, _) = open(compiled(json!([
        {"from": "rows.value", "to": "gen.go"}
    ])));
    let effects = engine.input(rows(json!({"items": [{"key": "shot/a"}]})));
    assert_eq!(sends(&effects), Vec::new());
    let message = "This panel tried to set off \"Generate post video\" (gen.go) on its own (from \
                   rows.value), and it was stopped: only something the user does, such as a \
                   click, may.";
    assert_eq!(stopped(&effects), vec![message.to_owned()]);
    assert_eq!(
        issues(&effects),
        vec![("gen".to_owned(), Some(message.to_owned()))]
    );
    // Every later refresh is stopped too, without saying it again.
    let effects = engine.input(rows(json!({"items": [{"key": "shot/b"}]})));
    assert_eq!(sends(&effects), Vec::new());
    assert_eq!(stopped(&effects), Vec::<String>::new());
    assert_eq!(issues(&effects), Vec::new());
}

#[test]
fn a_selection_s_item_never_starts_work_even_while_the_user_picks() {
    let (mut engine, _) = open(compiled(json!([
        {"from": "rows.value", "to": "open.items"},
        {"from": "list.select", "to": "open.select"},
        {"from": "open.rows", "to": "list.value"},
        {"from": "open.item", "to": "gen.go"},
        {"from": "make.click", "to": "gen.go"}
    ])));
    engine.input(Input::TransformReady {
        node: "open".to_owned(),
        error: None,
    });
    let item = |key: &str| Named {
        port: "item".to_owned(),
        payload: Payload::json(&json!({"key": key})),
    };
    // The list loads: the selection opens the first item on its own.
    let effects = engine.input(rows(
        json!({"items": [{"key": "shot/a"}, {"key": "shot/b"}]}),
    ));
    let run = match &asks(&effects)[..] {
        [Effect::RunTransform { run, .. }] => *run,
        other => panic!("{other:?}"),
    };
    let effects = engine.input(Input::TransformDone {
        run,
        result: Ok(vec![item("shot/a")]),
    });
    assert_eq!(sends(&effects), Vec::new());
    assert_eq!(stopped(&effects).len(), 1);
    // The user picks a row: still not a request to start work.
    let effects = engine.input(element("list", "select", json!({"key": "shot/b"})));
    let run = match &asks(&effects)[..] {
        [Effect::RunTransform { run, .. }] => *run,
        other => panic!("{other:?}"),
    };
    let effects = engine.input(Input::TransformDone {
        run,
        result: Ok(vec![item("shot/b")]),
    });
    assert_eq!(sends(&effects), Vec::new());
    // The button still works.
    let effects = engine.input(element("make", "click", json!({"type": "click"})));
    assert_eq!(
        sends(&effects),
        vec![("gen".to_owned(), "go".to_owned(), true)]
    );
}

#[test]
fn a_value_replayed_on_reload_never_starts_work() {
    let (mut engine, _) = open(compiled(json!([])));
    // The user typed before the pipe was there.
    engine.input(element("name", "value", json!("hero")));
    let effects = engine.input(Input::Reload(Box::new(compiled(json!([
        {"from": "name.value", "to": "gen.go"}
    ])))));
    assert_eq!(sends(&effects), Vec::new());
    assert_eq!(stopped(&effects).len(), 1);
    // Typing now starts it; the same value replayed again is dropped
    // without a word.
    let effects = engine.input(element("name", "value", json!("villain")));
    assert_eq!(
        sends(&effects),
        vec![("gen".to_owned(), "go".to_owned(), true)]
    );
    let again = compiled(json!([
        {"from": "name.value", "to": "gen.go"},
        {"from": "make.click", "to": "again.go"}
    ]));
    let effects = engine.input(Input::Reload(Box::new(again)));
    assert_eq!(sends(&effects), Vec::new());
    assert_eq!(stopped(&effects), Vec::<String>::new());
}
