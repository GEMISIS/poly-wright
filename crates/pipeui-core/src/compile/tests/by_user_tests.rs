//! Tests for the rule that only the user starts work or changes things: a
//! pipe into a user-only port from something that sends on its own is a
//! warning when compiling and an error when checking.

use serde_json::{Value, json};

use super::*;
use crate::compile::by_user::{set_off, unasked};
use crate::engine::tests::hosted::{NoAssets, host_catalog};
use crate::engine::tests::{graph, p};

/// `extra` merged into a minimal document, compiled against the test
/// host's catalog with `assets`.
fn compiled_with(extra: Value, assets: &Assets) -> Compiled {
    compile(&doc(extra), &host_catalog(), assets).unwrap_or_else(|report| panic!("{report}"))
}

/// The pipes `extra` has that would set off work on their own.
fn found(extra: Value) -> Vec<Diagnostic> {
    found_with(extra, &Assets::default())
}

/// [`found`] with `assets`.
fn found_with(extra: Value, assets: &Assets) -> Vec<Diagnostic> {
    let compiled = compiled_with(extra, assets);
    let warnings = compiled.warnings.warnings.into_iter();
    warnings
        .filter(|warning| warning.code == Code::NotByUser)
        .collect()
}

/// A list of records, the selection that keeps one open, a Make button,
/// a text input, and a sink that starts work, piped by `pipes`.
fn panel(pipes: Value) -> Value {
    json!({
        "ui": column(json!([
            {"kind": "table", "id": "list"},
            {"kind": "button", "id": "make", "label": "Make"},
            {"kind": "text_input", "id": "name", "label": "Name"}
        ])),
        "sources": {"rows": {"kind": "records", "of": "shot"}},
        "transforms": {"open": {"kind": "builtin", "name": "selection"}},
        "sinks": {
            "gen": {"kind": "start", "title": "Generate post video"},
            "again": {"kind": "start"},
            "keep": {"kind": "save"}
        },
        "pipes": pipes
    })
}

/// The pipes that keep a record open.
fn keeping() -> Vec<Value> {
    vec![
        json!({"from": "rows.value", "to": "open.items"}),
        json!({"from": "list.select", "to": "open.select"}),
        json!({"from": "open.rows", "to": "list.value"}),
    ]
}

/// [`keeping`], then `more`.
fn with(more: &[Value]) -> Value {
    let mut pipes = keeping();
    pipes.extend(more.iter().cloned());
    Value::Array(pipes)
}

#[test]
fn a_selection_s_item_into_a_user_only_port_would_start_work_on_every_refresh() {
    let extra = panel(with(&[
        json!({"from": "open.item", "to": "gen.go"}),
        json!({"from": "make.click", "to": "gen.go"}),
    ]));
    let found = found(extra.clone());
    let [only] = &found[..] else {
        panic!("{found:#?}")
    };
    assert_eq!(only.pointer, "/pipes/3");
    assert_eq!(
        only.message,
        "open.item would set off \"Generate post video\" (gen.go) on its own, whenever rows \
         (records) loads or changes: only what the user does may reach gen.go"
    );
    let hint = only.hint.as_deref().unwrap_or_default();
    assert!(hint.starts_with("pipe a button's click"), "{hint}");
    assert!(hint.contains("(\"fire\": [\"click\"])"), "{hint}");
    // It compiles, so a panel already saved keeps running, but never
    // passes the check.
    let report = check(&doc(extra), &host_catalog(), &NoAssets, None);
    assert_eq!(report.errors, found);
    assert!(
        report
            .warnings
            .iter()
            .all(|warning| warning.code != Code::NotByUser)
    );
}

#[test]
fn what_the_user_does_reaches_a_user_only_port() {
    let assets = Assets::with(&[("transforms/again.js", "export function run() {}")]);
    let extra = panel(with(&[
        // A click, a value the user types, and what a started run answers.
        json!({"from": "make.click", "to": "gen.go"}),
        json!({"from": "name.value", "to": "gen.go"}),
        json!({"from": "gen.started", "to": "again.go"}),
        // A transform that fires on the click alone, sampling the item.
        json!({"from": "make.click", "to": "pair.click"}),
        json!({"from": "open.item", "to": "pair.item"}),
        json!({"from": "pair.out", "to": "again.go"}),
        // One reached twice through the same transform.
        json!({"from": "make.click", "to": "twice.a"}),
        json!({"from": "twice.out", "to": "both.a"}),
        json!({"from": "twice.out", "to": "both.b"}),
        json!({"from": "both.out", "to": "gen.go"}),
        // A value port only binds: anything may reach it.
        json!({"from": "open.item", "to": "gen.open"}),
    ]));
    let mut extra = extra;
    let transforms = extra["transforms"].as_object_mut().unwrap();
    transforms.insert(
        "pair".to_owned(),
        json!({
            "kind": "js", "src": "transforms/again.js", "fire": ["click"],
            "in": {"click": {"mime": "application/vnd.pipeui.event+json", "mode": "event"},
                   "item": "application/json"},
            "out": {"out": {"mime": "application/json", "mode": "event"}}
        }),
    );
    transforms.insert(
        "twice".to_owned(),
        json!({"kind": "builtin", "name": "merge"}),
    );
    transforms.insert(
        "both".to_owned(),
        json!({"kind": "builtin", "name": "merge"}),
    );
    assert_eq!(found_with(extra, &assets), Vec::new());
}

