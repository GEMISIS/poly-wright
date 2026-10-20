//! Tiny hand-written components against the sandbox's limits, the world
//! check, and recovery after a trap.

use super::*;

/// `run` that spins forever.
const SPIN_RUN: &str = r#"(func (export "run") (param i32 i32 i32 i32) (result i32)
    (loop $forever (br $forever))
    (i32.const 0))"#;

fn spin() -> String {
    component(1, &format!("{OK_INIT}\n{SPIN_RUN}"))
}

#[test]
fn fuel_runs_out() {
    let mut node = prepare_wat("fuel", &spin(), json!({"limits": {"fuel": 10000}})).unwrap();
    let err = node.run(value(&[]), &CancelToken::new()).unwrap_err();
    assert_eq!(
        err,
        error(
            TransformErrorKind::Fuel,
            "it ran out of fuel (10000 instructions per call)"
        )
    );
}

#[test]
fn time_runs_out() {
    let def = json!({"limits": {"fuel": 10_000_000_000u64, "time_ms": 50}});
    let mut node = prepare_wat("timeout", &spin(), def).unwrap();
    let started = std::time::Instant::now();
    let err = node.run(value(&[]), &CancelToken::new()).unwrap_err();
    assert_eq!(
        err,
        error(
            TransformErrorKind::Timeout,
            "it ran past its time limit of 50 ms"
        )
    );
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
}

#[test]
fn a_cancelled_call_stops_at_the_next_tick() {
    let def = json!({"limits": {"fuel": 10_000_000_000u64, "time_ms": 30_000}});
    let mut node = prepare_wat("cancel", &spin(), def).unwrap();
    let cancel = CancelToken::new();
    let remote = cancel.clone();
    let canceller = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(30));
        remote.cancel();
    });
    let err = node.run(value(&[]), &cancel).unwrap_err();
    canceller.join().unwrap();
    assert_eq!(
        err,
        error(TransformErrorKind::Cancelled, "it was cancelled")
    );
}

#[test]
fn memory_growth_past_the_limit_is_a_memory_error() {
    // Grow by 1100 pages (68.75 MiB, past the 64 MiB default) and trap when
    // that fails.
    let items = format!(
        r#"{OK_INIT}
  (func (export "run") (param i32 i32 i32 i32) (result i32)
    (if (i32.eq (memory.grow (i32.const 1100)) (i32.const -1)) (then unreachable))
    (i32.const 0))"#
    );
    let mut node = prepare_wat("memory", &component(1, &items), json!({})).unwrap();
    let err = node.run(value(&[]), &CancelToken::new()).unwrap_err();
    assert_eq!(
        err,
        error(
            TransformErrorKind::Memory,
            "it needed more than its memory limit of 64 MiB"
        )
    );
}

#[test]
fn a_guest_that_reports_failed_growth_is_a_memory_error() {
    // Grow past 2 MiB and, when that fails, return an error instead.
    let items = format!(
        r#"{OK_INIT}
  (data (i32.const 3000) "out of memory")
  (func (export "run") (param i32 i32 i32 i32) (result i32)
    (if (i32.eq (memory.grow (i32.const 64)) (i32.const -1))
      (then
        (i32.store8 (i32.const 16) (i32.const 1))
        (i32.store (i32.const 20) (i32.const 3000))
        (i32.store (i32.const 24) (i32.const 13))
        (return (i32.const 16))))
    (i32.store8 (i32.const 16) (i32.const 0))
    (i32.store (i32.const 20) (i32.const 0))
    (i32.store (i32.const 24) (i32.const 0))
    (i32.const 16))"#
    );
    let mut node = prepare_wat(
        "reported-memory",
        &component(1, &items),
        json!({"limits": {"memory_mb": 2}}),
    )
    .unwrap();
    let err = node.run(value(&[]), &CancelToken::new()).unwrap_err();
    assert_eq!(
        err,
        error(
            TransformErrorKind::Memory,
            "it needed more than its memory limit of 2 MiB"
        )
    );
}

