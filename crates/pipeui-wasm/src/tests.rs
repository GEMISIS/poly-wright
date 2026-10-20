//! Shared fixtures (a test runner, specs, assets, WAT components) and the
//! runner's own tests. JS engine tests are in `tests/js.rs`; tiny
//! hand-written components exercise the limits in `tests/limits.rs`.

use super::*;

use std::collections::BTreeMap;
use std::sync::Mutex;

use pipeui_core::host::{CancelToken, Named, PortError, PortErrorKind, TransformCall};
use pipeui_core::mime::Mime;
use pipeui_core::payload::Payload;
use sha2::{Digest, Sha256};

mod js;
mod limits;

/// Every log line the shared runner saw.
static LOGS: Mutex<Vec<LogLine>> = Mutex::new(Vec::new());

/// One runner for every test, so the JS engine compiles once (and is cached
/// on disk between runs).
pub(crate) fn runner() -> &'static WasmRunner {
    static RUNNER: OnceLock<WasmRunner> = OnceLock::new();
    RUNNER.get_or_init(|| {
        WasmRunner::new(RunnerOptions {
            cache_dir: Some(std::env::temp_dir().join("pipeui-wasm-tests")),
            slots: 64,
            js_engine: JS_ENGINE,
            log: Arc::new(|line| LOGS.lock().unwrap().push(line)),
        })
    })
}

/// What node `node` logged, in order.
pub(crate) fn logs(node: &str) -> Vec<(LogLevel, String)> {
    LOGS.lock()
        .unwrap()
        .iter()
        .filter(|line| line.node == node)
        .map(|line| (line.level, line.message.clone()))
        .collect()
}

/// A panel folder: `denied` fails to read, anything absent is missing.
pub(crate) struct Files(pub BTreeMap<String, Vec<u8>>);

impl AssetReader for Files {
    fn read(&self, panel: &str, path: &str) -> Result<Option<Arc<[u8]>>, PortError> {
        assert_eq!(panel, "panel");
        if path == "denied" {
            return Err(PortError::new(PortErrorKind::Denied, "outside the fence"));
        }
        Ok(self.0.get(path).map(|bytes| Arc::from(bytes.as_slice())))
    }
}

/// A spec for node `node` from a transform declaration's JSON.
pub(crate) fn spec(node: &str, def: serde_json::Value) -> TransformSpec {
    TransformSpec {
        panel: "panel".to_string(),
        node: node.to_string(),
        def: serde_json::from_value(def).unwrap(),
    }
}

/// `base` with `extra`'s keys set over it.
fn merged(mut base: serde_json::Value, extra: serde_json::Value) -> serde_json::Value {
    let object = base.as_object_mut().unwrap();
    for (key, value) in extra.as_object().unwrap() {
        object.insert(key.clone(), value.clone());
    }
    base
}

/// Prepare `source` as a JS transform at `t.js` on `runner`.
pub(crate) fn prepare_js_on(
    runner: &WasmRunner,
    node: &str,
    source: &str,
    def: serde_json::Value,
) -> Result<Box<dyn Transform>, TransformError> {
    let def = merged(
        json!({"kind": "js", "src": "t.js", "in": {}, "out": {}}),
        def,
    );
    let files = Files(BTreeMap::from([(
        "t.js".to_string(),
        source.as_bytes().to_vec(),
    )]));
    runner.prepare(&spec(node, def), &files)
}

/// Prepare `source` as a JS transform on the shared runner.
pub(crate) fn prepare_js(
    node: &str,
    source: &str,
    def: serde_json::Value,
) -> Result<Box<dyn Transform>, TransformError> {
    prepare_js_on(runner(), node, source, def)
}

/// Prepare `bytes` (a component or its WAT) as a wasm transform at `t.wasm`.
pub(crate) fn prepare_wasm_on(
    runner: &WasmRunner,
    node: &str,
    bytes: &[u8],
    def: serde_json::Value,
) -> Result<Box<dyn Transform>, TransformError> {
    let def = merged(
        json!({"kind": "wasm", "src": "t.wasm", "in": {}, "out": {}}),
        def,
    );
    let files = Files(BTreeMap::from([("t.wasm".to_string(), bytes.to_vec())]));
    runner.prepare(&spec(node, def), &files)
}

