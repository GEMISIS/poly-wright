//! Tests for `check`: preparing transforms and running their inline tests.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::json;

use super::*;
use crate::host::{
    CancelToken, Named, Transform, TransformCall, TransformError, TransformErrorKind, TransformSpec,
};
use crate::payload::Payload;

/// What a fake transform answers.
type Answer = Box<dyn Fn(&TransformCall) -> Result<Vec<Named>, TransformError> + Send + Sync>;

/// A runner whose transforms answer with `answer`, failing `prepare` as
/// `fail` says for the nth call.
struct FakeRunner {
    /// The answer, shared by every prepared transform.
    answer: Arc<Answer>,
    /// The prepare failure for call n, if any.
    fail: Box<dyn Fn(usize) -> Option<TransformError> + Send + Sync>,
    /// How many prepares so far.
    calls: AtomicUsize,
    /// The specs prepared.
    seen: Mutex<Vec<String>>,
}

/// A fake transform.
struct Fake(Arc<Answer>);

impl Transform for Fake {
    fn run(&mut self, call: TransformCall, _: &CancelToken) -> Result<Vec<Named>, TransformError> {
        (self.0)(&call)
    }
}

impl TransformRunner for FakeRunner {
    fn prepare(
        &self,
        spec: &TransformSpec,
        _assets: &dyn AssetReader,
    ) -> Result<Box<dyn Transform>, TransformError> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        self.seen.lock().unwrap().push(spec.node.clone());
        match (self.fail)(n) {
            Some(error) => Err(error),
            None => Ok(Box::new(Fake(self.answer.clone()))),
        }
    }
}

/// A runner answering `answer`, never failing.
fn runner(answer: Answer) -> FakeRunner {
    FakeRunner {
        answer: Arc::new(answer),
        fail: Box::new(|_| None),
        calls: AtomicUsize::new(0),
        seen: Mutex::new(Vec::new()),
    }
}

/// A one-transform document: a JS transform with `def`'s fields merged.
fn js(def: Value) -> Value {
    let mut transform = json!({"kind": "js", "src": "transforms/t.js",
        "in": {"a": "application/json"}, "out": {"s": "application/vnd.pipeui.status+json"}});
    for (key, value) in def.as_object().unwrap() {
        transform[key] = value.clone();
    }
    doc(json!({
        "ui": {"kind": "badge", "id": "badge"},
        "transforms": {"t": transform},
        "pipes": [{"from": "t.s", "to": "badge.value"}]
    }))
}

/// `check` with the transform's script present.
fn checked(doc: &Value, runner: Option<&dyn TransformRunner>) -> Report {
    check(
        doc,
        &Catalog::baseline(),
        &Assets::with(&[("transforms/t.js", "x")]),
        runner,
    )
}

/// A status output.
fn status(value: Value) -> Named {
    Named {
        port: "s".to_owned(),
        payload: Payload::json_as(Mime::parse(crate::wellknown::STATUS).unwrap(), &value),
    }
}

#[test]
fn builtin_tests_always_run() {
    let doc = doc(json!({
        "ui": {"kind": "text", "id": "out"},
        "sources": {"p": {"kind": "panel"}},
        "transforms": {"t": {"kind": "builtin", "name": "pick", "config": {"pointer": "/type"},
            "out": {"out": "text/plain"},
            "tests": [
                {"name": "reads type", "inputs": {"in": {"json": {"type": "open"}}}, "expect": {"out": {"text": "open"}}},
                {"inputs": {"in": {"json": {"type": "x"}}}, "expect": {"out": {"text": "y"}}}
            ]}},
        "pipes": [{"from": "p.open", "to": "t.in"}, {"from": "t.out", "to": "out.value"}]
    }));
    let report = check(&doc, &Catalog::baseline(), &Assets::default(), None);
    assert_eq!(report.errors.len(), 1, "{report}");
    expect_in(
        &report.errors,
        Code::TransformTest,
        "/transforms/t/tests/1",
        "t's \"test 1\" failed: out was expected to be \"y\" but was x",
    );
}

#[test]
fn js_transforms_are_skipped_without_a_runner() {
    let doc = js(json!({"tests": [{"inputs": {"a": {"json": 1}}, "expect": {"s": {"json": 1}}}]}));
    assert!(checked(&doc, None).is_ok());
}