#[test]
fn a_component_too_big_to_instantiate_is_a_memory_error() {
    let text = component(1100, &format!("{OK_INIT}\n{ECHO_RUN}"));
    let err = prepare_wat("too-big", &text, json!({})).err().unwrap();
    assert_eq!(
        err,
        error(
            TransformErrorKind::Memory,
            "it needed more than its memory limit of 64 MiB"
        )
    );
}

#[test]
fn tables_grow_within_their_cap() {
    let items = format!(
        r#"{OK_INIT}
  (table $t 1 funcref)
  (func (export "run") (param i32 i32 i32 i32) (result i32)
    (if (i32.ne (table.grow $t (ref.null func) (i32.const 10)) (i32.const 1)) (then unreachable))
    (if (i32.ne (table.grow $t (ref.null func) (i32.const 200000)) (i32.const -1)) (then unreachable))
    (i32.store8 (i32.const 16) (i32.const 0))
    (i32.store (i32.const 20) (i32.const 0))
    (i32.store (i32.const 24) (i32.const 0))
    (i32.const 16))"#
    );
    let mut node = prepare_wat("tables", &component(1, &items), json!({})).unwrap();
    assert_eq!(node.run(value(&[]), &CancelToken::new()).unwrap(), vec![]);
}

#[test]
fn a_trap_is_a_runtime_error_and_the_next_call_starts_afresh() {
    // `init` logs each time it runs; `run` traps when its first input's
    // first byte is `t`, and echoes otherwise.
    let items = r#"(data (i32.const 3000) "init")
  (func (export "init") (param i32 i32) (result i32)
    (call $log (i32.const 1) (i32.const 3000) (i32.const 4))
    (i32.store8 (i32.const 0) (i32.const 0)) (i32.const 0))
  (func (export "run") (param i32 i32 i32 i32) (result i32)
    (if (i32.eq (i32.load8_u (i32.load (i32.add (local.get 2) (i32.const 16)))) (i32.const 116))
      (then unreachable))
    (i32.store8 (i32.const 16) (i32.const 0))
    (i32.store (i32.const 20) (local.get 2))
    (i32.store (i32.const 24) (local.get 3))
    (i32.const 16))"#;
    let mut node = prepare_wat(
        "trap",
        &component(1, items),
        json!({"out": {"a": "text/plain"}}),
    )
    .unwrap();
    let err = node
        .run(value(&[("a", Payload::text("trap"))]), &CancelToken::new())
        .unwrap_err();
    assert_eq!(err.kind, TransformErrorKind::Runtime);
    assert!(err.message.starts_with("it failed: "), "{err}");
    assert!(err.message.contains("unreachable"), "{err}");
    let outputs = node
        .run(value(&[("a", Payload::text("ok"))]), &CancelToken::new())
        .unwrap();
    assert_eq!(
        texts(&outputs),
        vec![("a".into(), "text/plain".into(), "ok".into())]
    );
    assert_eq!(logs("trap"), vec![(LogLevel::Info, "init".to_string()); 2]);
}

#[test]
fn a_guest_error_keeps_the_instance() {
    // `run` fails on odd calls and succeeds on even ones; the counter
    // surviving shows the instance does too.
    let items = r#"(data (i32.const 3000) "runtime: 2:5: odd call")
  (global $calls (mut i32) (i32.const 0))
  (func (export "init") (param i32 i32) (result i32)
    (i32.store8 (i32.const 0) (i32.const 0)) (i32.const 0))
  (func (export "run") (param i32 i32 i32 i32) (result i32)
    (global.set $calls (i32.add (global.get $calls) (i32.const 1)))
    (if (i32.and (global.get $calls) (i32.const 1))
      (then
        (i32.store8 (i32.const 16) (i32.const 1))
        (i32.store (i32.const 20) (i32.const 3000))
        (i32.store (i32.const 24) (i32.const 22))
        (return (i32.const 16))))
    (i32.store8 (i32.const 16) (i32.const 0))
    (i32.store (i32.const 20) (i32.const 0))
    (i32.store (i32.const 24) (i32.const 0))
    (i32.const 16))"#;
    let mut node = prepare_wat("guest-error", &component(1, items), json!({})).unwrap();
    let err = node.run(value(&[]), &CancelToken::new()).unwrap_err();
    assert_eq!(
        err,
        TransformError {
            kind: TransformErrorKind::Runtime,
            message: "odd call".to_string(),
            line: Some(2),
            column: Some(5),
        }
    );
    assert_eq!(node.run(value(&[]), &CancelToken::new()).unwrap(), vec![]);
}