/// Prepare WAT `text` on the shared runner.
pub(crate) fn prepare_wat(
    node: &str,
    text: &str,
    def: serde_json::Value,
) -> Result<Box<dyn Transform>, TransformError> {
    prepare_wasm_on(runner(), node, text.as_bytes(), def)
}

/// A `value` call with these inputs.
pub(crate) fn value(inputs: &[(&str, Payload)]) -> TransformCall {
    TransformCall::Value(
        inputs
            .iter()
            .map(|(port, payload)| Named {
                port: (*port).to_string(),
                payload: payload.clone(),
            })
            .collect(),
    )
}

/// The outputs as `(port, mime, text)`.
pub(crate) fn texts(outputs: &[Named]) -> Vec<(String, String, String)> {
    outputs
        .iter()
        .map(|named| {
            (
                named.port.clone(),
                named.payload.mime.to_string(),
                String::from_utf8_lossy(&named.payload.data).into_owned(),
            )
        })
        .collect()
}

/// An error of `kind` saying `message`, with no location.
pub(crate) fn error(kind: TransformErrorKind, message: &str) -> TransformError {
    TransformError::new(kind, message)
}

// ── WAT components ───────────────────────────────────────────────────────────

/// `init` that succeeds.
pub(crate) const OK_INIT: &str = r#"(func (export "init") (param i32 i32) (result i32)
    (i32.store8 (i32.const 0) (i32.const 0)) (i32.const 0))"#;

/// `run` that returns its inputs as its outputs.
pub(crate) const ECHO_RUN: &str = r#"(func (export "run") (param i32 i32 i32 i32) (result i32)
    (i32.store8 (i32.const 16) (i32.const 0))
    (i32.store (i32.const 20) (local.get 2))
    (i32.store (i32.const 24) (local.get 3))
    (i32.const 16))"#;

/// A component of the world whose core module (importing the memory as
/// `libc.memory` and `log` as `host.log`) holds `items`, which export
/// `init` and `run`. The memory starts at `pages` pages, with a bump
/// allocator from 32 KiB.
pub(crate) fn component(pages: u32, items: &str) -> String {
    format!(
        r#"(component
  (import "log" (func $log (param "level" u8) (param "message" string)))
  (core module $libc
    (memory (export "memory") {pages})
    (global $heap (mut i32) (i32.const 32768))
    (func (export "realloc") (param i32 i32 i32 i32) (result i32)
      (local $p i32)
      (local.set $p (i32.and (i32.add (global.get $heap) (i32.sub (local.get 2) (i32.const 1)))
                             (i32.sub (i32.const 0) (local.get 2))))
      (global.set $heap (i32.add (local.get $p) (local.get 3)))
      (if (i32.gt_u (global.get $heap) (i32.mul (memory.size) (i32.const 65536)))
        (then (drop (memory.grow (i32.add (i32.div_u (i32.sub (global.get $heap)
          (i32.mul (memory.size) (i32.const 65536))) (i32.const 65536)) (i32.const 1))))))
      (local.get $p)))
  (core instance $libc (instantiate $libc))
  (core func $log (canon lower (func $log) (memory (core memory $libc "memory"))))
  (core module $m
    (import "libc" "memory" (memory 1))
    (import "host" "log" (func $log (param i32 i32 i32)))
    {items})
  (core instance $i (instantiate $m
    (with "libc" (instance $libc))
    (with "host" (instance (export "log" (func $log))))))
  (func (export "init") (param "config" string) (result (result (error string)))
    (canon lift (core func $i "init") (memory (core memory $libc "memory"))
      (realloc (core func $libc "realloc"))))
  (func (export "run") (param "call" string)
    (param "inputs" (list (tuple string string (list u8))))
    (result (result (list (tuple string string (list u8))) (error string)))
    (canon lift (core func $i "run") (memory (core memory $libc "memory"))
      (realloc (core func $libc "realloc"))))
)"#
    )
}

/// `bytes` as a WAT data string.
fn escaped(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("\\{byte:02x}")).collect()
}

