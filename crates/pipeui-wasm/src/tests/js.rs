//! The bundled JS engine: value and lines mode, the JS API, diagnostics,
//! limits, and the sandbox.

use super::*;

fn json_payload(value: serde_json::Value) -> Payload {
    Payload::json(&value)
}

#[test]
fn a_value_transform_reads_inputs_and_sets_outputs() {
    let source = r#"
export function run(inputs, config) {
  const n = inputs.n.json.value;
  return {
    doubled: {json: {value: n * config.factor}},
    label: {text: `${inputs.name.text} (${inputs.name.mime})`},
    raw: {bytes: inputs.name.bytes.slice(0, 2)},
    bare: "plain",
    skipped: undefined,
  };
}"#;
    let def = json!({
        "in": {"n": "application/json", "name": "text/plain"},
        "out": {"doubled": "application/json", "label": "text/plain", "raw": "application/octet-stream", "bare": "text/plain", "skipped": "text/plain"},
        "config": {"factor": 3},
    });
    let mut node = prepare_js("value", source, def).unwrap();
    let call = value(&[
        ("n", json_payload(json!({"value": 7}))),
        ("name", Payload::text("ada")),
    ]);
    let outputs = node.run(call, &CancelToken::new()).unwrap();
    assert_eq!(
        texts(&outputs),
        vec![
            (
                "doubled".into(),
                "application/json".into(),
                r#"{"value":21}"#.into()
            ),
            (
                "label".into(),
                "text/plain".into(),
                "ada (text/plain)".into()
            ),
            ("raw".into(), "application/octet-stream".into(), "ad".into()),
            ("bare".into(), "text/plain".into(), "plain".into()),
        ]
    );
}

#[test]
fn output_shapes() {
    // A Uint8Array is bytes, a non-wrapper object JSON, `mime` overrides,
    // and bytes may be an ArrayBuffer or an array of numbers.
    let source = r#"
export function run() {
  return {
    a: new Uint8Array([104, 105]),
    b: {rows: [1, 2]},
    c: {json: [1], mime: "application/vnd.pipeui.table+json"},
    d: {bytes: new Uint8Array([111, 107]).buffer},
    e: {bytes: [111, 107]},
  };
}"#;
    let def = json!({"out": {
        "a": "application/octet-stream", "b": "application/json", "c": "application/json",
        "d": "application/octet-stream", "e": "application/octet-stream",
    }});
    let mut node = prepare_js("shapes", source, def).unwrap();
    let outputs = node.run(value(&[]), &CancelToken::new()).unwrap();
    assert_eq!(
        texts(&outputs),
        vec![
            ("a".into(), "application/octet-stream".into(), "hi".into()),
            (
                "b".into(),
                "application/json".into(),
                r#"{"rows":[1,2]}"#.into()
            ),
            (
                "c".into(),
                "application/vnd.pipeui.table+json".into(),
                "[1]".into()
            ),
            ("d".into(), "application/octet-stream".into(), "ok".into()),
            ("e".into(), "application/octet-stream".into(), "ok".into()),
        ]
    );
}

#[test]
fn bad_outputs_are_runtime_errors_with_a_location() {
    let source = "export function run() {\n  return {a: {bytes: 5}};\n}\n";
    let mut node = prepare_js("bad-bytes", source, out("text/plain")).unwrap();
    let err = node.run(value(&[]), &CancelToken::new()).unwrap_err();
    assert_eq!(err.kind, TransformErrorKind::Runtime);
    assert!(err.message.contains("bytes must be a Uint8Array"), "{err}");

    let source = "export function run() { return 5; }";
    let mut node = prepare_js("bad-return", source, out("text/plain")).unwrap();
    let err = node.run(value(&[]), &CancelToken::new()).unwrap_err();
    assert!(
        err.message.contains("returns an object of outputs"),
        "{err}"
    );

    let source = "export function run() { return {out: {json: undefined}}; }";
    let mut node = prepare_js("bad-json", source, out("application/json")).unwrap();
    let err = node.run(value(&[]), &CancelToken::new()).unwrap_err();
    assert!(err.message.contains("can't be written as JSON"), "{err}");

    // Text on a JSON port is checked by the host.
    let source = "export function run() { return {out: {text: 'not json'}}; }";
    let mut node = prepare_js("text-on-json", source, out("application/json")).unwrap();
    let err = node.run(value(&[]), &CancelToken::new()).unwrap_err();
    assert_eq!(err.kind, TransformErrorKind::Output);
}