#[test]
fn init_errors_carry_their_kind_and_location() {
    let items = format!(
        "{}\n{ECHO_RUN}",
        failing("init", 3000, "syntax: 3:14: unexpected token")
    );
    let err = prepare_wat("init-error", &component(1, &items), json!({}))
        .err()
        .unwrap();
    assert_eq!(
        err,
        TransformError {
            kind: TransformErrorKind::Syntax,
            message: "unexpected token".to_string(),
            line: Some(3),
            column: Some(14),
        }
    );
}

#[test]
fn init_that_spins_runs_out_of_fuel() {
    let items = format!(
        r#"(func (export "init") (param i32 i32) (result i32)
    (loop $forever (br $forever))
    (i32.const 0))
  {ECHO_RUN}"#
    );
    let def = json!({"limits": {"fuel": 100_000}});
    let err = prepare_wat("init-spin", &component(1, &items), def)
        .err()
        .unwrap();
    assert_eq!(
        err,
        error(
            TransformErrorKind::Fuel,
            "it ran out of fuel (100000 instructions per call)"
        )
    );
}

#[test]
fn output_caps() {
    let items = format!("{OK_INIT}\n{}", returning(&[("out", "", &[0u8; 2048])]));
    let def = json!({"out": {"out": "application/octet-stream"}, "limits": {"output_mb": 0}});
    let mut node = prepare_wat("output-cap", &component(1, &items), def).unwrap();
    let err = node.run(value(&[]), &CancelToken::new()).unwrap_err();
    assert_eq!(
        err,
        error(
            TransformErrorKind::Output,
            "it returned 2048 bytes; its output limit is 0 bytes"
        )
    );

    let many: Vec<(&str, &str, &[u8])> = vec![("out", "", b"1"); 33];
    let items = format!("{OK_INIT}\n{}", returning(&many));
    let mut node = prepare_wat(
        "output-count",
        &component(1, &items),
        out("application/json"),
    )
    .unwrap();
    let err = node.run(value(&[]), &CancelToken::new()).unwrap_err();
    assert_eq!(
        err,
        error(
            TransformErrorKind::Output,
            "it returned 33 values; one call may return at most 32"
        )
    );
}

#[test]
fn lines_arrive_as_a_json_array() {
    let text = component(1, &format!("{OK_INIT}\n{ECHO_RUN}"));
    let def = json!({"mode": "lines", "in": {"log": {"mime": "text/plain", "mode": "stream"}}, "out": {"log": "application/json"}});
    let mut node = prepare_wat("lines", &text, def).unwrap();
    let call = TransformCall::Lines {
        port: "log".to_string(),
        lines: vec!["one".to_string(), "two \"2\"".to_string()],
    };
    let outputs = node.run(call, &CancelToken::new()).unwrap();
    assert_eq!(
        texts(&outputs),
        vec![(
            "log".into(),
            "application/json".into(),
            r#"["one","two \"2\""]"#.into()
        )]
    );
}

#[test]
fn logs_are_capped_per_call() {
    // `run` logs 40 KiB three times: the second and third are dropped, with
    // one warning between them. The next call has a fresh budget.
    let items = format!(
        r#"{OK_INIT}
  (func (export "run") (param i32 i32 i32 i32) (result i32)
    (call $log (i32.const 0) (i32.const 4096) (i32.const 40960))
    (call $log (i32.const 2) (i32.const 4096) (i32.const 40960))
    (call $log (i32.const 3) (i32.const 4096) (i32.const 40960))
    (i32.store8 (i32.const 16) (i32.const 0))
    (i32.store (i32.const 20) (i32.const 0))
    (i32.store (i32.const 24) (i32.const 0))
    (i32.const 16))"#
    );
    let mut node = prepare_wat("log-cap", &component(1, &items), json!({})).unwrap();
    node.run(value(&[]), &CancelToken::new()).unwrap();
    node.run(value(&[]), &CancelToken::new()).unwrap();
    let levels: Vec<(LogLevel, usize)> = logs("log-cap")
        .iter()
        .map(|(level, text)| (*level, text.len()))
        .collect();
    let warning = "log output past 64 KiB in one call was dropped".len();
    assert_eq!(
        levels,
        vec![
            (LogLevel::Debug, 40960),
            (LogLevel::Warn, warning),
            (LogLevel::Debug, 40960),
            (LogLevel::Warn, warning),
        ]
    );
}