#[test]
fn whatever_sends_on_its_own_is_named() {
    let cases = [
        (
            json!({"from": "make.click", "to": "gen.go", "debounce_ms": 300}),
            "the pipe from make.click waits 300 ms for a pause",
        ),
        (
            json!({"from": "keep.saved", "to": "gen.go"}),
            "keep sends saved on its own",
        ),
        (
            json!({"from": "gen.state", "to": "again.go"}),
            "gen sends state on its own",
        ),
    ];
    for (pipe, cause) in cases {
        let found = found(panel(with(&[pipe])));
        assert!(
            found.iter().any(|d| d.message.contains(cause)),
            "{cause}: {found:#?}"
        );
    }
}

#[test]
fn the_core_sinks_take_only_what_the_user_does() {
    let extra = json!({
        "ui": column(json!([{"kind": "button", "id": "go", "label": "Go"}])),
        "sources": {
            "notes": {"kind": "file", "path": "notes.md"},
            "kept": {"kind": "state", "initial": {}},
            "tick": {"kind": "timer", "every_ms": 1000},
            "pics": {"kind": "files", "globs": ["*.png"]},
            "panel": {"kind": "panel"}
        },
        "commands": {
            "build": {"argv": ["make"], "category": "make"},
            "fmt": {"argv": ["fmt"], "category": "edit", "title": "Format the code",
                    "triggers": [{"from": "panel.open"}]},
            "lint": {"argv": ["lint"], "category": "check",
                     "triggers": [{"from": "panel.open"}]}
        },
        "sinks": {
            "save": {"kind": "file", "path": "out.md"},
            "ask": {"kind": "agent"},
            "ping": {"kind": "notify"}
        },
        "pipes": [
            {"from": "notes.value", "to": "save.write"},
            {"from": "tick.tick", "to": "ask.send"},
            {"from": "kept.value", "to": "ping.send"},
            {"from": "pics.changed", "to": "ask.send"},
            {"from": "build.output", "to": "ping.send", "collect": true},
            {"from": "save.written", "to": "ask.send"},
            {"from": "go.click", "to": "build.run"}
        ]
    });
    let found = found(extra);
    let said: Vec<(&str, &str)> = found
        .iter()
        .map(|d| (d.pointer.as_str(), d.message.as_str()))
        .collect();
    let expected = [
        ("/pipes/0", "notes's file is read or changes"),
        ("/pipes/1", "tick ticks"),
        ("/pipes/2", "kept's stored value loads or changes"),
        ("/pipes/3", "pics's files are listed or change"),
        ("/pipes/4", "build's process runs or ends"),
        ("/pipes/5", "save's writes land"),
        (
            "/commands/fmt/triggers/0",
            "panel.open would set off \"Format the code\" (fmt.run)",
        ),
        ("/commands/fmt/triggers/0", "the panel opens or is shown"),
    ];
    for (pointer, text) in expected {
        assert!(
            said.iter()
                .any(|(at, message)| *at == pointer && message.contains(text)),
            "{pointer} {text}: {said:#?}"
        );
    }
    // A check runs on its own; so does a build a click starts.
    assert_eq!(found.len(), 7, "{said:#?}");
}

#[test]
fn a_graph_naming_a_node_it_lacks_finds_nothing_from_it() {
    let mut compiled = graph()
        .sink("gen", json!({"kind": "notify"}))
        .accepts("gen", "send", "*/*")
        .edge("ghost.out", "gen.send")
        .edge("ghost.out", "nobody.send")
        .build();
    compiled.nodes.get_mut("gen").unwrap().accepts[0].user_only = true;
    assert_eq!(unasked(&compiled.nodes, &compiled.edges), Vec::new());
    assert_eq!(set_off(&compiled.nodes, &p("gen.send")), "gen.send");
    assert_eq!(set_off(&compiled.nodes, &p("nobody.send")), "nobody.send");
}

#[test]
fn a_port_is_marked_user_only_by_name_and_code() {
    let port = crate::catalog::PortSpec {
        name: "go",
        mimes: &["*/*"],
        mode: crate::payload::PortMode::Event,
        doc: "Start it.",
        user_only: false,
    };
    let marked = std::hint::black_box(port).only_by_user();
    assert!(marked.user_only);
    assert_eq!(Code::NotByUser.as_str(), "not-by-user");
    assert_eq!(Code::NotByUser.to_string(), "not-by-user");
}
