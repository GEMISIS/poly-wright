//! Tests for the graph: nodes and ports, edges, types, commands, cycles,
//! order, assets and usage warnings.

use serde_json::json;

use super::*;
use crate::doc::DEFAULT_MIN_INTERVAL_MS;

/// Compile `doc`, which must succeed.
fn ok(doc: &Value) -> Compiled {
    let assets = Assets::with(&[("transforms/l.js", "x"), ("web/a.html", "x")]);
    compile(doc, &Catalog::baseline(), &assets).unwrap_or_else(|report| unreachable!("{report}"))
}

/// A port by node and name.
fn port<'a>(compiled: &'a Compiled, node: &str, name: &str, emits: bool) -> &'a ResolvedPort {
    let node = &compiled.nodes[node];
    let ports = if emits { &node.emits } else { &node.accepts };
    ports.iter().find(|p| p.name == name).unwrap()
}

#[test]
fn nodes_get_their_ports() {
    let compiled = ok(&doc(json!({
        "schemas": {"cfg": {"type": "object"}},
        "ui": column(json!([
            {"kind": "form", "id": "form", "schema": "cfg"},
            {"kind": "webview", "id": "page", "src": "web/a.html", "note": "custom", "fill": true,
             "ports": {"in": {"data": "application/json"}, "out": {"pick": {"mime": "application/json", "mode": "event"}}}},
            {"kind": "text", "id": "plain"}
        ])),
        "sources": {
            "f": {"kind": "file", "path": "notes.md"},
            "typed": {"kind": "file", "path": "c.json", "mime": "application/json; schema=cfg"},
            "st": {"kind": "state", "schema": "cfg"},
            "loose": {"kind": "state", "key": "other"},
            "tick": {"kind": "timer", "every_ms": 1000},
            "me": {"kind": "panel"},
            "list": {"kind": "files", "globs": ["a/**"]}
        },
        "transforms": {
            "lines": {"kind": "js", "src": "transforms/l.js", "mode": "lines", "in": {"text": "text/plain"}, "out": {"out": "application/json"}},
            "pick": {"kind": "builtin", "name": "pick", "config": {"pointer": ""}}
        },
        "sinks": {
            "save": {"kind": "file", "path": "c.json", "mime": "application/json; schema=cfg"},
            "raw": {"kind": "file", "path": "notes.md"},
            "sheet": {"kind": "file", "path": "art/sheet.png"},
            "blob": {"kind": "file", "path": "art/level.bin"},
            "set": {"kind": "state", "key": "st"},
            "other": {"kind": "state"},
            "ask": {"kind": "agent"},
            "tell": {"kind": "notify"}
        },
        "pipes": [
            {"from": "form.submit", "to": "save.write"}
        ]
    })));
    assert_eq!(
        port(&compiled, "form", "value", false).schema.as_deref(),
        Some("cfg")
    );
    assert_eq!(
        port(&compiled, "form", "submit", true).schema.as_deref(),
        Some("cfg")
    );
    assert_eq!(port(&compiled, "form", "dirty", true).schema, None);
    assert_eq!(port(&compiled, "page", "data", false).mode, PortMode::Value);
    assert_eq!(port(&compiled, "page", "pick", true).mode, PortMode::Event);
    assert!(port(&compiled, "page", "ready", true).mimes.len() == 1);
    assert_eq!(
        port(&compiled, "f", "value", true).mimes,
        [MimePattern::parse("text/markdown").unwrap()]
    );
    assert_eq!(
        port(&compiled, "typed", "value", true).schema.as_deref(),
        Some("cfg")
    );
    assert_eq!(
        port(&compiled, "st", "value", true).schema.as_deref(),
        Some("cfg")
    );
    assert_eq!(port(&compiled, "loose", "value", true).schema, None);
    assert_eq!(
        port(&compiled, "lines", "text", false).mode,
        PortMode::Stream
    );
    let NodeKind::Transform(pick) = &compiled.nodes["pick"].kind else {
        unreachable!()
    };
    assert_eq!(pick.inputs.len(), 1, "builtin ports filled in");
    assert_eq!(compiled.doc.transforms["pick"], *pick);
    assert_eq!(
        port(&compiled, "save", "write", false).schema.as_deref(),
        Some("cfg")
    );
    assert_eq!(
        port(&compiled, "raw", "write", false).mimes,
        [MimePattern::Any]
    );
    // A binary file takes only its own type; raw bytes take anything.
    assert_eq!(
        port(&compiled, "sheet", "write", false).mimes,
        [MimePattern::parse("image/png").unwrap()]
    );
    assert_eq!(
        port(&compiled, "blob", "write", false).mimes,
        [MimePattern::Any]
    );
    assert_eq!(
        port(&compiled, "raw", "conflict", true).mimes,
        [MimePattern::parse("text/markdown").unwrap()]
    );
    assert_eq!(
        port(&compiled, "set", "set", false).schema.as_deref(),
        Some("cfg")
    );
    assert_eq!(port(&compiled, "other", "set", false).schema, None);
    assert!(compiled.nodes["ask"].emits.is_empty() && compiled.nodes["tell"].emits.is_empty());
    assert!(!compiled.nodes.contains_key("plain") || compiled.nodes["plain"].accepts.len() == 1);
}