#[test]
fn prepare_failures_become_diagnostics() {
    let doc = js(json!({}));
    for (kind, code) in [
        (TransformErrorKind::Syntax, Code::TransformSyntax),
        (TransformErrorKind::Interface, Code::TransformInterface),
        (TransformErrorKind::Asset, Code::MissingAsset),
        (TransformErrorKind::Runtime, Code::TransformInterface),
    ] {
        let mut fake = runner(Box::new(|_| Ok(Vec::new())));
        fake.fail = Box::new(move |_| {
            Some(TransformError {
                kind,
                message: "unexpected token".to_owned(),
                line: Some(3),
                column: Some(7),
            })
        });
        let report = checked(&doc, Some(&fake));
        expect_in(
            &report.errors,
            code,
            "/transforms/t/src",
            "line 3, column 7: unexpected token",
        );
    }
}

#[test]
fn passing_tests_get_a_fresh_instance_each() {
    let doc = js(json!({"tests": [
        {"inputs": {"a": {"json": 1}}, "expect": {"s": {"json": {"level": "ok", "text": "1"}}}},
        {"inputs": {"a": {"text": "2"}}, "expect": {}},
        {"inputs": {"a": {"lines": ["3", "4"]}}, "expect": {}}
    ]}));
    let fake = runner(Box::new(|call| match call {
        TransformCall::Value(inputs) => {
            let text = inputs[0].payload.as_text().unwrap().to_owned();
            Ok(vec![status(json!({"level": "ok", "text": text}))])
        }
        TransformCall::Lines { .. } => Ok(Vec::new()),
    }));
    let report = checked(&doc, Some(&fake));
    assert!(report.is_ok(), "{report}");
    assert_eq!(fake.calls.load(Ordering::SeqCst), 3, "one prepare per test");
    assert_eq!(fake.seen.lock().unwrap().as_slice(), ["t", "t", "t"]);
}

#[test]
fn a_failed_re_prepare_skips_the_test() {
    let doc = js(json!({"tests": [
        {"inputs": {"a": {"json": 1}}, "expect": {}},
        {"inputs": {"a": {"json": 2}}, "expect": {"s": {"json": "never checked"}}}
    ]}));
    let mut fake = runner(Box::new(|_| {
        Ok(vec![status(json!({"level": "ok", "text": "x"}))])
    }));
    fake.fail =
        Box::new(|n| (n > 0).then(|| TransformError::new(TransformErrorKind::Runtime, "gone")));
    assert!(checked(&doc, Some(&fake)).is_ok());
}

#[test]
fn failing_tests_say_why() {
    let ok_status = || Ok(vec![status(json!({"level": "ok", "text": "x"}))]);
    let cases: Vec<(Value, Answer, &str)> = vec![
        (
            json!({"inputs": {"b": {"json": 1}}, "expect": {}}),
            Box::new(move |_| ok_status()),
            "it gives \"b\", which is not an input",
        ),
        (
            json!({"inputs": {"a": {"json": 1}}, "expect": {}}),
            Box::new(|_| Err(TransformError::new(TransformErrorKind::Runtime, "boom"))),
            "boom",
        ),
        (
            json!({"inputs": {"a": {"json": 1}}, "expect": {}}),
            Box::new(|_| {
                Ok(vec![Named {
                    port: "z".to_owned(),
                    payload: Payload::json(&json!(1)),
                }])
            }),
            "it emitted \"z\", which is not a declared output",
        ),
        (
            json!({"inputs": {"a": {"json": 1}}, "expect": {}}),
            Box::new(|_| {
                Ok(vec![Named {
                    port: "s".to_owned(),
                    payload: Payload::text("ok"),
                }])
            }),
            "s is declared application/vnd.pipeui.status+json but it emitted text/plain",
        ),
        (
            json!({"inputs": {"a": {"json": 1}}, "expect": {}}),
            Box::new(|_| Ok(vec![status(json!({"level": "fine", "text": "x"}))])),
            "s doesn't fit its type application/vnd.pipeui.status+json: /level: a string \"fine\" is not one of",
        ),
        (
            json!({"inputs": {"a": {"json": 1}}, "expect": {}}),
            Box::new(|_| Ok(vec![status(json!([]))])),
            "s doesn't fit its type application/vnd.pipeui.status+json: (value): an array [] is not of type object",
        ),
        (
            json!({"inputs": {"a": {"json": 1}}, "expect": {"s": {"json": 1}}}),
            Box::new(|_| Ok(Vec::new())),
            "it was expected to emit \"s\" but didn't",
        ),
        (
            json!({"inputs": {"a": {"json": 1}}, "expect": {"s": {"json": {"level": "error", "text": "x"}}}}),
            Box::new(move |_| ok_status()),
            "s was expected to be {\"level\":\"error\",\"text\":\"x\"} but was {\"level\":\"ok\",\"text\":\"x\"}",
        ),
        (
            json!({"inputs": {"a": {"json": 1}}, "expect": {"s": {"lines": ["a"]}}}),
            Box::new(move |_| ok_status()),
            "s was expected to be [\"a\"] but was",
        ),
    ];
    for (test, answer, message) in cases {
        let doc = js(json!({"tests": [test]}));
        let fake = runner(answer);
        let report = checked(&doc, Some(&fake));
        expect_in(
            &report.errors,
            Code::TransformTest,
            "/transforms/t/tests/0",
            message,
        );
    }
}