/// `run` that returns `outputs`: tuples at 1024, their bytes from 2048.
pub(crate) fn returning(outputs: &[(&str, &str, &[u8])]) -> String {
    let mut items = String::new();
    let mut tuples = Vec::new();
    let mut at = 2048usize;
    for (port, mime, bytes) in outputs {
        for part in [port.as_bytes(), mime.as_bytes(), bytes] {
            items.push_str(&format!("(data (i32.const {at}) \"{}\")\n", escaped(part)));
            tuples.extend_from_slice(&u32::try_from(at).unwrap().to_le_bytes());
            tuples.extend_from_slice(&u32::try_from(part.len()).unwrap().to_le_bytes());
            at += part.len();
        }
    }
    items.push_str(&format!(
        "(data (i32.const 1024) \"{}\")\n",
        escaped(&tuples)
    ));
    items.push_str(&format!(
        r#"(func (export "run") (param i32 i32 i32 i32) (result i32)
    (i32.store8 (i32.const 16) (i32.const 0))
    (i32.store (i32.const 20) (i32.const 1024))
    (i32.store (i32.const 24) (i32.const {}))
    (i32.const 16))"#,
        outputs.len()
    ));
    items
}

/// A function named `name` that returns `err(message)`, with the message's
/// bytes at `at`.
pub(crate) fn failing(name: &str, at: u32, message: &str) -> String {
    let len = message.len();
    let params = if name == "init" {
        "(param i32 i32)"
    } else {
        "(param i32 i32 i32 i32)"
    };
    format!(
        r#"(data (i32.const {at}) "{text}")
  (func (export "{name}") {params} (result i32)
    (i32.store8 (i32.const 0) (i32.const 1))
    (i32.store (i32.const 4) (i32.const {at}))
    (i32.store (i32.const 8) (i32.const {len}))
    (i32.const 0))"#,
        text = escaped(message.as_bytes()),
    )
}

/// A declaration with output `out` of `mime`.
pub(crate) fn out(mime: &str) -> serde_json::Value {
    json!({"out": {"out": mime}})
}

// ── The runner ───────────────────────────────────────────────────────────────

#[test]
fn the_embedded_engine_matches_its_recorded_hash() {
    let hex: String = Sha256::digest(JS_ENGINE)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let line = JS_ENGINE_SHA256.lines().next().unwrap();
    assert_eq!(line, format!("{hex}  pipeui-js-engine.wasm"));
}

#[test]
fn the_default_options_cache_in_the_user_cache_dir_and_log_nowhere() {
    let options = RunnerOptions::default();
    assert_eq!(options.cache_dir, default_cache_dir());
    let dir = default_cache_dir().unwrap();
    assert!(
        dir.ends_with(std::path::Path::new("pipeui").join("wasmtime")),
        "{dir:?}"
    );
    assert_eq!(options.slots, engine::DEFAULT_SLOTS);
    assert_eq!(options.js_engine.len(), JS_ENGINE.len());
    // The default sink takes a line and drops it.
    (options.log)(LogLine {
        panel: "p".to_string(),
        node: "n".to_string(),
        level: LogLevel::Info,
        message: "m".to_string(),
    });
}

#[test]
fn a_runner_without_a_cache_still_runs_transforms() {
    let runner = WasmRunner::new(RunnerOptions {
        cache_dir: None,
        slots: 4,
        ..RunnerOptions::default()
    });
    let text = component(1, &format!("{OK_INIT}\n{ECHO_RUN}"));
    let mut node = prepare_wasm_on(
        &runner,
        "nocache",
        text.as_bytes(),
        json!({"out": {"a": "text/plain"}}),
    )
    .unwrap();
    let outputs = node
        .run(value(&[("a", Payload::text("hi"))]), &CancelToken::new())
        .unwrap();
    assert_eq!(
        texts(&outputs),
        vec![("a".into(), "text/plain".into(), "hi".into())]
    );
}

#[test]
fn builtins_are_not_prepared_here() {
    let def = json!({"kind": "builtin", "name": "pick", "in": {}, "out": {}});
    let err = runner()
        .prepare(&spec("builtin", def), &Files(BTreeMap::new()))
        .err()
        .unwrap();
    assert_eq!(
        err,
        error(
            TransformErrorKind::Interface,
            "`pick` is a builtin transform, which the core runs itself"
        )
    );
}