#[test]
fn pipes_expand_into_edges() {
    let compiled = ok(&doc(json!({
        "ui": column(json!([
            {"kind": "button", "id": "go", "label": "Go"},
            {"kind": "text", "id": "out"}
        ])),
        "sources": {
            "src": {"kind": "files", "globs": ["src/**"]},
            "cfg": {"kind": "file", "path": "c.json"}
        },
        "transforms": {
            "a": {"kind": "builtin", "name": "pick", "config": {"pointer": "/a"}},
            "b": {"kind": "builtin", "name": "pick", "out": {"out": "text/plain"}, "config": {"pointer": "/b"}},
            "wait": {"kind": "builtin", "name": "debounce", "config": {"ms": 250}},
            "slow": {"kind": "builtin", "name": "debounce"}
        },
        "commands": {
            "c": {"argv": ["make"], "category": "make",
                  "triggers": [{"from": "src.changed"}, {"from": "cfg.changed", "min_interval_ms": 50, "debounce_ms": 9}]}
        },
        "pipes": [
            {"from": "cfg.value", "to": "out.value", "via": ["a", "b"], "debounce_ms": 5},
            {"from": "go.click", "to": "c.run"},
            {"from": "go.click", "to": "c.cancel", "min_interval_ms": 3},
            {"from": "cfg.value", "to": "wait.in"},
            {"from": "wait.out", "to": "c.run"},
            {"from": "cfg.value", "to": "slow.in", "debounce_ms": 1},
            {"from": "slow.out", "to": "c.run", "min_interval_ms": 7}
        ]
    })));
    let edge = |from: &str, to: &str| {
        compiled
            .edges
            .iter()
            .find(|e| e.from.to_string() == from && e.to.to_string() == to)
            .cloned()
            .unwrap_or_else(|| unreachable!("{from} -> {to} in {:#?}", compiled.edges))
    };
    let first = edge("cfg.value", "a.in");
    assert_eq!(
        (first.debounce_ms, first.collect, first.pointer.as_str()),
        (Some(5), false, "/pipes/0")
    );
    assert_eq!(edge("a.out", "b.in").debounce_ms, None);
    assert_eq!(edge("b.out", "out.value").min_interval_ms, None);
    assert_eq!(
        edge("go.click", "c.run").min_interval_ms,
        None,
        "a click is deliberate"
    );
    assert_eq!(
        edge("go.click", "c.cancel").min_interval_ms,
        None,
        "only run is guarded"
    );
    assert_eq!(
        edge("wait.out", "c.run").min_interval_ms,
        Some(DEFAULT_MIN_INTERVAL_MS)
    );
    assert_eq!(edge("slow.out", "c.run").min_interval_ms, Some(7));
    assert_eq!(edge("cfg.value", "wait.in").debounce_ms, Some(250));
    assert_eq!(edge("cfg.value", "slow.in").debounce_ms, Some(1));
    let trigger = edge("src.changed", "c.run");
    assert_eq!(
        (
            trigger.min_interval_ms,
            trigger.debounce_ms,
            trigger.pointer.as_str()
        ),
        (Some(1000), None, "/commands/c/triggers/0")
    );
    let other = edge("cfg.changed", "c.run");
    assert_eq!(
        (other.min_interval_ms, other.debounce_ms),
        (Some(50), Some(9))
    );
    let at = |id: &str| compiled.order.iter().position(|n| n == id).unwrap();
    assert!(at("cfg") < at("a") && at("a") < at("b") && at("wait") < at("c"));
}

#[test]
fn pipe_ends_must_exist() {
    let base = |pipes: Value| {
        doc(json!({
            "ui": column(json!([{"kind": "button", "id": "run", "label": "Run"}, {"kind": "text", "id": "text"}])),
            "sources": {"p": {"kind": "panel"}},
            "sinks": {"note": {"kind": "notify"}},
            "transforms": {
                "two": {"kind": "builtin", "name": "merge"},
                "one": {"kind": "builtin", "name": "pick", "config": {"pointer": ""}}
            },
            "pipes": pipes
        }))
    };
    let d = expect(
        &base(json!([{"from": "rn.click", "to": "text.value"}])),
        Code::UnknownNode,
        "/pipes/0/from",
        "there is no node \"rn\"",
    );
    assert_eq!(d.hint.as_deref(), Some("did you mean \"run\"?"));
    let d = expect(
        &base(json!([{"from": "zzzzzz.click", "to": "text.value"}])),
        Code::UnknownNode,
        "/pipes/0/from",
        "zzzzzz",
    );
    assert!(d.hint.unwrap().contains("give the element an \"id\""));
    let d = expect(
        &base(json!([{"from": "run.clik", "to": "text.value"}])),
        Code::UnknownPort,
        "/pipes/0/from",
        "run has no port \"clik\" it emits; it emits click",
    );
    assert_eq!(d.hint.as_deref(), Some("did you mean \"click\"?"));
    let d = expect(
        &base(json!([{"from": "run.label", "to": "text.value"}])),
        Code::UnknownPort,
        "/pipes/0/from",
        "\"label\"",
    );
    assert!(d.hint.unwrap().contains("is a port run accepts"));
    expect(
        &base(json!([{"from": "p.open", "to": "p.open"}])),
        Code::UnknownPort,
        "/pipes/0/to",
        "p has no port \"open\" it accepts; it accepts nothing",
    );
    expect(
        &base(json!([{"from": "run.click", "to": "text.value", "via": ["onee"]}])),
        Code::UnknownNode,
        "/pipes/0/via/0",
        "there is no transform \"onee\"",
    );
    let d = expect(
        &base(json!([{"from": "run.click", "to": "text.value", "via": ["p"]}])),
        Code::BadVia,
        "/pipes/0/via/0",
        "p is not a transform",
    );
    assert!(d.hint.unwrap().contains("directly"));
    expect(
        &base(json!([{"from": "run.click", "to": "text.value", "via": ["two"]}])),
        Code::BadVia,
        "/pipes/0/via/0",
        "two has 2 inputs and 1 outputs",
    );
    expect(
        &doc(
            json!({"commands": {"c": {"argv": ["x"], "category": "make", "triggers": [{"from": "nope.x"}]}}}),
        ),
        Code::UnknownNode,
        "/commands/c/triggers/0/from",
        "there is no node \"nope\"",
    );
    expect(
        &doc(
            json!({"transforms": {"t": {"kind": "builtin", "name": "pick", "fire": ["inn"], "config": {"pointer": ""}}}}),
        ),
        Code::UnknownPort,
        "/transforms/t/fire/0",
        "t has no input \"inn\" to fire on; its inputs are in",
    );
}

