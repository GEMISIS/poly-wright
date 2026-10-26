//! Tests for the builtin transforms: preparing (ports and config), running,
//! the template language, the CSV reader and Mermaid read as a graph.

use std::sync::Arc;

use serde_json::json;

use super::*;
use crate::doc::Transform as Def;

/// A spec for builtin `name` with its own ports and `config`.
fn spec(name: &str, config: Value) -> TransformSpec {
    let builtin = get(name).unwrap();
    TransformSpec {
        panel: "p".to_owned(),
        node: "n".to_owned(),
        def: Def {
            engine: crate::doc::TransformEngine::Builtin {
                name: name.to_owned(),
            },
            inputs: builtin.input_decls(),
            outputs: builtin.output_decls(),
            fire: None,
            mode: builtin.mode,
            limits: Default::default(),
            tests: Vec::new(),
            config: (!config.is_null()).then_some(config),
        },
    }
}

/// `spec` with its ports replaced.
fn ported(mut spec: TransformSpec, ins: &[(&str, &str)], outs: &[(&str, &str)]) -> TransformSpec {
    let decls = |ports: &[(&str, &str)]| {
        ports
            .iter()
            .map(|(name, mime)| {
                (
                    (*name).to_owned(),
                    PortDecl::value(Mime::parse(mime).unwrap()),
                )
            })
            .collect()
    };
    spec.def.inputs = decls(ins);
    spec.def.outputs = decls(outs);
    spec
}

/// The prepare error's kind and message.
fn refused(spec: &TransformSpec) -> (TransformErrorKind, String) {
    let name = match &spec.def.engine {
        crate::doc::TransformEngine::Builtin { name } => name.clone(),
        _ => unreachable!(),
    };
    match prepare(&name, spec) {
        Ok(_) => (TransformErrorKind::Runtime, "prepared".to_owned()),
        Err(error) => (error.kind, error.message),
    }
}

/// A named JSON input.
fn input(port: &str, value: Value) -> Named {
    Named {
        port: port.to_owned(),
        payload: Payload::json(&value),
    }
}

/// Run a value call.
fn run(
    transform: &mut Box<dyn Transform>,
    inputs: Vec<Named>,
) -> Result<Vec<Named>, TransformError> {
    transform.run(TransformCall::Value(inputs), &CancelToken::new())
}

/// Run a lines call.
fn run_lines(
    transform: &mut Box<dyn Transform>,
    lines: &[&str],
) -> Result<Vec<Named>, TransformError> {
    let call = TransformCall::Lines {
        port: "lines".to_owned(),
        lines: lines.iter().map(|l| (*l).to_owned()).collect(),
    };
    transform.run(call, &CancelToken::new())
}