#[test]
fn a_missing_or_unreadable_asset_is_an_asset_error() {
    let files = Files(BTreeMap::new());
    let def = json!({"kind": "js", "src": "gone.js", "in": {}, "out": {}});
    let err = runner()
        .prepare(&spec("missing", def), &files)
        .err()
        .unwrap();
    assert_eq!(
        err,
        error(
            TransformErrorKind::Asset,
            "gone.js doesn't exist in the panel's folder"
        )
    );

    let def = json!({"kind": "wasm", "src": "denied", "in": {}, "out": {}});
    let err = runner()
        .prepare(&spec("denied", def), &files)
        .err()
        .unwrap();
    assert_eq!(
        err,
        error(
            TransformErrorKind::Asset,
            "denied couldn't be read: outside the fence"
        )
    );
}

#[test]
fn js_that_isnt_utf8_is_an_asset_error() {
    let def = json!({"kind": "js", "src": "t.js", "in": {}, "out": {}});
    let files = Files(BTreeMap::from([("t.js".to_string(), vec![0xff, 0xfe])]));
    let err = runner()
        .prepare(&spec("latin1", def), &files)
        .err()
        .unwrap();
    assert_eq!(
        err,
        error(TransformErrorKind::Asset, "t.js isn't UTF-8 text")
    );
}

#[test]
fn a_broken_js_engine_is_an_interface_error() {
    let runner = WasmRunner::new(RunnerOptions {
        cache_dir: None,
        slots: 2,
        js_engine: b"not wasm",
        ..RunnerOptions::default()
    });
    let err = prepare_js_on(&runner, "broken", "export function run() {}", json!({}))
        .err()
        .unwrap();
    assert_eq!(err.kind, TransformErrorKind::Interface);
    assert!(
        err.message
            .starts_with("the JS engine couldn't start: it isn't a WebAssembly component"),
        "{err}"
    );
}

#[test]
fn an_engine_that_cannot_start_fails_every_prepare() {
    let runner = WasmRunner::new(RunnerOptions {
        cache_dir: None,
        slots: u32::MAX,
        ..RunnerOptions::default()
    });
    for _ in 0..2 {
        let err = prepare_js_on(&runner, "huge", "", json!({})).err().unwrap();
        assert_eq!(err.kind, TransformErrorKind::Runtime);
        assert!(
            err.message
                .starts_with("the WebAssembly engine couldn't start"),
            "{err}"
        );
    }
}

#[test]
fn a_wasm_transform_gets_its_config_in_init() {
    // `init` logs the config it was given.
    let items = format!(
        r#"(func (export "init") (param i32 i32) (result i32)
    (call $log (i32.const 1) (local.get 0) (local.get 1))
    (i32.store8 (i32.const 0) (i32.const 0)) (i32.const 0))
  {ECHO_RUN}"#
    );
    let def = json!({"config": {"threshold": 3}});
    prepare_wat("config", &component(1, &items), def).unwrap();
    prepare_wat("no-config", &component(1, &items), json!({})).unwrap();
    assert_eq!(
        logs("config"),
        vec![(LogLevel::Info, r#"{"threshold":3}"#.to_string())]
    );
    assert_eq!(
        logs("no-config"),
        vec![(LogLevel::Info, "null".to_string())]
    );
}

#[test]
fn outputs_are_checked_against_the_declared_ports() {
    let items = format!("{OK_INIT}\n{}", returning(&[("other", "", b"x")]));
    let mut node = prepare_wat("undeclared", &component(1, &items), out("text/plain")).unwrap();
    let err = node.run(value(&[]), &CancelToken::new()).unwrap_err();
    assert_eq!(
        err,
        error(
            TransformErrorKind::Output,
            "it set `other`, which isn't one of its declared outputs (out)"
        )
    );
}

#[test]
fn a_mime_may_narrow_the_declared_one() {
    let items = format!(
        "{OK_INIT}\n{}",
        returning(&[(
            "out",
            "application/vnd.pipeui.status+json",
            br#"{"state":"ok"}"#
        )])
    );
    let mut node = prepare_wat("narrow", &component(1, &items), out("application/json")).unwrap();
    let outputs = node.run(value(&[]), &CancelToken::new()).unwrap();
    assert_eq!(
        texts(&outputs),
        vec![(
            "out".into(),
            "application/vnd.pipeui.status+json".into(),
            r#"{"state":"ok"}"#.into()
        )]
    );
    assert_eq!(
        outputs[0].payload.mime,
        Mime::parse("application/vnd.pipeui.status+json").unwrap()
    );
}