#[test]
fn outputs_follow_their_named_schema() {
    let doc = doc(json!({
        "schemas": {"out": {"type": "object", "required": ["n"]}},
        "ui": {"kind": "form", "id": "form", "schema": "out"},
        "transforms": {"t": {"kind": "js", "src": "transforms/t.js",
            "in": {"a": "application/json"}, "out": {"o": "application/json; schema=out"},
            "tests": [{"inputs": {"a": {"json": 1}}, "expect": {}}]}},
        "pipes": [{"from": "t.o", "to": "form.value"}]
    }));
    let fake = runner(Box::new(|_| {
        Ok(vec![Named {
            port: "o".to_owned(),
            payload: Payload::json_as(
                Mime::parse("application/json; schema=out").unwrap(),
                &json!({}),
            ),
        }])
    }));
    let report = checked(&doc, Some(&fake));
    expect_in(
        &report.errors,
        Code::TransformTest,
        "/transforms/t/tests/0",
        "o doesn't fit its type application/json; schema=out: (value): it needs the property \"n\"",
    );
}

#[test]
fn lines_tests_feed_lines() {
    let doc = doc(json!({
        "ui": {"kind": "text", "id": "out"},
        "commands": {"c": {"argv": ["x"], "category": "build", "triggers": [{"from": "out.click"}]}},
        "transforms": {"t": {"kind": "js", "src": "transforms/t.js", "mode": "lines",
            "in": {"l": {"mime": "text/plain", "mode": "stream"}}, "out": {"o": "text/plain"},
            "tests": [
                {"inputs": {"l": {"lines": ["a", "b"]}}, "expect": {"o": {"lines": ["a", "b"]}}},
                {"inputs": {"l": {"text": "a\nb"}}, "expect": {"o": {"text": "a\nb"}}},
                {"inputs": {"l": {"json": 1}}, "expect": {"o": {"text": "1"}}},
                {"inputs": {}, "expect": {}}
            ]}},
        "pipes": [{"from": "c.stdout", "to": "t.l"}, {"from": "t.o", "to": "out.value"}]
    }));
    let fake = runner(Box::new(|call| match call {
        TransformCall::Lines { port, lines } => {
            assert_eq!(port, "l");
            Ok(vec![Named {
                port: "o".to_owned(),
                payload: Payload::text(&lines.join("\n")),
            }])
        }
        TransformCall::Value(_) => Ok(Vec::new()),
    }));
    let report = checked(&doc, Some(&fake));
    assert_eq!(report.errors.len(), 1, "{report}");
    expect_in(
        &report.errors,
        Code::TransformTest,
        "/transforms/t/tests/3",
        "a lines test gives its one input",
    );
}

#[test]
fn check_returns_compile_errors_and_warnings() {
    let broken = check(
        &doc(json!({"title": ""})),
        &Catalog::baseline(),
        &Assets::default(),
        None,
    );
    assert_eq!(broken.errors[0].code, Code::BadValue);
    let warned = check(
        &doc(json!({"sources": {"p": {"kind": "panel"}}})),
        &Catalog::baseline(),
        &Assets::default(),
        None,
    );
    assert!(warned.is_ok());
    assert_eq!(warned.warnings[0].code, Code::Unused);
}