#[test]
fn returning_nothing_sets_nothing() {
    let mut node = prepare_js("nothing", "export function run() {}", json!({})).unwrap();
    assert_eq!(node.run(value(&[]), &CancelToken::new()).unwrap(), vec![]);
}

#[test]
fn an_async_run_is_awaited_and_a_hung_one_fails() {
    let source = "export async function run(inputs) { const v = await Promise.resolve(2); return {out: {json: v}}; }";
    let mut node = prepare_js("async", source, out("application/json")).unwrap();
    let outputs = node.run(value(&[]), &CancelToken::new()).unwrap();
    assert_eq!(
        texts(&outputs),
        vec![("out".into(), "application/json".into(), "2".into())]
    );

    let source = "export function run() { return new Promise(() => {}); }";
    let mut node = prepare_js("hung", source, json!({})).unwrap();
    let err = node.run(value(&[]), &CancelToken::new()).unwrap_err();
    assert_eq!(
        err,
        error(
            TransformErrorKind::Runtime,
            "t.js's promise never settled (nothing else can run in a transform)"
        )
    );
}

#[test]
fn lines_mode_emits_and_keeps_state() {
    let source = r#"
export function onLines(lines, emit, state) {
  state.count = (state.count || 0) + lines.length;
  for (const line of lines) {
    if (line.includes("COMPLETE")) emit("done", {text: line});
  }
  emit("progress", {json: {count: state.count}});
}"#;
    let def = json!({
        "mode": "lines",
        "in": {"log": {"mime": "text/plain", "mode": "stream"}},
        "out": {"progress": "application/json", "done": "text/plain"},
    });
    let mut node = prepare_js("lines", source, def).unwrap();
    let batch = |lines: &[&str]| TransformCall::Lines {
        port: "log".to_string(),
        lines: lines.iter().map(|line| (*line).to_string()).collect(),
    };
    let first = node.run(batch(&["a", "b"]), &CancelToken::new()).unwrap();
    assert_eq!(
        texts(&first),
        vec![(
            "progress".into(),
            "application/json".into(),
            r#"{"count":2}"#.into()
        )]
    );
    let second = node
        .run(batch(&["stack CREATE_COMPLETE"]), &CancelToken::new())
        .unwrap();
    assert_eq!(
        texts(&second),
        vec![
            (
                "done".into(),
                "text/plain".into(),
                "stack CREATE_COMPLETE".into()
            ),
            (
                "progress".into(),
                "application/json".into(),
                r#"{"count":3}"#.into()
            ),
        ]
    );
    // A value call on a lines transform is refused.
    let err = node.run(value(&[]), &CancelToken::new()).unwrap_err();
    assert_eq!(
        err,
        error(
            TransformErrorKind::Interface,
            "t.js was prepared for lines mode but called in value mode"
        )
    );
}

#[test]
fn a_throw_in_on_lines_is_a_runtime_error() {
    let source = "export function onLines(lines) {\n  throw new Error(`bad line ${lines[0]}`);\n}";
    let def = json!({"mode": "lines", "in": {"log": {"mime": "text/plain", "mode": "stream"}}});
    let mut node = prepare_js("lines-throw", source, def).unwrap();
    let call = TransformCall::Lines {
        port: "log".to_string(),
        lines: vec!["x".to_string()],
    };
    let err = node.run(call, &CancelToken::new()).unwrap_err();
    assert_eq!(
        err,
        TransformError {
            kind: TransformErrorKind::Runtime,
            message: "Error: bad line x".to_string(),
            line: Some(2),
            // QuickJS points at the end of the thrown expression.
            column: Some(31),
        }
    );
}