/// The outputs as (port, mime, text).
fn shown(outputs: &[Named]) -> Vec<(String, String, String)> {
    outputs
        .iter()
        .map(|o| {
            (
                o.port.clone(),
                o.payload.mime.to_string(),
                o.payload.as_text().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn every_builtin_is_listed_with_its_ports() {
    assert_eq!(
        names(),
        [
            "pick",
            "template",
            "lines",
            "latest",
            "debounce",
            "merge",
            "csv",
            "to-series",
            "mermaid-to-graph",
            "to-open",
            "selection"
        ]
    );
    for builtin in BUILTINS {
        assert_eq!(builtin.input_decls().len(), builtin.inputs.len());
        assert_eq!(builtin.output_decls().len(), builtin.outputs.len());
        assert!(!builtin.summary.is_empty() && !builtin.config.is_empty());
    }
    assert!(get("merge").unwrap().input_decls()["a"].optional);
    assert_eq!(
        get("lines").unwrap().input_decls()["lines"].mode,
        PortMode::Stream
    );
    assert!(get("nope").is_none());
}

#[test]
fn preparing_checks_ports_and_config() {
    let interface = TransformErrorKind::Interface;
    let unknown = TransformSpec {
        def: Def {
            engine: crate::doc::TransformEngine::Builtin {
                name: "nope".to_owned(),
            },
            ..spec("pick", json!({"pointer": "/a"})).def
        },
        ..spec("pick", Value::Null)
    };
    let cases: Vec<(TransformSpec, TransformErrorKind, &str)> = vec![
        (unknown, interface, "there is no builtin transform \"nope\""),
        (
            spec("pick", json!(3)),
            interface,
            "pick's config is an object, not a number 3",
        ),
        (
            spec("pick", Value::Null),
            interface,
            "pick needs config.pointer",
        ),
        (
            spec("pick", json!({"pointer": "a"})),
            interface,
            "pick needs config.pointer",
        ),
        (
            ported(
                spec("pick", json!({"pointer": "/a"})),
                &[("a", "application/json"), ("b", "application/json")],
                &[("out", "application/json")],
            ),
            interface,
            "pick takes exactly one input port",
        ),
        (
            ported(
                spec("pick", json!({"pointer": "/a"})),
                &[("in", "application/json")],
                &[],
            ),
            interface,
            "pick has exactly one output port",
        ),
        (
            ported(
                spec("template", json!({"template": "x"})),
                &[],
                &[("out", "text/plain")],
            ),
            interface,
            "template needs at least one input port",
        ),
        (
            spec("template", json!({})),
            interface,
            "template needs config.template",
        ),
        (
            spec("template", json!({"template": "{{#a}}"})),
            TransformErrorKind::Syntax,
            "{{#a}} is never closed",
        ),
        (
            spec("lines", json!({"max": 0})),
            interface,
            "lines' config.max",
        ),
        (
            spec("lines", json!({"max": "9"})),
            interface,
            "lines' config.max",
        ),
        (
            ported(spec("latest", Value::Null), &[], &[("out", "text/plain")]),
            interface,
            "latest takes exactly one input port",
        ),
        (
            spec("debounce", json!({"ms": -1})),
            interface,
            "debounce's config.ms",
        ),
        (
            ported(
                spec("merge", Value::Null),
                &[],
                &[("out", "application/json")],
            ),
            interface,
            "merge needs at least one input port",
        ),
        (
            ported(spec("csv", Value::Null), &[("in", "text/csv")], &[]),
            interface,
            "csv's outputs are table and json",
        ),
        (
            ported(
                spec("csv", Value::Null),
                &[("in", "text/csv")],
                &[("rows", "application/json")],
            ),
            interface,
            "csv's outputs are table and json",
        ),
        (
            spec("csv", json!({"delimiter": ";;"})),
            interface,
            "csv's config.delimiter is one character",
        ),
        (
            spec("to-series", json!({"label": 1})),
            interface,
            "to-series' config.label",
        ),
        (
            spec("to-series", json!({"series": "a"})),
            interface,
            "to-series' config.series",
        ),
        (
            spec("to-series", json!({"series": [1]})),
            interface,
            "to-series' config.series",
        ),
    ];
    for (spec, kind, message) in cases {
        let (got_kind, got) = refused(&spec);
        assert_eq!(got_kind, kind, "{got}");
        assert!(got.contains(message), "{got} lacks {message}");
    }
    assert_eq!(debounce_ms(&spec("debounce", Value::Null)), Ok(300));
    assert_eq!(debounce_ms(&spec("debounce", json!({"ms": 50}))), Ok(50));
}

#[test]
fn pick_reads_a_pointer() {
    let mut pick = prepare("pick", &spec("pick", json!({"pointer": "/a/0"}))).unwrap();
    let out = run(&mut pick, vec![input("in", json!({"a": [{"b": 1}]}))]).unwrap();
    assert_eq!(
        shown(&out),
        [("out".into(), "application/json".into(), "{\"b\":1}".into())]
    );
    let err = run(&mut pick, vec![input("in", json!({}))]).unwrap_err();
    assert_eq!(err.message, "there is nothing at \"/a/0\" in the input");
    assert_eq!(
        run(&mut pick, vec![]).unwrap_err().message,
        "it was run with no input"
    );
    let lines = run_lines(&mut pick, &["x"]).unwrap_err();
    assert_eq!(lines.kind, TransformErrorKind::Interface);

    let text_out = ported(
        spec("pick", json!({"pointer": "/name", "default": 7})),
        &[("in", "text/plain")],
        &[("out", "text/plain")],
    );
    let mut text = prepare("pick", &text_out).unwrap();
    let string = run(&mut text, vec![input("in", json!({"name": "web"}))]).unwrap();
    assert_eq!(shown(&string)[0].2, "web");
    let number = run(&mut text, vec![input("in", json!({}))]).unwrap();
    assert_eq!(shown(&number)[0].2, "7");
    let plain = Named {
        port: "in".to_owned(),
        payload: Payload::text("not json"),
    };
    let whole = prepare(
        "pick",
        &ported(
            spec("pick", json!({"pointer": ""})),
            &[("in", "text/plain")],
            &[("out", "text/plain")],
        ),
    )
    .unwrap();
    let mut whole = whole;
    assert_eq!(
        shown(&run(&mut whole, vec![plain]).unwrap())[0].2,
        "not json"
    );
    let binary = Named {
        port: "in".to_owned(),
        payload: Payload::new(Mime::text_plain(), Arc::from(&[0xff_u8][..])),
    };
    assert!(
        run(&mut whole, vec![binary])
            .unwrap_err()
            .message
            .starts_with("in: ")
    );
    let broken = Named {
        port: "in".to_owned(),
        payload: Payload::new(Mime::json(), Arc::from(&b"{"[..])),
    };
    assert!(
        run(&mut whole, vec![broken])
            .unwrap_err()
            .message
            .starts_with("in: ")
    );
}

#[test]
fn template_renders_its_inputs() {
    let one = spec(
        "template",
        json!({"template": "# {{title}}\n{{#items}}- {{name}}\n{{/items}}"}),
    );
    let mut render = prepare("template", &one).unwrap();
    let out = run(
        &mut render,
        vec![input(
            "in",
            json!({"title": "T", "items": [{"name": "a"}, {"name": "b"}]}),
        )],
    )
    .unwrap();
    assert_eq!(
        shown(&out),
        [(
            "out".into(),
            "text/markdown".into(),
            "# T\n- a\n- b\n".into()
        )]
    );
    let two = ported(
        spec("template", json!({"template": "{{a}}+{{b}}"})),
        &[("a", "application/json"), ("b", "application/json")],
        &[("out", "text/plain")],
    );
    let mut render = prepare("template", &two).unwrap();
    let out = run(
        &mut render,
        vec![input("a", json!(1)), input("b", json!("x"))],
    )
    .unwrap();
    assert_eq!(shown(&out)[0].2, "1+x");
    let broken = Named {
        port: "a".to_owned(),
        payload: Payload::new(Mime::json(), Arc::from(&b"{"[..])),
    };
    assert!(run(&mut render, vec![broken]).is_err());
    assert!(run_lines(&mut render, &[]).is_err());
}

#[test]
fn lines_keeps_the_last_lines() {
    let mut keep = prepare("lines", &spec("lines", json!({"max": 2}))).unwrap();
    let out = run_lines(&mut keep, &["a", "b", "c"]).unwrap();
    assert_eq!(shown(&out)[0].2, "[\"b\",\"c\"]");
    let text = ported(
        spec("lines", Value::Null),
        &[("lines", "text/plain")],
        &[("out", "text/plain")],
    );
    let mut keep = prepare("lines", &text).unwrap();
    run_lines(&mut keep, &["a"]).unwrap();
    assert_eq!(shown(&run_lines(&mut keep, &["b"]).unwrap())[0].2, "a\nb");
    assert!(run(&mut keep, vec![]).is_err());
}

#[test]
fn latest_takes_the_last_line() {
    let mut latest = prepare("latest", &spec("latest", Value::Null)).unwrap();
    assert_eq!(
        shown(&run_lines(&mut latest, &["a", "b", "  "]).unwrap())[0].2,
        "b"
    );
    assert!(run_lines(&mut latest, &["", " "]).unwrap().is_empty());
    let json = ported(
        spec("latest", Value::Null),
        &[("lines", "text/plain")],
        &[("out", "application/vnd.pipeui.progress+json")],
    );
    let mut latest = prepare("latest", &json).unwrap();
    let out = run_lines(&mut latest, &["{\"value\": 0.5}", "not json"]).unwrap();
    assert_eq!(
        shown(&out),
        [(
            "out".into(),
            "application/vnd.pipeui.progress+json".into(),
            "{\"value\":0.5}".into()
        )]
    );
}

#[test]
fn debounce_and_merge_pass_on_what_changed() {
    let mut debounce = prepare("debounce", &spec("debounce", json!({"ms": 10}))).unwrap();
    let status = Payload::json_as(
        Mime::parse(crate::wellknown::STATUS).unwrap(),
        &json!({"level": "ok", "text": "x"}),
    );
    let out = run(
        &mut debounce,
        vec![Named {
            port: "in".into(),
            payload: status.clone(),
        }],
    )
    .unwrap();
    assert_eq!(out[0].payload, status, "passed through untouched");
    assert!(
        run(
            &mut debounce,
            vec![Named {
                port: "in".into(),
                payload: status
            }]
        )
        .unwrap()
        .is_empty()
    );

    let mut merge = prepare("merge", &spec("merge", Value::Null)).unwrap();
    let first = run(&mut merge, vec![input("a", json!(1)), input("b", json!(2))]).unwrap();
    assert_eq!(first[0].payload, Payload::json(&json!(1)));
    let second = run(&mut merge, vec![input("a", json!(1)), input("b", json!(3))]).unwrap();
    assert_eq!(second[0].payload, Payload::json(&json!(3)));
    assert_eq!(second[0].port, "out");
}

#[test]
fn csv_parses_into_a_table_and_objects() {
    let mut csv = prepare("csv", &spec("csv", Value::Null)).unwrap();
    let text = Named {
        port: "in".into(),
        payload: Payload::new(
            Mime::parse("text/csv").unwrap(),
            Arc::from(&b"name,n\r\n\"a, b\",1\n\"say \"\"hi\"\"\",2\n"[..]),
        ),
    };
    let out = run(&mut csv, vec![text]).unwrap();
    let table: Value = out[1].payload.as_json().unwrap();
    assert_eq!(
        (out[0].port.as_str(), out[1].port.as_str()),
        ("json", "table")
    );
    assert_eq!(table["columns"], json!([{"key": "name"}, {"key": "n"}]));
    assert_eq!(table["rows"][1], json!({"name": "say \"hi\"", "n": "2"}));
    assert_eq!(
        out[0].payload.as_json().unwrap()[0],
        json!({"name": "a, b", "n": "1"})
    );

    let semi = ported(
        spec("csv", json!({"delimiter": ";"})),
        &[("in", "text/csv")],
        &[("json", "application/json")],
    );
    let mut csv = prepare("csv", &semi).unwrap();
    let short = Named {
        port: "in".into(),
        payload: Payload::text("a;b\n1"),
    };
    assert_eq!(
        out_json(&run(&mut csv, vec![short]).unwrap()),
        json!([{"a": "1", "b": ""}])
    );
    let empty = Named {
        port: "in".into(),
        payload: Payload::text(""),
    };
    assert_eq!(out_json(&run(&mut csv, vec![empty]).unwrap()), json!([]));
    let number = input("in", json!(5));
    assert_eq!(out_json(&run(&mut csv, vec![number]).unwrap()), json!([]));
    let unclosed = Named {
        port: "in".into(),
        payload: Payload::text("a\n\"b\nc"),
    };
    assert_eq!(
        run(&mut csv, vec![unclosed]).unwrap_err().message,
        "the CSV has a quoted field that never closes (from line 2)"
    );
}

/// The first output as JSON.
fn out_json(outputs: &[Named]) -> Value {
    outputs[0].payload.as_json().unwrap()
}

#[test]
fn csv_reader_edge_cases() {
    assert_eq!(csv::parse("a\rb", b',').unwrap(), [["a\rb"]]);
    assert_eq!(csv::parse("a,\n", b',').unwrap(), [["a", ""]]);
    assert_eq!(csv::parse("\"x\ny\"", b',').unwrap(), [["x\ny"]]);
    assert_eq!(csv::parse("ab\"c", b',').unwrap(), [["ab\"c"]]);
    assert!(csv::parse("", b',').unwrap().is_empty());
}

#[test]
fn to_series_plots_numeric_fields() {
    let configured = spec("to-series", json!({"label": "run", "series": ["passed"]}));
    let mut series = prepare("to-series", &configured).unwrap();
    let out = run(
        &mut series,
        vec![input(
            "in",
            json!([{"run": "a", "passed": 1}, {"passed": "x"}]),
        )],
    )
    .unwrap();
    assert_eq!(
        out_json(&out),
        json!({"labels": ["a", 2], "series": [{"name": "passed", "values": [1, null]}]})
    );
    assert_eq!(out[0].payload.mime.to_string(), crate::wellknown::SERIES);

    let auto = spec("to-series", json!({"label": "run"}));
    let mut series = prepare("to-series", &auto).unwrap();
    let out = run(
        &mut series,
        vec![input(
            "in",
            json!([{"run": 1, "a": 1, "s": "x"}, {"b": 2, "a": 3}, 7]),
        )],
    )
    .unwrap();
    assert_eq!(
        out_json(&out),
        json!({"labels": [1, 2, 3], "series": [
            {"name": "a", "values": [1, 3, null]},
            {"name": "b", "values": [null, 2, null]}
        ]})
    );
    let err = run(&mut series, vec![input("in", json!({}))]).unwrap_err();
    assert_eq!(
        err.message,
        "to-series needs an array of objects, not an object {}"
    );
    // The csv builtin's cells are text: those that read as numbers plot.
    let csv = json!([
        {"run": "a", "sales": " 12.5", "flag": true},
        {"run": "b", "sales": "NaN"}
    ]);
    let out = run(&mut series, vec![input("in", csv)]).unwrap();
    assert_eq!(
        out_json(&out),
        json!({"labels": ["a", "b"], "series": [{"name": "sales", "values": [12.5, null]}]})
    );
}

/// Render `template` over `root`.
fn render(template: &str, root: Value) -> String {
    Template::parse(template).unwrap().render(&root)
}

#[test]
fn the_template_language() {
    let root = json!({
        "name": "web", "n": 2, "ok": true, "none": null, "empty": [], "blank": "",
        "list": [{"x": 1}, {"x": 2}], "obj": {"deep": {"v": "d"}}, "nums": [10, 20]
    });
    let cases = [
        ("Hi {{name}}!", "Hi web!"),
        ("{{ n }} {{ok}} {{none}} {{missing}}", "2 true  "),
        ("{{obj}}", "{\"deep\":{\"v\":\"d\"}}"),
        ("{{obj.deep.v}} {{nums.1}} {{nums.x}} {{name.x}}", "d 20  "),
        ("{{#list}}[{{x}}]{{/list}}", "[1][2]"),
        ("{{#obj}}{{deep.v}}{{/obj}}", "d"),
        (
            "{{#ok}}yes{{/ok}}{{#none}}no{{/none}}{{#empty}}no{{/empty}}{{#blank}}no{{/blank}}{{#missing}}no{{/missing}}",
            "yes",
        ),
        ("{{^empty}}none{{/empty}}{{^ok}}no{{/ok}}", "none"),
        ("{{#nums}}{{.}},{{/nums}}", "10,20,"),
        ("{{#list}}{{name}}{{/list}}", "webweb"),
        ("a{{! a comment }}b", "ab"),
        ("{{#n}}{{.}}{{/n}}", "2"),
    ];
    for (template, want) in cases {
        assert_eq!(render(template, root.clone()), want, "{template}");
    }
    for (template, error) in [
        ("{{name", "the template has a \"{{\" with no \"}}\""),
        ("{{ }}", "the template has an empty {{ }} tag"),
        ("{{#}}", "the template has an empty {{ }} tag"),
        ("{{/a}}", "{{/a}} closes no open {{#a}}"),
        ("{{#a}}{{/b}}", "{{/b}} closes no open {{#b}}"),
        ("{{^a}}", "{{#a}} is never closed with {{/a}}"),
    ] {
        assert_eq!(Template::parse(template).unwrap_err(), error, "{template}");
    }
}

#[test]
fn every_builtin_checks_its_port_counts_and_call_kind() {
    let two_in = [("a", "application/json"), ("b", "application/json")];
    let one_in = [("in", "application/json")];
    let two_out = [("a", "application/json"), ("b", "application/json")];
    let one_out = [("out", "application/json")];
    let configs = [
        ("template", json!({"template": "x"})),
        ("lines", Value::Null),
        ("latest", Value::Null),
        ("debounce", Value::Null),
        ("merge", Value::Null),
        ("to-series", Value::Null),
        ("mermaid-to-graph", Value::Null),
        ("to-open", Value::Null),
    ];
    for (name, config) in configs {
        let (kind, message) = refused(&ported(spec(name, config.clone()), &one_in, &two_out));
        assert_eq!(kind, TransformErrorKind::Interface, "{name}");
        assert!(
            message.contains("has exactly one output port"),
            "{name}: {message}"
        );
        if !["template", "merge"].contains(&name) {
            let (_, message) = refused(&ported(spec(name, config), &two_in, &one_out));
            assert!(
                message.contains("takes exactly one input port"),
                "{name}: {message}"
            );
        }
    }
    let (_, message) = refused(&ported(
        spec("csv", Value::Null),
        &two_in,
        &[("json", "application/json")],
    ));
    assert!(message.contains("takes exactly one input port"));
    let (_, message) = refused(&ported(spec("to-series", Value::Null), &two_in, &one_out));
    assert!(message.contains("takes exactly one input port"));

    let lines_call = |t: &mut Box<dyn Transform>| run_lines(t, &["x"]).unwrap_err().kind;
    let value_call = |t: &mut Box<dyn Transform>| run(t, vec![]).unwrap_err().kind;
    let mut latest = prepare("latest", &spec("latest", Value::Null)).unwrap();
    assert_eq!(value_call(&mut latest), TransformErrorKind::Interface);
    let mut merge = prepare("merge", &spec("merge", Value::Null)).unwrap();
    assert_eq!(lines_call(&mut merge), TransformErrorKind::Interface);
    let mut csv = prepare("csv", &spec("csv", Value::Null)).unwrap();
    assert_eq!(lines_call(&mut csv), TransformErrorKind::Interface);
    let mut series = prepare("to-series", &spec("to-series", Value::Null)).unwrap();
    assert_eq!(lines_call(&mut series), TransformErrorKind::Interface);
    let mut graph = prepare("mermaid-to-graph", &spec("mermaid-to-graph", Value::Null)).unwrap();
    assert_eq!(lines_call(&mut graph), TransformErrorKind::Interface);
    let mut open = prepare("to-open", &spec("to-open", Value::Null)).unwrap();
    assert_eq!(lines_call(&mut open), TransformErrorKind::Interface);
}

#[test]
fn to_open_turns_json_naming_a_file_into_an_open_request() {
    let builtin = get("to-open").unwrap();
    assert_eq!(
        builtin.outputs,
        [("out", "application/vnd.pipeui.open+json")]
    );
    let mut open = prepare("to-open", &spec("to-open", Value::Null)).unwrap();
    let mut read = |value: Value| {
        let out = run(&mut open, vec![input("in", value)]);
        out.map(|out| {
            assert_eq!(
                out[0].payload.mime.to_string(),
                "application/vnd.pipeui.open+json"
            );
            out_json(&out)
        })
    };
    assert_eq!(
        read(json!({"path": "notes/a.md", "line": 3, "size": 9})).unwrap(),
        json!({"target": "file", "path": "notes/a.md", "line": 3})
    );
    assert_eq!(
        read(json!({"href": "notes/a.md#L4C2"})).unwrap(),
        json!({"target": "file", "path": "notes/a.md", "line": 4, "column": 2})
    );
    assert_eq!(
        read(json!("media/cover.png")).unwrap(),
        json!({"target": "file", "path": "media/cover.png"})
    );
    let request = json!({"target": "panel", "id": "reading"});
    assert_eq!(read(request.clone()).unwrap(), request);
    let error = read(json!({"title": "Dune"})).unwrap_err();
    assert_eq!(
        (error.kind, error.message.as_str()),
        (
            TransformErrorKind::Runtime,
            "to-open needs a path, an href or a target to open, not an object {\"title\":\"Dune\"}"
        )
    );
}

#[test]
fn mermaid_to_graph_reads_mermaid_or_plain_text_as_a_graph() {
    let builtin = get("mermaid-to-graph").unwrap();
    assert_eq!(builtin.inputs[0].1, "text/vnd.mermaid");
    assert_eq!(
        builtin.outputs,
        [("out", "application/vnd.pipeui.graph+json")]
    );
    let mut graph = prepare("mermaid-to-graph", &spec("mermaid-to-graph", Value::Null)).unwrap();
    let source = "flowchart LR\n  a[A] -->|uses| b[(B)]\n  click b \"src/b.rs\"";
    let mermaid = Named {
        port: "in".into(),
        payload: Payload::new(
            Mime::parse("text/vnd.mermaid").unwrap(),
            Arc::from(source.as_bytes()),
        ),
    };
    let out = run(&mut graph, vec![mermaid]).unwrap();
    assert_eq!(out[0].port, "out");
    assert_eq!(
        out[0].payload.mime.to_string(),
        "application/vnd.pipeui.graph+json"
    );
    assert_eq!(
        out_json(&out),
        json!({
            "direction": "LR",
            "nodes": [
                {"id": "a", "label": "A"},
                {"id": "b", "label": "B", "shape": "cylinder",
                 "open": {"target": "file", "path": "src/b.rs"}}
            ],
            "edges": [{"id": "a->b#1", "from": "a", "to": "b", "label": "uses"}]
        })
    );

    // Declared as text/plain, plain text reads the same way.
    let plain = ported(
        spec("mermaid-to-graph", Value::Null),
        &[("in", "text/plain")],
        &[("out", "application/vnd.pipeui.graph+json")],
    );
    let mut graph = prepare("mermaid-to-graph", &plain).unwrap();
    let text = Named {
        port: "in".into(),
        payload: Payload::text("graph TD\n  x --> y"),
    };
    assert_eq!(
        out_json(&run(&mut graph, vec![text]).unwrap())["edges"][0]["id"],
        "x->y#1"
    );
    let broken = Named {
        port: "in".into(),
        payload: Payload::text("sequenceDiagram"),
    };
    let error = run(&mut graph, vec![broken]).unwrap_err();
    assert_eq!(error.kind, TransformErrorKind::Runtime);
    assert!(
        error
            .message
            .starts_with("the Mermaid doesn't read: line 1, column 1: "),
        "{}",
        error.message
    );
    let error = run(&mut graph, vec![input("in", json!({"a": 1}))]).unwrap_err();
    assert_eq!(
        (error.kind, error.message.as_str()),
        (
            TransformErrorKind::Runtime,
            "mermaid-to-graph needs Mermaid text, not an object {\"a\":1}"
        )
    );
}

/// Records keyed `keys`: `b` with its sprite made, `c` with its sprite's
/// file gone.
fn records(keys: &[&str]) -> Value {
    let items: Vec<Value> = keys
        .iter()
        .map(|key| {
            let id = key.split_once('/').map_or(*key, |(_, id)| id);
            let parts = match id {
                "b" => json!([{"path": "art/b.png", "slot": "sprite", "status": "present"}]),
                "c" => json!([{"path": "art/c.png", "slot": "sprite", "status": "missing"}]),
                _ => json!([]),
            };
            let fields = json!({"name": id.to_uppercase(), "role": id});
            json!({"key": key, "id": id, "fields": fields, "parts": parts})
        })
        .collect();
    json!({"kind": "hero", "items": items})
}

/// A table's pick of the row keyed `key`, its `seq`th pick.
fn pick_row(key: &str, seq: u64) -> Named {
    Named {
        port: "select".to_owned(),
        payload: Payload::json_as(
            Mime::parse(EVENT).unwrap(),
            &json!({"type": "select", "hit": {"key": key, "seq": seq}}),
        ),
    }
}

/// The outputs by port, as JSON.
fn by_port(outputs: &[Named]) -> BTreeMap<String, Value> {
    outputs
        .iter()
        .map(|o| (o.port.clone(), o.payload.as_json().unwrap()))
        .collect()
}

#[test]
fn selection_keeps_the_open_record_by_key() {
    let mut selection = prepare("selection", &spec("selection", Value::Null)).unwrap();
    // Nothing picked: the first record opens, its subject out first.
    let two = || input("items", records(&["hero/a", "hero/b"]));
    let out = run(&mut selection, vec![two()]).unwrap();
    assert_eq!(out[0].port, "subject");
    assert_eq!(out[0].payload.mime.to_string(), SUBJECT);
    let said = by_port(&out);
    assert_eq!(said["subject"]["key"], "hero/a");
    assert_eq!(said["subject"]["item"]["id"], "a");
    assert_eq!(said["key"], "hero/a");
    assert_eq!(said["fields"], json!({"name": "A", "role": "a"}));
    assert_eq!(said["target"], json!({"key": "hero/a", "slot": null}));
    assert_eq!(said["part"], json!({"path": ""}));
    assert_eq!(
        said["rows"],
        json!({"columns": [{"key": "name", "label": "Name"}], "rows": [
            {"$key": "hero/a", "$selected": true, "name": "A"},
            {"$key": "hero/b", "name": "B"}
        ]})
    );
    assert_eq!(said["options"][1], json!({"value": "hero/b", "label": "B"}));
    // A row picked by key opens it.
    let said = by_port(&run(&mut selection, vec![two(), pick_row("hero/b", 1)]).unwrap());
    assert_eq!(said["key"], "hero/b");
    assert_eq!(said["part"]["path"], "art/b.png");
    // The list reorders: the pick follows its record, and the old pick is
    // never taken again.
    let items = input("items", records(&["hero/c", "hero/b", "hero/a"]));
    let said = by_port(&run(&mut selection, vec![items, pick_row("hero/b", 1)]).unwrap());
    assert_eq!(said["key"], "hero/b");
    assert_eq!(said["rows"]["rows"][1]["$selected"], true);
    // Its record goes: the pick is dropped, and the first opens.
    let items = input("items", records(&["hero/c", "hero/a"]));
    let said = by_port(&run(&mut selection, vec![items, pick_row("hero/b", 1)]).unwrap());
    assert_eq!(said["key"], "hero/c");
    assert_eq!(
        said["part"],
        json!({"path": ""}),
        "a missing file is not made"
    );
}

#[test]
fn selection_takes_keys_and_never_an_index() {
    let config = json!({"first": false, "slot": "sprite", "label": "role", "columns": [
        {"key": "name", "label": "Name"},
        {"key": "id"},
        {"key": "sprite", "label": "Sprite", "slot": "sprite"}
    ]});
    let mut selection = prepare("selection", &spec("selection", config)).unwrap();
    let list = || input("items", records(&["hero/a", "hero/b", "hero/c"]));
    let said = by_port(&run(&mut selection, vec![list()]).unwrap());
    assert_eq!(
        said["subject"],
        json!({"key": null, "item": null, "keys": ["hero/a", "hero/b", "hero/c"]})
    );
    assert_eq!(said["item"], Value::Null);
    assert_eq!(said["target"], Value::Null);
    assert_eq!(
        said["rows"]["rows"][1],
        json!({"$key": "hero/b", "name": "B", "id": "b", "sprite": "made"})
    );
    assert_eq!(said["rows"]["rows"][0]["sprite"], "not made yet");
    assert_eq!(said["rows"]["rows"][2]["sprite"], "missing");
    assert_eq!(said["options"][0]["label"], "a");
    // An index names nothing.
    let row = Named {
        port: "select".to_owned(),
        payload: Payload::json(&json!({"type": "select", "hit": {"row": 1}})),
    };
    let said = by_port(&run(&mut selection, vec![list(), row]).unwrap());
    assert_eq!(said["key"], Value::Null);
    // A key opens its record; a record, or null for none, works too.
    let keyed = |key: Value| input("key", key);
    let said = by_port(&run(&mut selection, vec![list(), keyed(json!("hero/c"))]).unwrap());
    assert_eq!(said["target"], json!({"key": "hero/c", "slot": "sprite"}));
    let said = by_port(
        &run(
            &mut selection,
            vec![list(), keyed(json!({"key": "hero/a"}))],
        )
        .unwrap(),
    );
    assert_eq!(said["key"], "hero/a");
    let said = by_port(&run(&mut selection, vec![list(), keyed(json!(null))]).unwrap());
    assert_eq!(said["key"], Value::Null);
    // The same row picked again after a key moved the pick is a new pick.
    run(&mut selection, vec![list(), pick_row("hero/b", 1)]).unwrap();
    let moved = vec![list(), pick_row("hero/b", 1), keyed(json!("hero/c"))];
    assert_eq!(
        by_port(&run(&mut selection, moved).unwrap())["key"],
        "hero/c"
    );
    let again = vec![list(), pick_row("hero/b", 2), keyed(json!("hero/c"))];
    assert_eq!(
        by_port(&run(&mut selection, again).unwrap())["key"],
        "hero/b"
    );
}

/// An animated slot holds its JSON index, its key frame and its sheet:
/// a preview of it is the key frame, never the index (the live run's Art
/// Review said "The image format could not be determined").
#[test]
fn selection_s_part_is_the_picture_of_an_animated_slot() {
    let part = |path: &str, mime: &str| json!({"path": path, "mime": mime, "slot": "sprite"});
    let hero = |parts: Value| {
        input(
            "items",
            json!([{"key": "hero/a", "fields": {}, "parts": parts}]),
        )
    };
    let config = json!({"slot": "sprite", "columns": [{"key": "sprite", "slot": "sprite"}]});
    let mut selection = prepare("selection", &spec("selection", config)).unwrap();
    let animated = json!([
        {"path": "art/a.ogg", "mime": "audio/ogg", "slot": "voice"},
        part("art/a-sprite.json", "application/json"),
        part("art/a-sprite-key.png", "image/png"),
        part("art/a-sprite.png", "image/png")
    ]);
    let said = by_port(&run(&mut selection, vec![hero(animated)]).unwrap());
    assert_eq!(said["part"]["path"], "art/a-sprite-key.png");
    assert_eq!(said["rows"]["rows"][0]["sprite"], "made");
    // A column that lists the part as a field shows it made too, and a
    // field of that name, or no part, is never taken for one.
    let config = json!({"columns": [{"key": "sprite"}, {"key": "voice"}, {"key": "gone"}]});
    let mut listed = prepare("selection", &spec("selection", config)).unwrap();
    let parts = json!([part("art/a-sprite.png", "image/png"), {"path": "v.ogg", "slot": "voice"}]);
    let record = json!([{"key": "hero/a", "fields": {"voice": "low"}, "parts": parts}]);
    let said = by_port(&run(&mut listed, vec![input("items", record)]).unwrap());
    assert_eq!(
        said["rows"]["rows"][0],
        json!({"$key": "hero/a", "$selected": true, "sprite": "made", "voice": "low", "gone": null})
    );
    // With no key frame, the sheet; with no picture, its first file.
    let sheet = json!([
        part("art/a-sprite.json", "application/json"),
        part("art/a-sprite.png", "image/png")
    ]);
    let said = by_port(&run(&mut selection, vec![hero(sheet)]).unwrap());
    assert_eq!(said["part"]["path"], "art/a-sprite.png");
    let index = json!([part("art/a-sprite.json", "application/json")]);
    let said = by_port(&run(&mut selection, vec![hero(index)]).unwrap());
    assert_eq!(said["part"]["path"], "art/a-sprite.json");
    // With no slot, the record's first picture, sound or clip.
    let mut selection = prepare("selection", &spec("selection", Value::Null)).unwrap();
    let mixed = json!([
        part("art/a.json", "application/json"),
        part("art/a.png", "image/png")
    ]);
    let said = by_port(&run(&mut selection, vec![hero(mixed)]).unwrap());
    assert_eq!(said["part"]["path"], "art/a.png");
}

#[test]
fn selection_waits_for_a_record_just_made() {
    let mut selection = prepare("selection", &spec("selection", Value::Null)).unwrap();
    let two = || input("items", records(&["hero/a", "hero/b"]));
    let keyed = |key: &str| input("key", json!(key));
    let said = by_port(&run(&mut selection, vec![two(), keyed("hero/new")]).unwrap());
    assert_eq!(said["key"], "hero/a", "the first, while it waits");
    let picked = vec![two(), keyed("hero/new"), pick_row("hero/b", 1)];
    assert_eq!(
        by_port(&run(&mut selection, picked).unwrap())["key"],
        "hero/b"
    );
    run(&mut selection, vec![two(), keyed("hero/later")]).unwrap();
    let three = input("items", records(&["hero/a", "hero/b", "hero/later"]));
    let said = by_port(&run(&mut selection, vec![three, keyed("hero/later")]).unwrap());
    assert_eq!(said["key"], "hero/later");
    // A key the list's next change still lacks is given up.
    run(&mut selection, vec![two(), keyed("hero/gone")]).unwrap();
    let other = input("items", records(&["hero/b"]));
    let said = by_port(&run(&mut selection, vec![other, keyed("hero/gone")]).unwrap());
    assert_eq!(said["key"], "hero/b");
    let said = by_port(&run(&mut selection, vec![two(), keyed("hero/gone")]).unwrap());
    assert_eq!(said["key"], "hero/b");
}

#[test]
fn selection_checks_its_config_and_records() {
    for (config, why) in [
        (json!({"first": "yes"}), "config.first"),
        (json!({"slot": 3}), "config.slot"),
        (json!({"label": ""}), "config.label"),
        (json!({"columns": {}}), "config.columns"),
        (json!({"columns": [{"label": "x"}]}), "config.columns"),
        (json!({"columns": [{"key": "$key"}]}), "config.columns"),
    ] {
        let (kind, message) = refused(&spec("selection", config));
        assert_eq!(kind, TransformErrorKind::Interface);
        assert!(message.contains(why), "{message}");
    }
    let keyed = [("key", "application/json")];
    let (_, message) = refused(&ported(spec("selection", Value::Null), &keyed, &keyed));
    assert_eq!(message, "selection needs its items input");
    let mut selection = prepare("selection", &spec("selection", Value::Null)).unwrap();
    let error = run(&mut selection, vec![input("items", json!({"items": 3}))]).unwrap_err();
    assert!(
        error.message.contains("{\"items\": [...]}"),
        "{}",
        error.message
    );
    let unkeyed = input("items", json!([{"key": "a"}, {"name": "b"}]));
    let error = run(&mut selection, vec![unkeyed]).unwrap_err();
    assert_eq!(error.message, "selection's record 1 has no key");
    // A plain list keyed by id is fine; with no text a record is its id.
    let plain = input("items", json!([{"id": "x", "fields": {"n": 1}}]));
    let said = by_port(&run(&mut selection, vec![plain]).unwrap());
    assert_eq!(said["options"], json!([{"value": "x", "label": "x"}]));
    assert_eq!(said["fields"], json!({"n": 1}));
    let lines = run_lines(&mut selection, &["x"]).unwrap_err();
    assert_eq!(lines.kind, TransformErrorKind::Interface);
}

#[test]
fn selection_takes_what_arrived_last() {
    let mut selection = prepare("selection", &spec("selection", Value::Null)).unwrap();
    let list = || input("items", records(&["hero/a", "hero/b", "hero/c"]));
    // A key that arrived after a row pick wins (a record just made)...
    let keyed = vec![list(), pick_row("hero/b", 1), input("key", json!("hero/c"))];
    assert_eq!(
        by_port(&run(&mut selection, keyed).unwrap())["key"],
        "hero/c"
    );
    // ... and a row picked after a key wins.
    let picked = vec![list(), input("key", json!("hero/a")), pick_row("hero/b", 2)];
    assert_eq!(
        by_port(&run(&mut selection, picked).unwrap())["key"],
        "hero/b"
    );
}

#[test]
fn selection_shows_any_field_in_a_column_and_calls_a_bare_record_by_its_key() {
    let config = json!({"columns": [{"key": "hp", "label": "HP"}]});
    let mut selection = prepare("selection", &spec("selection", config)).unwrap();
    let records = json!([{"key": "hero/q", "fields": {"hp": 7}}, {"key": "hero/r"}]);
    let said = by_port(&run(&mut selection, vec![input("items", records)]).unwrap());
    assert_eq!(said["rows"]["rows"][0]["hp"], 7);
    assert_eq!(said["rows"]["rows"][1]["hp"], Value::Null);
    // Neither has text of its own or an id: each is called by its key.
    assert_eq!(said["options"][0]["label"], "hero/q");
    assert_eq!(said["options"][1]["label"], "hero/r");
}

#[test]
fn selection_refuses_an_input_that_does_not_read() {
    for port in ["items", "select", "key"] {
        let mut selection = prepare("selection", &spec("selection", Value::Null)).unwrap();
        let mime = Mime::parse("application/json").unwrap();
        let broken = Named {
            port: port.to_owned(),
            payload: Payload::new(mime, Arc::from(&b"{"[..])),
        };
        let error = run(&mut selection, vec![broken]).unwrap_err();
        assert_eq!(error.kind, TransformErrorKind::Runtime);
        assert!(error.message.starts_with(port), "{}", error.message);
    }
}