#[test]
fn transforms_are_checked_where_they_are_declared() {
    let d = expect(
        &doc(json!({"transforms": {"t": {"kind": "builtin", "name": "pik"}}})),
        Code::BadValue,
        "/transforms/t/name",
        "there is no builtin transform \"pik\"",
    );
    assert_eq!(d.hint.as_deref(), Some("did you mean \"pick\"?"));
    let d = expect(
        &doc(json!({"transforms": {"t": {"kind": "builtin", "name": "pick"}}})),
        Code::BadValue,
        "/transforms/t",
        "t: pick needs config.pointer",
    );
    assert!(d.hint.unwrap().starts_with("pick: "));
    expect(
        &doc(
            json!({"transforms": {"t": {"kind": "builtin", "name": "template", "config": {"template": "{{"}}}}),
        ),
        Code::TransformSyntax,
        "/transforms/t/config",
        "t: the template has a \"{{\" with no \"}}\"",
    );
    let d = expect(
        &doc(
            json!({"transforms": {"t": {"kind": "js", "src": "transforms/t.js", "mode": "lines",
            "in": {"a": "text/plain", "b": "text/plain"}, "out": {}}}}),
        ),
        Code::BadValue,
        "/transforms/t/in",
        "t runs in lines mode, so it has exactly one input",
    );
    assert!(d.hint.unwrap().contains("lines transform"));
}

#[test]
fn types_must_fit() {
    let d = expect(
        &doc(json!({
            "ui": column(json!([{"kind": "text_input", "id": "name", "label": "Name"}, {"kind": "chart", "id": "chart"}])),
            "pipes": [{"from": "name.value", "to": "chart.value"}]
        })),
        Code::MimeMismatch,
        "/pipes/0",
        "name.value emits text/plain, which chart.value doesn't accept; it accepts application/vnd.pipeui.series+json",
    );
    assert!(d.hint.unwrap().contains("via"));
    // A pass-through builtin carries its producers' types.
    let merged = doc(json!({
        "ui": column(json!([{"kind": "badge", "id": "badge"}])),
        "transforms": {
            "a": {"kind": "js", "src": "transforms/a.js", "in": {}, "out": {"s": "application/vnd.pipeui.status+json"}},
            "both": {"kind": "builtin", "name": "merge"},
            "quiet": {"kind": "builtin", "name": "debounce"},
            "idle": {"kind": "builtin", "name": "debounce"}
        },
        "pipes": [
            {"from": "a.s", "to": "both.a"},
            {"from": "both.out", "to": "quiet.in"},
            {"from": "quiet.out", "to": "badge.value"},
            {"from": "idle.out", "to": "both.b"}
        ]
    }));
    let found = errors_with(&merged, &Assets::with(&[("transforms/a.js", "x")]));
    assert!(found.is_empty(), "{found:#?}");
    let unfed = doc(json!({
        "ui": column(json!([{"kind": "chart", "id": "c"}])),
        "transforms": {"idle": {"kind": "builtin", "name": "debounce"}},
        "pipes": [{"from": "idle.out", "to": "c.value"}]
    }));
    expect(
        &unfed,
        Code::MimeMismatch,
        "/pipes/0",
        "idle.out emits application/json",
    );
}

#[test]
fn a_mismatch_hint_names_the_fix() {
    let assets = Assets::with(&[("transforms/a.js", "x")]);
    let to = |sink: Value, port: &str, element: Value| {
        doc(json!({
            "ui": column(json!([element])),
            "transforms": {"a": {"kind": "js", "src": "transforms/a.js", "in": {}, "out": {"o": "application/json"}}},
            "sinks": {"s": sink},
            "pipes": [{"from": "a.o", "to": port}]
        }))
    };
    let hint = |doc: &Value| {
        let found = errors_with(doc, &assets);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert_eq!(found[0].code, Code::MimeMismatch);
        found[0].hint.clone().unwrap()
    };
    let open = to(
        json!({"kind": "open"}),
        "s.open",
        json!({"kind": "divider"}),
    );
    assert_eq!(
        hint(&open),
        "send {\"target\": \"file\", \"path\": ...} as application/vnd.pipeui.open+json, or pipe \
         it through the to-open builtin: add {\"kind\": \"builtin\", \"name\": \"to-open\"} to \
         \"transforms\" and name it in \"via\""
    );
    let chart = to(
        json!({"kind": "notify"}),
        "c.value",
        json!({"kind": "chart", "id": "c"}),
    );
    let found = hint(&chart);
    assert!(
        found.starts_with("pipe it through the to-series builtin"),
        "{found}"
    );
}

#[test]
fn a_command_may_still_use_an_old_category_name() {
    for name in ["testing", "build", "code", "lint"] {
        let panel = doc(json!({"commands": {"c": {"argv": ["x"], "category": name}}}));
        let found = errors_with(&panel, &Assets::with(&[]));
        assert!(found.is_empty(), "{name}: {found:#?}");
    }
}