#[test]
fn a_syntax_error_points_at_its_line_and_column() {
    let source = "export function run(inputs) {\n  return {a: };\n}\n";
    let err = prepare_js("syntax", source, json!({})).err().unwrap();
    assert_eq!(err.kind, TransformErrorKind::Syntax);
    assert_eq!((err.line, err.column), (Some(2), Some(14)), "{err}");
}

#[test]
fn a_missing_entry_point_is_an_interface_error() {
    let err = prepare_js("no-run", "export const x = 1;", json!({}))
        .err()
        .unwrap();
    assert_eq!(
        err,
        error(
            TransformErrorKind::Interface,
            "t.js exports no `run` function; value mode needs `export function run(inputs)`"
        )
    );
    let err = prepare_js(
        "no-on-lines",
        "export function run() {}",
        json!({"mode": "lines"}),
    )
    .err()
    .unwrap();
    assert_eq!(
        err,
        error(
            TransformErrorKind::Interface,
            "t.js exports no `onLines` function; lines mode needs `export function onLines(lines, emit, state)`"
        )
    );
}

#[test]
fn a_throw_is_a_runtime_error_at_its_line() {
    let source = "export function run() {\n  const x = 1;\n  throw new Error('boom');\n}\n";
    let mut node = prepare_js("throw", source, json!({})).unwrap();
    let err = node.run(value(&[]), &CancelToken::new()).unwrap_err();
    assert_eq!(err.kind, TransformErrorKind::Runtime);
    assert_eq!(err.line, Some(3), "{err}");
    assert!(err.message.contains("boom"), "{err}");

    // A thrown non-Error, and a throw while the module loads.
    let mut node = prepare_js(
        "throw-string",
        "export function run() { throw 'plain'; }",
        json!({}),
    )
    .unwrap();
    let err = node.run(value(&[]), &CancelToken::new()).unwrap_err();
    assert_eq!(err, error(TransformErrorKind::Runtime, "plain"));
    let err = prepare_js(
        "throw-top",
        "throw new TypeError('at load');\nexport function run() {}",
        json!({}),
    )
    .err()
    .unwrap();
    assert_eq!(err.kind, TransformErrorKind::Runtime);
    assert!(err.message.contains("at load"), "{err}");
}