#[test]
fn the_guest_sees_no_environment_and_no_preopened_directories() {
    // `init` asks WASI for the environment and the preopened directories,
    // and fails unless both are empty.
    let text = r#"(component
  (import "log" (func $log (param "level" u8) (param "message" string)))
  (import "wasi:cli/environment@0.2.0" (instance $env
    (export "get-environment" (func (result (list (tuple string string)))))))
  (type $fs-types (instance (export "descriptor" (type (sub resource)))))
  (import "wasi:filesystem/types@0.2.0" (instance $fs (type $fs-types)))
  (alias export $fs "descriptor" (type $descriptor))
  (type $preopens (instance
    (alias outer 1 $descriptor (type $d))
    (type $own (own $d))
    (export "get-directories" (func (result (list (tuple $own string)))))))
  (import "wasi:filesystem/preopens@0.2.0" (instance $pre (type $preopens)))
  (core module $libc
    (memory (export "memory") 1)
    (global $heap (mut i32) (i32.const 32768))
    (func (export "realloc") (param i32 i32 i32 i32) (result i32)
      (local $p i32)
      (local.set $p (i32.and (i32.add (global.get $heap) (i32.sub (local.get 2) (i32.const 1)))
                             (i32.sub (i32.const 0) (local.get 2))))
      (global.set $heap (i32.add (local.get $p) (local.get 3)))
      (local.get $p)))
  (core instance $libc (instantiate $libc))
  (core func $getenv (canon lower (func $env "get-environment")
    (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (core func $getdirs (canon lower (func $pre "get-directories")
    (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (core module $m
    (import "libc" "memory" (memory 1))
    (import "host" "getenv" (func $getenv (param i32)))
    (import "host" "getdirs" (func $getdirs (param i32)))
    (data (i32.const 3000) "not empty")
    (func (export "init") (param i32 i32) (result i32)
      (call $getenv (i32.const 100))
      (call $getdirs (i32.const 108))
      (if (i32.or (i32.load (i32.const 104)) (i32.load (i32.const 112)))
        (then
          (i32.store8 (i32.const 0) (i32.const 1))
          (i32.store (i32.const 4) (i32.const 3000))
          (i32.store (i32.const 8) (i32.const 9))
          (return (i32.const 0))))
      (i32.store8 (i32.const 0) (i32.const 0)) (i32.const 0))
    (func (export "run") (param i32 i32 i32 i32) (result i32)
      (i32.store8 (i32.const 16) (i32.const 0))
      (i32.store (i32.const 20) (i32.const 0))
      (i32.store (i32.const 24) (i32.const 0))
      (i32.const 16)))
  (core instance $i (instantiate $m
    (with "libc" (instance $libc))
    (with "host" (instance (export "getenv" (func $getenv)) (export "getdirs" (func $getdirs))))))
  (func (export "init") (param "config" string) (result (result (error string)))
    (canon lift (core func $i "init") (memory (core memory $libc "memory"))
      (realloc (core func $libc "realloc"))))
  (func (export "run") (param "call" string)
    (param "inputs" (list (tuple string string (list u8))))
    (result (result (list (tuple string string (list u8))) (error string)))
    (canon lift (core func $i "run") (memory (core memory $libc "memory"))
      (realloc (core func $libc "realloc"))))
)"#;
    let mut node = prepare_wat("sandbox", text, json!({})).unwrap();
    assert_eq!(node.run(value(&[]), &CancelToken::new()).unwrap(), vec![]);
}

#[test]
fn the_pool_bounds_live_transforms() {
    let runner = WasmRunner::new(RunnerOptions {
        cache_dir: None,
        slots: 1,
        ..RunnerOptions::default()
    });
    let text = component(1, &format!("{OK_INIT}\n{ECHO_RUN}"));
    let first = prepare_wasm_on(&runner, "slot-1", text.as_bytes(), json!({})).unwrap();
    let err = prepare_wasm_on(&runner, "slot-2", text.as_bytes(), json!({}))
        .err()
        .unwrap();
    assert_eq!(err.kind, TransformErrorKind::Runtime);
    assert!(err.message.starts_with("it failed: "), "{err}");
    drop(first);
    prepare_wasm_on(&runner, "slot-3", text.as_bytes(), json!({})).unwrap();
}

#[test]
fn a_node_that_cannot_restart_after_a_trap_says_so() {
    // A trap frees the node's slot; another node takes it, so the first
    // can't start a new instance on its next call.
    let runner = WasmRunner::new(RunnerOptions {
        cache_dir: None,
        slots: 1,
        ..RunnerOptions::default()
    });
    let trapping = component(
        1,
        &format!(
            r#"{OK_INIT}
  (func (export "run") (param i32 i32 i32 i32) (result i32) unreachable)"#
        ),
    );
    let mut first = prepare_wasm_on(&runner, "restart-1", trapping.as_bytes(), json!({})).unwrap();
    assert_eq!(
        first.run(value(&[]), &CancelToken::new()).unwrap_err().kind,
        TransformErrorKind::Runtime
    );
    let echo = component(1, &format!("{OK_INIT}\n{ECHO_RUN}"));
    let _second = prepare_wasm_on(&runner, "restart-2", echo.as_bytes(), json!({})).unwrap();
    let err = first.run(value(&[]), &CancelToken::new()).unwrap_err();
    assert_eq!(err.kind, TransformErrorKind::Runtime);
    assert!(err.message.starts_with("it failed: "), "{err}");
}

// ── The world check ──────────────────────────────────────────────────────────

/// The component text with a `run` export of type `func(x: u32)`.
fn with_wrong_run() -> String {
    let text = component(1, &format!("{OK_INIT}\n{ECHO_RUN}"));
    let start = text.rfind(r#"(func (export "run")"#).unwrap();
    let head = text.get(..start).unwrap();
    format!(
        r#"{head}(core module $m2 (func (export "run") (param i32)))
  (core instance $i2 (instantiate $m2))
  (func (export "run") (param "x" u32)
    (canon lift (core func $i2 "run"))))"#
    )
}

#[test]
fn a_run_of_the_wrong_type_is_named() {
    let err = prepare_wat("wrong-run", &with_wrong_run(), json!({}))
        .err()
        .unwrap();
    assert_eq!(
        err,
        error(
            TransformErrorKind::Interface,
            &format!(
                "t.wasm isn't a pipeui transform: the component exports `run` as `func(x: u32)`, \
                 but pipeui:transform@0.1.0 has `run: {}`",
                world::RUN_TYPE
            )
        )
    );
}

#[test]
fn a_missing_export_is_named() {
    let text = component(1, &format!("{OK_INIT}\n{ECHO_RUN}"));
    let start = text.rfind(r#"(func (export "run")"#).unwrap();
    let text = format!("{})", text.get(..start).unwrap());
    let err = prepare_wat("no-run", &text, json!({})).err().unwrap();
    assert_eq!(
        err.message,
        format!(
            "t.wasm isn't a pipeui transform: the component doesn't export `run`; \
             pipeui:transform@0.1.0 needs `run: {}`",
            world::RUN_TYPE
        )
    );
}

#[test]
fn an_export_that_isnt_a_function_is_named() {
    let text = component(1, &format!("{OK_INIT}\n{ECHO_RUN}"));
    let start = text.rfind(r#"(func (export "init")"#).unwrap();
    let text = format!(
        r#"{}(export "init" (core module $m))
  (func (export "init2"){}"#,
        text.get(..start).unwrap(),
        text.get(start + r#"(func (export "init")"#.len()..)
            .unwrap()
    );
    let err = prepare_wat("module-init", &text, json!({})).err().unwrap();
    assert_eq!(
        err.message,
        format!(
            "t.wasm isn't a pipeui transform: the component exports `init` as `module`, \
             but pipeui:transform@0.1.0 has `init: {}`",
            world::INIT_TYPE
        )
    );
}

#[test]
fn an_unknown_import_is_named() {
    let text = component(1, &format!("{OK_INIT}\n{ECHO_RUN}")).replacen(
        "(component\n",
        "(component\n  (import \"fetch\" (func (param \"url\" string)))\n",
        1,
    );
    let err = prepare_wat("fetch", &text, json!({})).err().unwrap();
    assert_eq!(
        err.message,
        "t.wasm isn't a pipeui transform: the component imports `fetch`, which \
         pipeui:transform@0.1.0 doesn't provide; a transform may import only `log` and WASI 0.2 interfaces"
    );
}

#[test]
fn a_log_import_of_the_wrong_type_is_named() {
    let text = format!(
        r#"(component
  (import "log" (func (param "message" string) (result u8)))
  (core module $m {OK_INIT} {ECHO_RUN} (memory (export "memory") 1))
  (core instance $i (instantiate $m))
)"#
    );
    let err = prepare_wat("bad-log", &text, json!({})).err().unwrap();
    assert_eq!(
        err.message,
        format!(
            "t.wasm isn't a pipeui transform: the component imports `log` as \
             `func(message: string) -> u8`, but pipeui:transform@0.1.0 has `log: {}`",
            world::LOG_TYPE
        )
    );
}

#[test]
fn an_unprovided_wasi_interface_fails_to_link() {
    let text = component(1, &format!("{OK_INIT}\n{ECHO_RUN}")).replacen(
        "(component\n",
        "(component\n  (import \"wasi:nothing/here@0.2.0\" (instance (export \"f\" (func))))\n",
        1,
    );
    let err = prepare_wat("wasi-nothing", &text, json!({})).err().unwrap();
    assert_eq!(err.kind, TransformErrorKind::Interface);
    assert!(
        err.message
            .starts_with("t.wasm isn't a pipeui transform: it can't be linked: "),
        "{err}"
    );
}

#[test]
fn a_core_module_is_not_a_component() {
    let err = prepare_wat("core", "(module)", json!({})).err().unwrap();
    assert_eq!(err.kind, TransformErrorKind::Interface);
    assert!(
        err.message
            .starts_with("t.wasm isn't a pipeui transform: it isn't a WebAssembly component"),
        "{err}"
    );
}

/// A component whose `run` sleeps through WASI for `nanos`, as a guest
/// does (sleeping again after an early wake), with `subscribe-duration`
/// (or, with `instant`, `subscribe-instant`) and `pollable.block`.
fn sleeper(nanos: u64, instant: bool) -> String {
    let (subscribe, until) = if instant {
        ("subscribe-instant", "(local.get $end)")
    } else {
        (
            "subscribe-duration",
            "(i64.sub (local.get $end) (call $now))",
        )
    };
    format!(
        r#"(component
  (import "log" (func $log (param "level" u8) (param "message" string)))
  (type $poll-types (instance
    (export "pollable" (type $p (sub resource)))
    (type $b (borrow $p))
    (export "[method]pollable.block" (func (param "self" $b)))))
  (import "wasi:io/poll@0.2.0" (instance $poll (type $poll-types)))
  (alias export $poll "pollable" (type $pollable))
  (type $clock-types (instance
    (alias outer 1 $pollable (type $p))
    (type $own (own $p))
    (export "now" (func (result u64)))
    (export "{subscribe}" (func (param "when" u64) (result $own)))))
  (import "wasi:clocks/monotonic-clock@0.2.0" (instance $clock (type $clock-types)))
  (core module $libc
    (memory (export "memory") 1)
    (func (export "realloc") (param i32 i32 i32 i32) (result i32) (i32.const 32768)))
  (core instance $libc (instantiate $libc))
  (core func $now (canon lower (func $clock "now")))
  (core func $subscribe (canon lower (func $clock "{subscribe}")))
  (core func $block (canon lower (func $poll "[method]pollable.block")))
  (core module $m
    (import "host" "now" (func $now (result i64)))
    (import "host" "subscribe" (func $subscribe (param i64) (result i32)))
    (import "host" "block" (func $block (param i32)))
    (import "libc" "memory" (memory 1))
    {OK_INIT}
    (func (export "run") (param i32 i32 i32 i32) (result i32)
      (local $end i64)
      (local.set $end (i64.add (call $now) (i64.const {nanos})))
      (loop $wait
        (call $block (call $subscribe {until}))
        (br_if $wait (i64.lt_u (call $now) (local.get $end))))
      (i32.store8 (i32.const 16) (i32.const 0))
      (i32.store (i32.const 20) (i32.const 0))
      (i32.store (i32.const 24) (i32.const 0))
      (i32.const 16)))
  (core instance $i (instantiate $m
    (with "libc" (instance $libc))
    (with "host" (instance
      (export "now" (func $now))
      (export "subscribe" (func $subscribe))
      (export "block" (func $block))))))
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

/// Run `node` once on another thread, giving up after 10 s.
fn run_within_10s(
    mut node: Box<dyn Transform>,
    cancel: CancelToken,
) -> Result<Vec<Named>, TransformError> {
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let result = node.run(value(&[]), &cancel);
        drop(send.send(result));
    });
    receive
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the call returned within 10 s")
}

#[test]
fn a_wasi_sleep_cannot_outlast_the_time_limit() {
    // A minute's sleep, either way of asking for one, still stops at 50 ms.
    for (node, instant) in [("sleep-duration", false), ("sleep-instant", true)] {
        let text = sleeper(60_000_000_000, instant);
        let node = prepare_wat(node, &text, json!({"limits": {"time_ms": 50}})).unwrap();
        let err = run_within_10s(node, CancelToken::new()).unwrap_err();
        assert_eq!(
            err,
            error(
                TransformErrorKind::Timeout,
                "it ran past its time limit of 50 ms"
            )
        );
    }
}

#[test]
fn a_wasi_sleep_is_cancelled_at_the_next_tick() {
    let text = sleeper(60_000_000_000, false);
    let def = json!({"limits": {"time_ms": 30_000}});
    let node = prepare_wat("sleep-cancel", &text, def).unwrap();
    let cancel = CancelToken::new();
    let remote = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(30));
        remote.cancel();
    });
    let started = std::time::Instant::now();
    let err = run_within_10s(node, cancel).unwrap_err();
    assert_eq!(
        err,
        error(TransformErrorKind::Cancelled, "it was cancelled")
    );
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
}

#[test]
fn a_short_wasi_sleep_completes() {
    let node = prepare_wat("sleep-short", &sleeper(1_000_000, false), json!({})).unwrap();
    assert_eq!(run_within_10s(node, CancelToken::new()).unwrap(), vec![]);
}

#[test]
fn memory_limits_count_every_memory_in_the_store() {
    // Two extra memories of 20 pages each fit the 2 MiB (32 page) limit one
    // at a time, but not together.
    let text = component(1, &format!("{OK_INIT}\n{ECHO_RUN}")).replacen(
        "(core instance $libc (instantiate $libc))",
        "(core instance $libc (instantiate $libc))
  (core module $extra (memory (export \"m\") 20))
  (core instance (instantiate $extra))
  (core instance (instantiate $extra))",
        1,
    );
    let def = json!({"limits": {"memory_mb": 2}});
    let err = prepare_wat("big-memories", &text, def).err().unwrap();
    assert_eq!(
        err,
        error(
            TransformErrorKind::Memory,
            "it needed more than its memory limit of 2 MiB"
        )
    );
}

#[test]
fn a_store_holds_a_bounded_number_of_memories() {
    // Empty memories cost no bytes, but each takes a slot from the pool
    // every transform shares.
    let extra = "\n  (core instance (instantiate $extra))".repeat(node::MAX_MEMORIES);
    let module = "(core module $extra (memory (export \"m\") 0))";
    let text = component(1, &format!("{OK_INIT}\n{ECHO_RUN}")).replacen(
        "(core instance $libc (instantiate $libc))",
        &format!("(core instance $libc (instantiate $libc))\n  {module}{extra}"),
        1,
    );
    let err = prepare_wat("many-memories", &text, json!({}))
        .err()
        .unwrap();
    assert_eq!(err.kind, TransformErrorKind::Runtime);
    assert!(err.message.starts_with("it failed: "), "{err}");
}