#[test]
fn an_env_name_may_start_with_and_hold_underscores() {
    let env = json!({"_PRIVATE": "1", "PREVIEW_PORT": "8080"});
    let panel = doc(json!({"commands": {"c": {"argv": ["x"], "category": "run", "env": env}}}));
    let found = errors_with(&panel, &Assets::with(&[]));
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn a_commands_state_pipes_straight_into_a_badge() {
    let panel = doc(json!({
        "ui": column(json!([{"kind": "badge", "id": "status"}])),
        "commands": {"c": {"argv": ["x"], "category": "check"}},
        "pipes": [{"from": "c.state", "to": "status.value"}]
    }));
    let found = errors_with(&panel, &Assets::with(&[]));
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn modes_must_fit() {
    let base = |pipe: Value| {
        doc(json!({
            "ui": column(json!([{"kind": "badge", "id": "b"}, {"kind": "log", "id": "log", "height": 100}, {"kind": "code", "id": "code"}])),
            "sources": {"p": {"kind": "panel"}},
            "commands": {"c": {"argv": ["x"], "category": "make"}},
            "pipes": [{"from": "p.open", "to": "c.run"}, pipe]
        }))
    };
    let d = expect(
        &base(json!({"from": "c.stdout", "to": "b.value"})),
        Code::ModeMismatch,
        "/pipes/1",
        "c.stdout is a stream and b.value takes a value",
    );
    assert!(d.hint.unwrap().contains("collect"));
    let d = expect(
        &base(json!({"from": "c.exit", "to": "log.append", "collect": true})),
        Code::ModeMismatch,
        "/pipes/1",
        "c.exit is a value port; collect gathers a stream",
    );
    assert_eq!(d.hint.as_deref(), Some("remove \"collect\""));
    assert!(errors(&base(json!({"from": "c.stdout", "to": "log.append"}))).is_empty());
    assert!(
        errors(&base(
            json!({"from": "c.stdout", "to": "code.value", "collect": true})
        ))
        .is_empty()
    );
}

#[test]
fn collected_text_takes_the_consumers_type() {
    let compiled = ok(&doc(json!({
        "ui": column(json!([{"kind": "button", "id": "go", "label": "Go"}, {"kind": "code", "id": "code"}, {"kind": "table", "id": "table"}])),
        "transforms": {"parse": {"kind": "builtin", "name": "pick", "config": {"pointer": ""}}},
        "commands": {"c": {"argv": ["x"], "category": "make"}},
        "pipes": [
            {"from": "go.click", "to": "c.run"},
            {"from": "c.stdout", "to": "parse.in", "collect": true},
            {"from": "c.stdout", "to": "code.value", "collect": true},
            {"from": "parse.out", "to": "table.value"},
            {"from": "c.stderr", "to": "table.value", "collect": true}
        ]
    })));
    let label = |to: &str| {
        let edge = compiled
            .edges
            .iter()
            .find(|e| e.to.to_string() == to)
            .unwrap();
        compiled.collect_label(edge)
    };
    assert_eq!(label("parse.in"), Some(Mime::json()));
    assert_eq!(label("code.value"), None, "code takes text/plain itself");
    assert_eq!(label("c.run"), None, "not collected");
    let table = compiled
        .edges
        .iter()
        .find(|e| e.from.port == "stderr")
        .unwrap();
    assert_eq!(
        compiled.collect_label(table),
        Some(Mime::parse(crate::wellknown::TABLE).unwrap())
    );
    let mut stray = table.clone();
    stray.from.node = "gone".to_owned();
    assert_eq!(compiled.collect_label(&stray), None);
    stray.from = table.from.clone();
    stray.to.node = "gone".to_owned();
    assert_eq!(compiled.collect_label(&stray), None);
    stray.to = table.to.clone();
    stray.to.port = "gone".to_owned();
    assert_eq!(compiled.collect_label(&stray), None);
    // A binary producer can't be relabelled.
    let image = ResolvedPort {
        name: "x".to_owned(),
        mimes: vec![MimePattern::parse("application/json").unwrap()],
        mode: PortMode::Value,
        schema: None,
        user_only: false,
    };
    assert_eq!(
        types::collect_label(&[Mime::parse("image/png").unwrap()], &image),
        None
    );
    let any = ResolvedPort {
        mimes: vec![MimePattern::Any],
        ..image
    };
    assert_eq!(types::collect_label(&[Mime::text_plain()], &any), None);
}

#[test]
fn schemas_must_exist_and_fit() {
    let unknown = [
        (
            json!({"ui": {"kind": "form", "schema": "cfgg"}, "schemas": {"cfg": true}}),
            "/ui/schema",
            Some("did you mean \"cfg\"?"),
        ),
        (
            json!({"ui": {"kind": "form", "schema": "zzzzzz"}}),
            "/ui/schema",
            Some("add it to the panel's \"schemas\""),
        ),
        // A schema renamed in one place: the hint says what schemas has.
        (
            json!({"ui": {"kind": "form", "schema": "checklist"}, "schemas": {"steps": true}}),
            "/ui/schema",
            Some(
                "schemas defines only \"steps\": name that here, or rename that key to \
                 \"checklist\"",
            ),
        ),
        (
            json!({"sources": {"s": {"kind": "state", "schema": "checklist"}}, "schemas": {"rows": true, "steps": true}}),
            "/sources/s/schema",
            Some(
                "schemas defines \"rows\", \"steps\": name one of those here, or add \
                 \"checklist\" to schemas",
            ),
        ),
        (
            json!({"sources": {"s": {"kind": "state", "schema": "nope"}}}),
            "/sources/s/schema",
            None,
        ),
        (
            json!({"sources": {"s": {"kind": "file", "path": "a.json", "mime": "application/json; schema=nope"}}}),
            "/sources/s/mime",
            None,
        ),
        (
            json!({"sinks": {"s": {"kind": "file", "path": "a.json", "mime": "application/json; schema=nope"}}}),
            "/sinks/s/mime",
            None,
        ),
        (
            json!({"transforms": {"t": {"kind": "builtin", "name": "pick", "config": {"pointer": ""}, "in": {"in": "application/json; schema=nope"}}}}),
            "/transforms/t/in/in",
            None,
        ),
        (
            json!({"transforms": {"t": {"kind": "builtin", "name": "pick", "config": {"pointer": ""}, "out": {"out": "application/json; schema=nope"}}}}),
            "/transforms/t/out/out",
            None,
        ),
        (
            json!({"ui": {"kind": "webview", "serve": {"dir": "s"}, "fill": true, "ports": {"in": {"a": "application/json; schema=nope"}, "out": {"b": "application/json; schema=nope"}}}}),
            "/ui/ports/in/a",
            None,
        ),
    ];
    for (extra, pointer, hint) in unknown {
        let d = expect(
            &doc(extra),
            Code::UnknownSchema,
            pointer,
            "there is no schema",
        );
        if let Some(hint) = hint {
            assert_eq!(d.hint.as_deref(), Some(hint));
        }
    }
    let fits = |producer: Value, consumer: &str| {
        doc(json!({
            "schemas": {
                "loose": {"type": "object"},
                "strict": {"type": "object", "required": ["a"]},
                "level": {"type": "object", "required": ["level"]}
            },
            "ui": {"kind": "form", "id": "form", "schema": consumer},
            "sources": {"src": producer},
            "pipes": [{"from": "src.value", "to": "form.value"}]
        }))
    };
    let d = expect(
        &fits(json!({"kind": "state", "schema": "loose"}), "strict"),
        Code::SchemaMismatch,
        "/pipes/0",
        "src.value's schema \"loose\" doesn't fit form.value's schema \"strict\": the consumer requires \"a\"",
    );
    assert!(d.hint.unwrap().contains("at least as strict"));
    assert!(errors(&fits(json!({"kind": "state", "schema": "strict"}), "loose")).is_empty());
    assert!(
        errors(&fits(
            json!({"kind": "state", "schema": "strict"}),
            "strict"
        ))
        .is_empty()
    );
    assert!(
        errors(&fits(json!({"kind": "state"}), "strict")).is_empty(),
        "checked at run time"
    );
    assert!(
        errors(&fits(
            json!({"kind": "file", "path": "s.json", "mime": "application/vnd.pipeui.status+json"}),
            "level"
        ))
        .is_empty()
    );
    expect(
        &fits(
            json!({"kind": "file", "path": "s.json", "mime": "application/vnd.pipeui.progress+json"}),
            "level",
        ),
        Code::SchemaMismatch,
        "/pipes/0",
        "src.value's application/vnd.pipeui.progress+json doesn't fit form.value's schema \"level\": the consumer requires \"level\"",
    );
    expect(
        &fits(
            json!({"kind": "file", "path": "s.json", "mime": "application/vnd.pipeui.status+json"}),
            "strict",
        ),
        Code::SchemaMismatch,
        "/pipes/0",
        "",
    );
    assert!(errors(&fits(json!({"kind": "file", "path": "s.json"}), "strict")).is_empty());
    let nested = doc(json!({
        "schemas": {
            "a": {"type": "object", "properties": {"n": {"type": "string"}}},
            "b": {"type": "object", "properties": {"n": {"type": "number"}}}
        },
        "ui": {"kind": "form", "id": "form", "schema": "b"},
        "sources": {"src": {"kind": "state", "schema": "a"}},
        "pipes": [{"from": "src.value", "to": "form.value"}]
    }));
    expect(
        &nested,
        Code::SchemaMismatch,
        "/pipes/0",
        "at /properties/n: the producer may send string",
    );
}

#[test]
fn cycles_need_a_storage_boundary() {
    let looped = doc(json!({
        "transforms": {
            "a": {"kind": "builtin", "name": "pick", "config": {"pointer": ""}},
            "b": {"kind": "builtin", "name": "pick", "config": {"pointer": ""}},
            "c": {"kind": "builtin", "name": "pick", "config": {"pointer": ""}}
        },
        "sinks": {"note": {"kind": "notify"}},
        "pipes": [
            {"from": "a.out", "to": "b.in"},
            {"from": "b.out", "to": "a.in"},
            {"from": "b.out", "to": "c.in"},
            {"from": "c.out", "to": "note.send"}
        ]
    }));
    let d = expect(
        &looped,
        Code::Cycle,
        "/pipes/0",
        "these nodes feed each other with no state or file in between: b -> a -> b",
    );
    assert!(d.hint.unwrap().contains("state sink"));
    let selfish = doc(json!({
        "transforms": {"a": {"kind": "builtin", "name": "pick", "config": {"pointer": ""}}},
        "pipes": [{"from": "a.out", "to": "a.in"}]
    }));
    expect(&selfish, Code::Cycle, "/pipes/0", "a -> a");
    let stored = doc(json!({
        "sources": {"history": {"kind": "state", "initial": []}},
        "transforms": {"add": {"kind": "builtin", "name": "pick", "config": {"pointer": ""}}},
        "sinks": {"save": {"kind": "state", "key": "history"}},
        "pipes": [
            {"from": "history.value", "to": "add.in"},
            {"from": "add.out", "to": "save.set"}
        ]
    }));
    let compiled = ok(&stored);
    assert_eq!(compiled.order.len(), 3);
    let at = |id: &str| compiled.order.iter().position(|n| n == id).unwrap();
    assert!(at("history") < at("add") && at("add") < at("save"));
}

#[test]
fn commands_follow_their_rules() {
    let command = |c: Value| {
        doc(json!({
            "ui": column(json!([{"kind": "button", "id": "go", "label": "Go"}, {"kind": "text_input", "id": "name", "label": "N"}])),
            "commands": {"c": c},
            "pipes": [{"from": "go.click", "to": "c.run"}]
        }))
    };
    let d = expect(
        &command(json!({"argv": [], "category": "make"})),
        Code::BadArgv,
        "/commands/c/argv",
        "c's argv is empty",
    );
    assert!(d.hint.unwrap().contains("argv[0] is the program"));
    expect(
        &command(json!({"argv": ["{tool}"], "category": "make"})),
        Code::BadArgv,
        "/commands/c/argv/0",
        "c's program \"{tool}\" must be a literal name",
    );
    expect(
        &command(json!({"argv": [""], "category": "make"})),
        Code::BadArgv,
        "/commands/c/argv/0",
        "must be a literal name",
    );
    let d = expect(
        &command(json!({"argv": ["echo", "{nme}"], "category": "make",
        "params": {"name": {"from": "name.value", "pattern": "[a-z]+"}}})),
        Code::BadPlaceholder,
        "/commands/c/argv/1",
        "{nme} names no param of c",
    );
    assert_eq!(d.hint.as_deref(), Some("did you mean \"name\"?"));
    let d = expect(
        &command(json!({"argv": ["echo"], "category": "make", "env": {"X": "{zzzzzz}"}})),
        Code::BadPlaceholder,
        "/commands/c/env/X",
        "{zzzzzz} names no param",
    );
    assert!(d.hint.unwrap().contains("declare it in params"));
    expect(
        &command(json!({"argv": ["echo", "{oops"], "category": "make"})),
        Code::BadPlaceholder,
        "/commands/c/argv/1",
        "has a \"{\" with no \"}\"",
    );
    let d = expect(
        &command(json!({"argv": ["echo", "{name}"], "category": "make",
        "params": {"name": {"from": "name.value"}}})),
        Code::UnguardedParam,
        "/commands/c/params/name",
        "c's param \"name\" has neither a pattern nor an enum",
    );
    assert!(d.hint.unwrap().contains("pattern"));
    expect(
        &command(json!({"argv": ["echo", "{name}"], "category": "make",
        "params": {"name": {"from": "name.value", "enum": []}}})),
        Code::BadValue,
        "/commands/c/params/name/enum",
        "allows no values",
    );
    expect(
        &command(json!({"argv": ["echo", "{name}"], "category": "make",
        "params": {"name": {"from": "name.nope", "enum": ["a"]}}})),
        Code::UnknownPort,
        "/commands/c/params/name/from",
        "name has no port \"nope\" it emits",
    );
    let unused = command(json!({"argv": ["echo", "{{literal}}"], "category": "make",
        "params": {"spare": {"from": "name.value", "enum": ["a"]}}}));
    let found = warnings(&unused);
    expect_in(
        &found,
        Code::Unused,
        "/commands/c/params/spare",
        "c's param \"spare\" is used by no placeholder",
    );
}

#[test]
fn assets_must_exist() {
    let transforms = doc(json!({
        "ui": {"kind": "webview", "src": "web/page.html", "note": "a custom view", "fill": true},
        "transforms": {
            "js": {"kind": "js", "src": "transforms/a.js", "in": {}, "out": {}},
            "wasm": {"kind": "wasm", "src": "transforms/b.wasm", "in": {}, "out": {}},
            "ext": {"kind": "js", "src": "transforms/c.ts", "in": {}, "out": {}},
            "noext": {"kind": "wasm", "src": "transforms/d", "in": {}, "out": {}},
            "io": {"kind": "js", "src": "broken/e.js", "in": {}, "out": {}},
            "big": {"kind": "js", "src": "transforms/big.js", "in": {}, "out": {}}
        }
    }));
    let big = "x".repeat(TEXT_CAP + 1);
    let assets = Assets::with(&[("transforms/b.wasm", "\0asm"), ("transforms/big.js", &big)]);
    let found = errors_with(&transforms, &assets);
    let d = expect_in(
        &found,
        Code::MissingAsset,
        "/transforms/js/src",
        "the panel folder has no \"transforms/a.js\"",
    );
    assert_eq!(
        d.hint.as_deref(),
        Some("write it to .polywright/panels/t/transforms/a.js")
    );
    expect_in(
        &found,
        Code::MissingAsset,
        "/ui/src",
        "the panel folder has no \"web/page.html\"",
    );
    expect_in(
        &found,
        Code::BadAsset,
        "/transforms/ext/src",
        "\"transforms/c.ts\" must be a .js or .mjs file",
    );
    expect_in(
        &found,
        Code::BadAsset,
        "/transforms/noext/src",
        "must be a .wasm file",
    );
    expect_in(
        &found,
        Code::MissingAsset,
        "/transforms/io/src",
        "\"broken/e.js\" couldn't be read: disk on fire",
    );
    expect_in(
        &found,
        Code::BadAsset,
        "/transforms/big/src",
        "is 1048577 bytes; the most allowed is 1048576",
    );
    assert!(!found.iter().any(|d| d.pointer == "/transforms/wasm/src"));
    assert_eq!(WASM_CAP, 8 << 20);
}

#[test]
fn a_pages_blocked_code_is_warned_about() {
    let page = doc(json!({
        "ui": {"kind": "webview", "src": "web/page.html", "note": "a custom view", "fill": true}
    }));
    let blocked = |html: &str| -> Vec<Diagnostic> {
        let assets = Assets::with(&[("web/page.html", html)]);
        let compiled = compile(&page, &Catalog::baseline(), &assets)
            .unwrap_or_else(|report| unreachable!("{report}"));
        let warnings = compiled.warnings.warnings.into_iter();
        warnings.filter(|d| d.code == Code::WebBlocked).collect()
    };
    let clean = "<script>document.querySelector('b').addEventListener('click', go)</script>";
    assert!(blocked(clean).is_empty());
    let handlers = "<b onclick=a()>\n<b onclick=b()><b onclick=c()><b onclick=d()>\
        <b onclick=e()><a href='javascript:f()'>";
    let found = blocked(handlers);
    let d = expect_in(
        &found,
        Code::WebBlocked,
        "/ui/src",
        "\"web/page.html\" has code that never runs (line 1: <b onclick>, line 2: <b onclick>, \
         line 2: <b onclick>, line 2: <b onclick>, line 2: <b onclick> and 1 more): an inline \
         event handler is blocked",
    );
    assert!(d.hint.is_some_and(|hint| hint.contains("addEventListener")));
    let urls = blocked("<a href=\"javascript:void(0)\">");
    expect_in(
        &urls,
        Code::WebBlocked,
        "/ui/src",
        "(line 1: <a href>): a javascript: URL is blocked",
    );
}

#[test]
fn unused_nodes_are_warned_about() {
    let found = warnings(&doc(json!({
        "ui": column(json!([{"kind": "text", "id": "lonely"}, {"kind": "button", "id": "go", "label": "Go"}])),
        "sources": {"p": {"kind": "panel"}},
        "transforms": {"t": {"kind": "builtin", "name": "pick", "config": {"pointer": ""}}},
        "commands": {"c": {"argv": ["x"], "category": "make"},
                     "d": {"argv": ["y", "{n}"], "category": "make", "params": {"n": {"from": "go.click", "enum": ["a"]}}}},
        "sinks": {"s": {"kind": "notify"}},
        "pipes": [{"from": "go.click", "to": "d.run"}]
    })));
    expect_in(
        &found,
        Code::Unused,
        "/ui/children/0",
        "no pipe or param uses lonely",
    );
    expect_in(
        &found,
        Code::Unused,
        "/sources/p",
        "nothing reads p's output",
    );
    expect_in(
        &found,
        Code::Unused,
        "/transforms/t",
        "nothing reads t's output",
    );
    expect_in(&found, Code::Unused, "/commands/c", "nothing runs c");
    expect_in(&found, Code::Unused, "/sinks/s", "nothing is sent to s");
    assert!(
        !found
            .iter()
            .any(|d| d.pointer == "/commands/d" || d.pointer == "/ui/children/1")
    );
}

#[test]
fn secrets_never_reach_project_files() {
    let secret_input = doc(json!({
        "ui": column(json!([{"kind": "text_input", "id": "token", "label": "Token", "secret": true}])),
        "transforms": {"wrap": {"kind": "builtin", "name": "pick", "in": {"in": "text/plain"}, "config": {"pointer": ""}}},
        "sinks": {"save": {"kind": "file", "path": "token.txt"}},
        "pipes": [
            {"from": "token.value", "to": "wrap.in"},
            {"from": "token.draft", "to": "wrap.in"},
            {"from": "wrap.out", "to": "save.write"}
        ]
    }));
    let d = expect(
        &secret_input,
        Code::Secret,
        "/ui/children/0",
        "token is secret, but its text reaches save, which writes to the project",
    );
    assert!(d.hint.unwrap().contains("local state sink"));
    let shared = doc(json!({
        "ui": column(json!([{"kind": "text_input", "id": "token", "label": "Token", "secret": true}])),
        "transforms": {"wrap": {"kind": "builtin", "name": "pick", "in": {"in": "text/plain"}, "config": {"pointer": ""}}},
        "sinks": {"keep": {"kind": "state", "storage": "shared"}},
        "pipes": [{"from": "token.draft", "to": "wrap.in"}, {"from": "wrap.out", "to": "keep.set"}]
    }));
    expect(&shared, Code::Secret, "/ui/children/0", "reaches keep");
    let local = doc(json!({
        "ui": column(json!([{"kind": "text_input", "id": "token", "label": "Token", "secret": true}])),
        "transforms": {"wrap": {"kind": "builtin", "name": "pick", "in": {"in": "text/plain"}, "config": {"pointer": ""}}},
        "sinks": {"keep": {"kind": "state"}},
        "pipes": [{"from": "token.value", "to": "wrap.in"}, {"from": "wrap.out", "to": "keep.set"}]
    }));
    assert!(warnings(&local).is_empty());
    let form = doc(json!({
        "schemas": {"cfg": {"type": "object"}},
        "ui": column(json!([
            {"kind": "form", "id": "cfg", "schema": "cfg", "fields": {"token": {"secret": true}, "name": {}}},
            {"kind": "form", "id": "plain", "schema": "cfg", "fields": {"name": {"label": "Name"}}}
        ])),
        "sinks": {"save": {"kind": "file", "path": "c.json"}, "other": {"kind": "file", "path": "d.json"}},
        "pipes": [{"from": "cfg.submit", "to": "save.write"}, {"from": "plain.submit", "to": "other.write"}]
    }));
    let found = warnings(&form);
    expect_in(
        &found,
        Code::Secret,
        "/ui/children/0",
        "cfg's secret fields are left out of what save writes",
    );
    assert_eq!(found.len(), 1);
    let unwired = doc(json!({
        "schemas": {"cfg": {"type": "object"}},
        "ui": column(json!([{"kind": "form", "id": "cfg", "schema": "cfg", "fields": {"token": {"secret": true}}}])),
        "sinks": {"keep": {"kind": "state"}},
        "pipes": [{"from": "cfg.submit", "to": "keep.set"}]
    }));
    assert!(warnings(&unwired).is_empty());
}

#[test]
fn only_a_commands_run_is_guarded() {
    let compiled = ok(&doc(json!({
        "sources": {"p": {"kind": "panel"}},
        "transforms": {"t": {"kind": "builtin", "name": "pick", "in": {"run": "application/json"}, "config": {"pointer": ""}}},
        "sinks": {"n": {"kind": "notify"}},
        "pipes": [{"from": "p.open", "to": "t.run"}, {"from": "t.out", "to": "n.send"}]
    })));
    assert_eq!(compiled.edges[0].min_interval_ms, None);
}

#[test]
fn pass_throughs_merge_their_producers_types_once() {
    let found = errors_with(
        &doc(json!({
            "ui": column(json!([{"kind": "badge", "id": "badge"}])),
            "transforms": {
                "a": {"kind": "js", "src": "transforms/a.js", "in": {}, "out": {"s": "application/vnd.pipeui.status+json"}},
                "both": {"kind": "builtin", "name": "merge"}
            },
            "pipes": [
                {"from": "a.s", "to": "both.a"},
                {"from": "a.s", "to": "both.b"},
                {"from": "both.out", "to": "badge.value"}
            ]
        })),
        &Assets::with(&[("transforms/a.js", "x")]),
    );
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn only_concrete_types_are_produced() {
    let patterns = [
        MimePattern::Any,
        MimePattern::parse("text/*").unwrap(),
        MimePattern::Exact(Mime::json()),
    ];
    assert_eq!(types::exact(&patterns), [Mime::json()]);
    let mixed = ResolvedPort {
        name: "x".to_owned(),
        mimes: vec![
            MimePattern::parse("image/*").unwrap(),
            MimePattern::Exact(Mime::json()),
        ],
        mode: PortMode::Value,
        schema: None,
        user_only: false,
    };
    assert_eq!(
        types::collect_label(&[Mime::text_plain()], &mixed),
        Some(Mime::json())
    );
}

#[test]
fn schemas_are_compared_only_when_both_are_known() {
    let base = |producer: &str, consumer: &str| {
        doc(json!({
            "schemas": {"known": {"type": "object", "required": ["a"]}},
            "transforms": {
                "a": {"kind": "builtin", "name": "pick", "config": {"pointer": ""},
                      "out": {"out": format!("application/json; schema={producer}")}},
                "b": {"kind": "builtin", "name": "pick", "config": {"pointer": ""},
                      "in": {"in": format!("application/json; schema={consumer}")}}
            },
            "sinks": {"n": {"kind": "notify"}},
            "pipes": [{"from": "a.out", "to": "b.in"}, {"from": "b.out", "to": "n.send"}]
        }))
    };
    for (producer, consumer, pointer) in [
        ("known", "missing", "/transforms/b/in/in"),
        ("missing", "known", "/transforms/a/out/out"),
    ] {
        let found = errors(&base(producer, consumer));
        assert_eq!(found.len(), 1, "{found:#?}");
        expect_in(
            &found,
            Code::UnknownSchema,
            pointer,
            "there is no schema \"missing\"",
        );
    }
    let mixed = doc(json!({
        "schemas": {"known": {"type": "object", "required": ["level"]}},
        "transforms": {
            "s": {"kind": "js", "src": "transforms/s.js", "in": {}, "out": {
                "status": "application/vnd.pipeui.status+json",
                "progress": "application/vnd.pipeui.progress+json"}},
            "both": {"kind": "builtin", "name": "merge"},
            "b": {"kind": "builtin", "name": "pick", "config": {"pointer": ""},
                  "in": {"in": "application/json; schema=known"}}
        },
        "sinks": {"n": {"kind": "notify"}},
        "pipes": [
            {"from": "s.status", "to": "both.a"},
            {"from": "s.progress", "to": "both.b"},
            {"from": "both.out", "to": "b.in"},
            {"from": "b.out", "to": "n.send"}
        ]
    }));
    let found = errors_with(&mixed, &Assets::with(&[("transforms/s.js", "x")]));
    assert!(
        found.is_empty(),
        "two possible types are checked at run time: {found:#?}"
    );
}

#[test]
fn host_nodes_are_held_to_their_kinds_and_get_their_ports() {
    use crate::engine::tests::hosted::{NoAssets, host_catalog, hosted_doc};
    let compiled = compile(&hosted_doc(), &host_catalog(), &NoAssets).unwrap();
    assert_eq!(compiled.doc.edits, vec!["shot".to_owned()]);
    let category = |id: &str| match &compiled.nodes[id].kind {
        NodeKind::Sink(crate::doc::Sink::Host(host)) => host.category,
        other => unreachable!("{other:?}"),
    };
    assert_eq!(category("keep"), None);
    assert_eq!(
        category("drop"),
        Some(crate::host::CommandCategory::Destructive)
    );
    assert!(matches!(
        &compiled.doc.sinks["drop"],
        crate::doc::Sink::Host(host) if host.category.is_some()
    ));
    assert_eq!(port(&compiled, "rows", "value", true).mimes.len(), 1);
    assert_eq!(
        port(&compiled, "keep", "save", false).mode,
        crate::payload::PortMode::Event
    );
    let mut wrong = hosted_doc();
    wrong["sources"]["rows"] = json!({"kind": "records", "off": "shot"});
    wrong["sinks"]["keep"] = json!({"kind": "sav"});
    wrong["edits"] = json!([""]);
    let found = match compile(&wrong, &host_catalog(), &NoAssets) {
        Ok(_) => unreachable!(),
        Err(report) => report.errors,
    };
    expect_in(
        &found,
        Code::UnknownKey,
        "/sources/rows/off",
        "takes of, query",
    );
    expect_in(&found, Code::MissingKey, "/sources/rows", "needs \"of\"");
    let kind = expect_in(&found, Code::BadValue, "/sinks/keep/kind", "file, state");
    assert_eq!(kind.hint.as_deref(), Some("did you mean \"save\"?"));
    expect_in(&found, Code::BadValue, "/edits/0", "is empty");
    // Without the host's catalog, its nodes are unknown.
    let found = errors(&hosted_doc());
    expect_in(&found, Code::BadValue, "/sources/rows/kind", "file, files");
}