#[test]
fn console_writes_to_the_log() {
    let source = r#"
console.log("loaded", {v: 1});
export function run() {
  console.debug("d");
  console.info("i", 2);
  console.warn("w");
  console.error(new Error("e"));
}"#;
    let mut node = prepare_js("console", source, json!({})).unwrap();
    node.run(value(&[]), &CancelToken::new()).unwrap();
    let lines = logs("console");
    assert_eq!(lines[0], (LogLevel::Info, r#"loaded {"v":1}"#.to_string()));
    assert_eq!(lines[1], (LogLevel::Debug, "d".to_string()));
    assert_eq!(lines[2], (LogLevel::Info, "i 2".to_string()));
    assert_eq!(lines[3], (LogLevel::Warn, "w".to_string()));
    assert_eq!(lines[4].0, LogLevel::Error);
    assert!(lines[4].1.starts_with("Error: e"), "{:?}", lines[4]);
}

#[test]
fn there_is_no_file_network_or_process_access() {
    let source = r#"
export function run() {
  return {out: {json: {
    fetch: typeof fetch, require: typeof require, process: typeof process,
    std: typeof std, os: typeof os, XMLHttpRequest: typeof XMLHttpRequest,
  }}};
}"#;
    let mut node = prepare_js("globals", source, out("application/json")).unwrap();
    let outputs = node.run(value(&[]), &CancelToken::new()).unwrap();
    let seen: serde_json::Value = serde_json::from_slice(&outputs[0].payload.data).unwrap();
    assert_eq!(
        seen,
        json!({"fetch": "undefined", "require": "undefined", "process": "undefined",
               "std": "undefined", "os": "undefined", "XMLHttpRequest": "undefined"})
    );
    // Modules can't be imported: QuickJS's `std` and `os`, or a file.
    for import in [
        "import * as std from 'std';",
        "import * as os from 'os';",
        "import x from './other.js';",
    ] {
        let source = format!("{import}\nexport function run() {{}}");
        let err = prepare_js("imports", &source, json!({})).err().unwrap();
        assert_ne!(err.kind, TransformErrorKind::Interface, "{import}: {err}");
    }
}

#[test]
fn an_endless_loop_times_out_and_the_next_call_recovers() {
    // `calls` counts calls on this instance; a `spin` input loops forever.
    let source = "let calls = 0;\nexport function run(inputs) { calls++; if (inputs.spin) { for (;;) {} } return {out: {json: calls}}; }";
    let def = merged(
        out("application/json"),
        json!({"limits": {"fuel": 10_000_000_000u64, "time_ms": 100}}),
    );
    let mut node = prepare_js("loop", source, def).unwrap();
    let outputs = node.run(value(&[]), &CancelToken::new()).unwrap();
    assert_eq!(
        texts(&outputs),
        vec![("out".into(), "application/json".into(), "1".into())]
    );
    let err = node
        .run(value(&[("spin", Payload::text("y"))]), &CancelToken::new())
        .unwrap_err();
    assert_eq!(
        err,
        error(
            TransformErrorKind::Timeout,
            "it ran past its time limit of 100 ms"
        )
    );
    // A fresh instance: the module ran again, so `calls` restarted.
    let outputs = node.run(value(&[]), &CancelToken::new()).unwrap();
    assert_eq!(
        texts(&outputs),
        vec![("out".into(), "application/json".into(), "1".into())]
    );
}

#[test]
fn fuel_and_memory_limits_apply_to_js() {
    let source = "export function run() { for (;;) {} }";
    let mut node = prepare_js("js-fuel", source, json!({"limits": {"fuel": 50_000_000}})).unwrap();
    let err = node.run(value(&[]), &CancelToken::new()).unwrap_err();
    assert_eq!(err.kind, TransformErrorKind::Fuel);

    let source = "export function run() { const all = []; for (;;) all.push('x'.repeat(1 << 20) + all.length); }";
    let def = json!({"limits": {"memory_mb": 16, "fuel": 10_000_000_000u64, "time_ms": 30_000}});
    let mut node = prepare_js("js-memory", source, def).unwrap();
    let err = node.run(value(&[]), &CancelToken::new()).unwrap_err();
    assert_eq!(
        err,
        error(
            TransformErrorKind::Memory,
            "it needed more than its memory limit of 16 MiB"
        )
    );
}

#[test]
fn input_text_must_be_utf8_to_read_as_text() {
    let source = "export function run(inputs) { return {out: {text: inputs.b.text}}; }";
    let mut node = prepare_js("utf8", source, out("text/plain")).unwrap();
    let bad = Payload::new(Mime::octet_stream(), Arc::from(&[0xffu8, 0xfe][..]));
    let err = node
        .run(value(&[("b", bad)]), &CancelToken::new())
        .unwrap_err();
    assert_eq!(err.kind, TransformErrorKind::Runtime);
    assert!(err.message.contains("not UTF-8"), "{err}");
}

/// A Jest `--json` report: two suites, one failing test.
fn jest_report() -> serde_json::Value {
    json!({
        "numTotalTests": 3, "numPassedTests": 2, "numFailedTests": 1, "startTime": 1760000000000u64,
        "testResults": [
            {"name": "/repo/src/sum.test.js", "assertionResults": [
                {"fullName": "sum adds", "status": "passed", "failureMessages": []},
                {"fullName": "sum handles zero", "status": "failed",
                 "failureMessages": ["Error: expect(received).toBe(expected)\n    at sum.test.js:9:5"]}
            ]},
            {"name": "/repo/src/mul.test.js", "assertionResults": [
                {"fullName": "mul multiplies", "status": "passed", "failureMessages": []}
            ]}
        ]
    })
}

/// The test-health recipe's `transforms/summarize.js`.
const SUMMARIZE: &str = r#"
// Turn Jest's --json report into a status badge, a failures table and a
// bounded history of runs.
export function run(inputs) {
  const report = inputs.report.json;
  const history = inputs.history ? inputs.history.json : [];
  const failures = [];
  for (const file of report.testResults) {
    for (const test of file.assertionResults) {
      if (test.status !== "failed") continue;
      failures.push({
        test: test.fullName,
        file: file.name.split("/").pop(),
        message: (test.failureMessages[0] || "").split("\n")[0],
      });
    }
  }
  const ok = report.numFailedTests === 0;
  const point = {at: report.startTime, passed: report.numPassedTests, failed: report.numFailedTests};
  return {
    status: {json: {state: ok ? "ok" : "error", label: ok ? `${report.numPassedTests} passed` : `${report.numFailedTests} failed`}},
    failures: {json: {columns: ["test", "file", "message"], rows: failures}},
    history: {json: [...history, point].slice(-50)},
  };
}
"#;

#[test]
fn the_jest_summarize_example_works() {
    let def = json!({
        "in": {"report": "application/json", "history": {"mime": "application/json", "optional": true}},
        "out": {
            "status": "application/vnd.pipeui.status+json",
            "failures": "application/vnd.pipeui.table+json",
            "history": "application/json",
        },
        "fire": ["report"],
    });
    let mut node = prepare_js("summarize", SUMMARIZE, def).unwrap();
    let history = json!([{"at": 1, "passed": 3, "failed": 0}]);
    let call = value(&[
        ("report", json_payload(jest_report())),
        ("history", json_payload(history)),
    ]);
    let outputs = node.run(call, &CancelToken::new()).unwrap();
    let parsed: Vec<(String, String, serde_json::Value)> = outputs
        .iter()
        .map(|named| {
            (
                named.port.clone(),
                named.payload.mime.to_string(),
                serde_json::from_slice(&named.payload.data).unwrap(),
            )
        })
        .collect();
    assert_eq!(
        parsed,
        vec![
            (
                "status".into(),
                "application/vnd.pipeui.status+json".into(),
                json!({"state": "error", "label": "1 failed"})
            ),
            (
                "failures".into(),
                "application/vnd.pipeui.table+json".into(),
                json!({"columns": ["test", "file", "message"], "rows": [
                    {"test": "sum handles zero", "file": "sum.test.js", "message": "Error: expect(received).toBe(expected)"}
                ]})
            ),
            (
                "history".into(),
                "application/json".into(),
                json!([{"at": 1, "passed": 3, "failed": 0}, {"at": 1760000000000u64, "passed": 2, "failed": 1}])
            ),
        ]
    );
    // Without a history yet, the history starts with this run.
    let outputs = node
        .run(
            value(&[("report", json_payload(jest_report()))]),
            &CancelToken::new(),
        )
        .unwrap();
    assert_eq!(
        outputs[2].payload.as_json().unwrap(),
        json!([{"at": 1760000000000u64, "passed": 2, "failed": 1}])
    );
}

#[test]
fn every_recipes_inline_tests_pass_in_the_bundled_engine() {
    let catalog = pipeui_core::Catalog::baseline();
    for recipe in pipeui_core::recipes::recipes() {
        let report = pipeui_core::check(
            &recipe.document(),
            &catalog,
            &recipe.reader(),
            Some(runner()),
        );
        assert!(
            report.is_ok() && report.warnings.is_empty(),
            "{}:\n{report}",
            recipe.name
        );
    }
}
