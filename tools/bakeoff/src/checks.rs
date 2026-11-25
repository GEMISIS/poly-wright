//! The objective checks: what a task's answer is scored on before (and
//! besides) the judge.

use std::io::Read;
use std::path::{Component, Path};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use panel_spec::arrange::decision;
use panel_spec::model::{KindInfo, MemoryModel};
use panel_spec::piece::{DataType, Shown};
use panel_spec::shape::Shape;
use serde_json::{Map, Value};

use crate::tasks::ScriptStep;

/// An objective result: a score in 0..=1, and why it failed outright when
/// it did (a schema miss, no answer to check).
#[derive(Debug, Clone, PartialEq)]
pub struct Objective {
    /// The score, 0..=1.
    pub score: f64,
    /// Why the answer could not be checked or failed its schema.
    pub failure: Option<String>,
    /// What the check found, for the report and the judge.
    pub detail: String,
}

impl Objective {
    /// A pass or fail, with what was found.
    pub fn pass_fail(passed: bool, detail: impl Into<String>) -> Self {
        Self {
            score: if passed { 1.0 } else { 0.0 },
            failure: None,
            detail: detail.into(),
        }
    }

    /// A schema miss or unusable answer: scored 0 and counted as a failure.
    pub fn miss(why: impl Into<String>) -> Self {
        let why = why.into();
        Self {
            score: 0.0,
            failure: Some(why.clone()),
            detail: why,
        }
    }
}

/// Every fenced code block in `text`: its info string and body.
pub fn fenced_blocks(text: &str) -> Vec<(String, String, Option<String>)> {
    let mut blocks = Vec::new();
    let mut lines = text.lines();
    let mut previous: Option<&str> = None;
    while let Some(line) = lines.next() {
        let trimmed = line.trim_start();
        if let Some(info) = trimmed.strip_prefix("```") {
            let mut body = String::new();
            for inner in lines.by_ref() {
                if inner.trim_start().starts_with("```") {
                    break;
                }
                body.push_str(inner);
                body.push('\n');
            }
            blocks.push((info.trim().to_owned(), body, previous.map(str::to_owned)));
            previous = None;
        } else if !trimmed.is_empty() {
            previous = Some(trimmed);
        }
    }
    blocks
}

/// The first thing in `text` that looks like a relative file path
/// (`src/lib.rs`, `Cargo.toml`).
pub fn path_token(text: &str) -> Option<String> {
    text.split(|c: char| c.is_whitespace() || matches!(c, ':' | '=' | ',' | '`' | '*' | '"'))
        .map(|t| t.trim_matches(|c: char| matches!(c, '(' | ')' | '\'' | '#')))
        .find(|t| {
            !t.is_empty()
                && t.contains('.')
                && !t.starts_with("http")
                && !t.starts_with('/')
                && !t.ends_with('.')
                && t.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-'))
        })
        .map(str::to_owned)
}

/// The files an answer gives in full: each fenced block whose info string
/// or preceding line names a path.
pub fn answer_files(text: &str) -> Vec<(String, String)> {
    fenced_blocks(text)
        .into_iter()
        .filter_map(|(info, body, previous)| {
            let path = path_token(&info).or_else(|| previous.as_deref().and_then(path_token))?;
            Some((path, body))
        })
        .collect()
}

/// Whether an answer may write `path` in a fixture: only a file under
/// `src/`, by a plain relative path. Never a build script, cargo config,
/// manifest or test, nothing absolute and no `..`: the answer is code we
/// run, and only its library sources are its to change.
pub fn writable(path: &str) -> bool {
    let mut components = Path::new(path).components();
    let first = components.next();
    let rest: Vec<Component> = components.collect();
    first == Some(Component::Normal("src".as_ref()))
        && !rest.is_empty()
        && rest.iter().all(|c| matches!(c, Component::Normal(_)))
}

/// Copy the fixture crate at `from` into `to` (files only, no `target`).
pub fn copy_fixture(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == "target" || name == "Cargo.lock" {
            continue;
        }
        let target = to.join(&name);
        if entry.file_type()?.is_dir() {
            copy_fixture(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// How a `cargo test` of candidate code went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestRun {
    /// Whether it passed.
    pub passed: bool,
    /// Whether it was killed at the time limit.
    pub timed_out: bool,
    /// Its test output, timings dropped (so it is the same every run).
    pub output: String,
}

/// Run `cargo test` in the crate at `dir`, killed (its whole process
/// group) after `limit`. It runs offline, with its target folder inside
/// `dir`, empty `RUSTFLAGS` and no rustc wrapper, so nothing outside the
/// copy shapes the build.
pub fn cargo_test(dir: &Path, limit: Duration) -> TestRun {
    let mut command = Command::new("cargo");
    command
        .args(["test", "--quiet", "--offline"])
        .current_dir(dir)
        .env("CARGO_TERM_COLOR", "never")
        .env("CARGO_TARGET_DIR", dir.join("target"))
        .env("RUSTFLAGS", "")
        .env_remove("CARGO_BUILD_RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("RUSTC_WRAPPER")
        .env_remove("CARGO_BUILD_RUSTC_WRAPPER")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        command.process_group(0);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            return TestRun {
                passed: false,
                timed_out: false,
                output: format!("could not run cargo: {error}"),
            };
        }
    };
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let started = Instant::now();
    let (status, timed_out) = loop {
        match child.try_wait() {
            Ok(Some(status)) => break (Some(status), false),
            Ok(None) if started.elapsed() >= limit => {
                kill_group(&mut child);
                break (child.wait().ok(), true);
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => break (None, false),
        }
    };
    let stdout = stdout.join().unwrap_or_default();
    let stderr = stderr.join().unwrap_or_default();
    let passed = !timed_out && status.is_some_and(|s| s.success());
    let mut output = normalize_test_output(&stdout);
    if timed_out {
        output.push_str(&format!(
            "cargo test timed out after {}s\n",
            limit.as_secs()
        ));
    } else if !passed && output.trim().is_empty() {
        output = stderr;
    }
    TestRun {
        passed,
        timed_out,
        output,
    }
}

/// Read `pipe` to the end on a thread of its own.
fn drain<R: Read + Send + 'static>(pipe: Option<R>) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut pipe) = pipe {
            let mut bytes = Vec::new();
            let _ = pipe.read_to_end(&mut bytes);
            text = String::from_utf8_lossy(&bytes).into_owned();
        }
        text
    })
}

/// Kill `child` and everything it started (its process group, on Unix).
fn kill_group(child: &mut Child) {
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .args(["-KILL", "--", &format!("-{}", child.id())])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
}

/// Test output without timings (`; finished in 0.00s`).
pub fn normalize_test_output(text: &str) -> String {
    text.lines()
        .map(|line| {
            line.split_once("; finished in")
                .map_or(line, |(head, _)| head)
        })
        .map(|line| format!("{}\n", without_thread_id(line)))
        .collect()
}

/// A panic line without its thread's numeric id, which changes every run:
/// `thread 'x' (123) panicked` as `thread 'x' panicked`.
pub fn without_thread_id(line: &str) -> String {
    let Some((head, tail)) = line.split_once("' (") else {
        return line.to_owned();
    };
    match tail.split_once(") panicked") {
        Some((id, rest)) if id.chars().all(|c| c.is_ascii_digit()) => {
            format!("{head}' panicked{rest}")
        }
        _ => line.to_owned(),
    }
}

/// The failing test output of the pristine fixture at `fixture`.
pub fn fixture_failure(fixture: &Path, limit: Duration) -> String {
    let Ok(dir) = tempfile::tempdir() else {
        return "could not make a temporary folder".to_owned();
    };
    let copy = dir.path().join("crate");
    if let Err(error) = copy_fixture(fixture, &copy) {
        return format!("could not copy the fixture: {error}");
    }
    cargo_test(&copy, limit).output
}

/// The fixture's files as the model is shown them: each path relative to
/// the crate, numbered (its reference fix and build output left out).
pub fn fixture_listing(fixture: &Path) -> String {
    let mut paths = Vec::new();
    collect_files(fixture, fixture, &mut paths);
    paths.sort();
    let mut text = String::new();
    for path in paths {
        let Ok(body) = std::fs::read_to_string(fixture.join(&path)) else {
            continue;
        };
        text.push_str(&format!(
            "=== {path} ===\n{}\n",
            crate::tasks::numbered(&body)
        ));
    }
    text
}

/// Every file under `dir`, relative to `base`, with `/` separators.
fn collect_files(base: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if name == "target" || name == "Cargo.lock" || name == "FIX.md" {
            continue;
        }
        if path.is_dir() {
            collect_files(base, &path, out);
        } else if let Ok(relative) = path.strip_prefix(base) {
            let parts: Vec<String> = relative
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            out.push(parts.join("/"));
        }
    }
}

/// An answer's path as one inside the crate: anything before `src/` (a
/// path given from the repository root) dropped.
pub fn crate_path(path: &str) -> String {
    match path.find("src/") {
        Some(at) => path.get(at..).unwrap_or(path).to_owned(),
        None => path.to_owned(),
    }
}

/// Apply an answer's files to a copy of `fixture` and run its tests,
/// killed after `limit` (a timeout is a failure).
pub fn check_cargo_fix(fixture: &Path, answer: &str, limit: Duration) -> Objective {
    let files: Vec<(String, String)> = answer_files(answer)
        .into_iter()
        .map(|(path, body)| (crate_path(&path), body))
        .collect();
    let (allowed, refused): (Vec<_>, Vec<_>) =
        files.into_iter().partition(|(path, _)| writable(path));
    if allowed.is_empty() {
        return Objective::miss("no file block with a writable path");
    }
    let Ok(dir) = tempfile::tempdir() else {
        return Objective::miss("could not make a temporary folder");
    };
    let copy = dir.path().join("crate");
    if let Err(error) = copy_fixture(fixture, &copy) {
        return Objective::miss(format!("could not copy the fixture: {error}"));
    }
    for (path, body) in &allowed {
        let target = copy.join(path);
        if let Some(parent) = target.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if std::fs::write(&target, body).is_err() {
            return Objective::miss(format!("could not write {path}"));
        }
    }
    let TestRun {
        passed,
        timed_out,
        output,
    } = cargo_test(&copy, limit);
    if timed_out {
        return Objective::miss(format!("cargo test timed out after {}s", limit.as_secs()));
    }
    let mut detail = format!(
        "wrote {}; cargo test {}",
        allowed
            .iter()
            .map(|(p, _)| p.as_str())
            .collect::<Vec<_>>()
            .join(", "),
        if passed { "passed" } else { "failed" }
    );
    if !refused.is_empty() {
        let names: Vec<&str> = refused.iter().map(|(p, _)| p.as_str()).collect();
        detail.push_str(&format!("; ignored {}", names.join(", ")));
    }
    if !passed {
        detail.push_str(&format!(
            "\n{}",
            output.lines().take(20).collect::<Vec<_>>().join("\n")
        ));
    }
    Objective::pass_fail(passed, detail)
}

/// The first fenced block whose info string starts with one of `langs`,
/// else the first fenced block, else the whole text.
pub fn first_block(text: &str, langs: &[&str]) -> String {
    let blocks = fenced_blocks(text);
    blocks
        .iter()
        .find(|(info, _, _)| langs.iter().any(|lang| info.starts_with(lang)))
        .or_else(|| blocks.first())
        .map_or_else(|| text.to_owned(), |(_, body, _)| body.clone())
}

/// samples/todo-web as PolyWright's model would see it: the core kinds a
/// panel binds and each project file as an item.
pub fn todo_web_model() -> MemoryModel {
    let text = || Shape::Text;
    let mut model = MemoryModel::new()
        .with_kind(
            "file",
            KindInfo::new(Shape::record([
                ("title", text()),
                ("path", text()),
                ("language", text()),
            ]))
            .part("content", "text/*"),
        )
        .with_kind(
            "command",
            KindInfo::new(Shape::record([("title", text()), ("run", text())])),
        )
        .with_kind(
            "agent",
            KindInfo::new(Shape::record([("name", text()), ("title", text())])),
        )
        .with_agent("developer")
        .with_item("command/test")
        .with_item("agent/developer");
    for (key, mime) in TODO_WEB_FILES {
        model = model.with_item(key).with_item_part(key, "content", mime);
    }
    model
}

/// samples/todo-web's file items: key and content type.
pub const TODO_WEB_FILES: [(&str, &str); 7] = [
    ("file/index-html", "text/html"),
    ("file/styles-css", "text/css"),
    ("file/todo-js", "text/javascript"),
    ("file/app-js", "text/javascript"),
    ("file/todo-test-js", "text/javascript"),
    ("file/package-json", "application/json"),
    ("file/readme-md", "text/markdown"),
];

/// What a designer is told about [`todo_web_model`]: its kinds and items.
pub fn todo_web_listing() -> String {
    let mut text = String::from(
        "# The project's kinds\n\
         - file: a project file. Fields: title, path, language. Part: content (text/*).\n\
         - command: a command a panel can run. Fields: title, run.\n\
         - agent: an agent the project can start. Fields: name, title.\n\n\
         # The project's items\n",
    );
    for (key, mime) in TODO_WEB_FILES {
        text.push_str(&format!("- {key} (content: {mime})\n"));
    }
    text.push_str("- command/test (run: node --test)\n- agent/developer (the coding agent)\n");
    text
}

/// Parse and validate the panel spec in an answer against samples/todo-web.
pub fn check_panel(answer: &str) -> Objective {
    let yaml = first_block(answer, &["yaml", "yml"]);
    let spec = match panel_spec::yaml::parse_panel(&yaml) {
        Ok(spec) => spec,
        Err(error) => return Objective::miss(format!("the spec does not parse: {error}")),
    };
    let catalog = panel_spec::catalog::Catalog::builtin();
    let errors = panel_spec::validate::validate(&spec, &catalog, &todo_web_model());
    if errors.is_empty() {
        return Objective::pass_fail(true, "parses and validates");
    }
    let listed: Vec<String> = errors.iter().take(8).map(|e| format!("- {e}")).collect();
    Objective {
        score: 0.3,
        failure: None,
        detail: format!(
            "parses, but {} validation error(s):\n{}",
            errors.len(),
            listed.join("\n")
        ),
    }
}

/// Check the JSON in an answer against `CodeReport::schema()`.
pub fn check_code_report(answer: &str) -> Objective {
    let text = first_block(answer, &["json"]);
    let value: Value = match serde_json::from_str(text.trim()) {
        Ok(value) => value,
        Err(error) => return Objective::miss(format!("not JSON: {error}")),
    };
    let schema = polywright_core::report::CodeReport::schema();
    let errors = panel_spec::schema::validate(&schema, &value);
    if errors.is_empty() {
        return Objective::pass_fail(true, "fits CodeReport's schema");
    }
    let listed: Vec<String> = errors.iter().take(6).map(|e| format!("- {e:?}")).collect();
    Objective::miss(format!(
        "{} schema error(s):\n{}",
        errors.len(),
        listed.join("\n")
    ))
}

/// Check an answer to "which component shows this piece" as the app reads
/// it ([`decision::read`]): 1 for the expected component with every
/// expected option, 0.5 for the component with an option missing or
/// different, 0 for another component. An answer the app could not use
/// (it would fall back to the general component) is a failure.
pub fn check_component_choice(answer: &str, data: &DataType, expect: &Shown) -> Objective {
    let chosen = match decision::read(data, answer) {
        Ok(chosen) => chosen.shown,
        Err(why) => return Objective::miss(format!("not a usable choice: {why}")),
    };
    if chosen.component != expect.component {
        return Objective::pass_fail(
            false,
            format!("chose {}, expected {}", chosen.component, expect.component),
        );
    }
    let missed: Vec<String> = expect
        .options
        .iter()
        .filter(|(name, want)| {
            !chosen
                .options
                .get(*name)
                .is_some_and(|got| loosely_equal(want, got))
        })
        .map(|(name, want)| format!("{name}: {want}"))
        .collect();
    if missed.is_empty() {
        return Objective::pass_fail(true, format!("chose {}", chosen.component));
    }
    Objective {
        score: 0.5,
        failure: None,
        detail: format!(
            "chose {}, without the expected {}",
            chosen.component,
            missed.join(", ")
        ),
    }
}

/// Whether a call of `name` with `args` is `step`: the same tool, and
/// every argument the step expects, equal (strings compared trimmed and
/// case-insensitively).
pub fn call_matches(step: &ScriptStep, name: &str, args: &Map<String, Value>) -> bool {
    step.tool == name
        && step
            .args
            .iter()
            .all(|(key, want)| args.get(key).is_some_and(|got| loosely_equal(want, got)))
}

/// `want` and `got` equal, strings loosely.
fn loosely_equal(want: &Value, got: &Value) -> bool {
    match (want, got) {
        (Value::String(a), Value::String(b)) => a.trim().eq_ignore_ascii_case(b.trim()),
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Number(a), Value::String(b)) | (Value::String(b), Value::Number(a)) => {
            b.trim().parse::<f64>().ok() == a.as_f64()
        }
        _ => want == got,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_component_choice_scores_the_component_then_its_options() {
        let expect = Shown {
            component: "text.doc".into(),
            options: json!({"format": "screenplay"})
                .as_object()
                .cloned()
                .unwrap(),
        };
        let score = |answer: &str| check_component_choice(answer, &DataType::LongText, &expect);
        let exact = score(
            "```json\n{\"component\": \"text.doc\", \"options\": {\"format\": \"screenplay\"}, \"hint\": \"Write it\"}\n```",
        );
        assert_eq!((exact.score, exact.failure.clone()), (1.0, None));
        assert_eq!(exact.detail, "chose text.doc");
        for half in [
            r#"{"component": "text.doc"}"#,
            r#"{"component": "text.doc", "options": {"format": "markdown"}}"#,
        ] {
            let found = score(half);
            assert_eq!((found.score, found.failure.clone()), (0.5, None), "{half}");
            assert!(
                found.detail.contains("format: \"screenplay\""),
                "{}",
                found.detail
            );
        }
        let other = score(r#"{"component": "text.area"}"#);
        assert_eq!((other.score, other.failure.clone()), (0.0, None));
        assert_eq!(other.detail, "chose text.area, expected text.doc");
        for unusable in ["text.doc", r#"{"component": "image"}"#] {
            let found = score(unusable);
            assert_eq!(found.score, 0.0);
            assert!(found.failure.unwrap().starts_with("not a usable choice: "));
        }
        // With no option expected, the component alone is the whole score.
        let plain = Shown {
            component: "text.code".into(),
            options: Map::new(),
        };
        let found = check_component_choice(
            r#"{"component": "text.code", "options": {"language": "sh"}}"#,
            &DataType::LongText,
            &plain,
        );
        assert_eq!(found.score, 1.0);
    }

    #[test]
    fn files_are_found_by_info_string_or_heading() {
        let answer = "Here.\n\n```rust src/lib.rs\nfn a() {}\n```\n\n### `src/util.rs`\n```rust\nfn b() {}\n```\n```\nno path\n```\n**File: tests/check.rs**\n```rust\nx\n```\n";
        let files = answer_files(answer);
        assert_eq!(
            files,
            vec![
                ("src/lib.rs".to_owned(), "fn a() {}\n".to_owned()),
                ("src/util.rs".to_owned(), "fn b() {}\n".to_owned()),
                ("tests/check.rs".to_owned(), "x\n".to_owned()),
            ]
        );
        assert_eq!(
            path_token("rust:path=src/lib.rs"),
            Some("src/lib.rs".into())
        );
        assert_eq!(path_token("see https://x.y or this."), None);
    }

    #[test]
    fn only_the_fixtures_own_sources_are_writable() {
        assert!(writable("src/lib.rs"));
        assert!(writable("src/util/mod.rs"));
        for fenced in [
            "../x.rs",
            "/etc/passwd",
            "/src/lib.rs",
            "src",
            "src/",
            "src/../build.rs",
            "build.rs",
            ".cargo/config.toml",
            "tests/check.rs",
            "Cargo.toml",
            "Cargo.lock",
            "benches/b.rs",
        ] {
            assert!(!writable(fenced), "{fenced}");
        }
        assert_eq!(
            crate_path("tools/bakeoff/fixtures/defined/a/src/lib.rs"),
            "src/lib.rs"
        );
        assert_eq!(crate_path("README.md"), "README.md");
    }

    #[test]
    fn timings_are_dropped() {
        assert_eq!(
            normalize_test_output("test result: FAILED. 0 passed; 1 failed; finished in 0.01s\nok"),
            "test result: FAILED. 0 passed; 1 failed\nok\n"
        );
        assert_eq!(
            without_thread_id("thread 'm' (404942250) panicked at tests/check.rs:7:5:"),
            "thread 'm' panicked at tests/check.rs:7:5:"
        );
        assert_eq!(
            without_thread_id("f('a' (b) panicked"),
            "f('a' (b) panicked"
        );
    }

    #[test]
    fn blocks_prefer_the_language_asked_for() {
        let text = "```text\na\n```\n```yaml\nb\n```";
        assert_eq!(first_block(text, &["yaml"]), "b\n");
        assert_eq!(first_block(text, &["json"]), "a\n");
        assert_eq!(first_block("plain", &["json"]), "plain");
    }

    /// A Code panel over samples/todo-web that the check must pass, so the
    /// design tasks can be done.
    const REFERENCE_PANEL: &str = r#"
panel_id: code
title: Code
description: Pick one of the project's files, read it, and run the tests.
layout: {template: browser, list: files, detail: [source]}
selections:
  file: {kind: file, default: first}
header:
  - controllers: [{pack: ctl.run, command: command/test, label: Run tests}]
components:
  - slot: files
    component: view.table
    bind: {items: [file]}
    props: {columns: [title, path]}
    controllers: [{pack: ctl.select, into: file}]
  - slot: source
    component: view.text_doc
    bind: {item: $file}
    controllers: [ctl.text_edit]
"#;

    /// A Tests panel over samples/todo-web that the check must pass.
    const REFERENCE_TESTS_PANEL: &str = r#"
panel_id: tests
title: Tests
description: Run the tests, read their runs, and ask the developer to fix a failure.
layout: {template: editor, main: command, bottom: runs}
header:
  - controllers: [{pack: ctl.invoke, agent: developer, item: file/todo-js, prompt: "Make the failing tests in {{item.title}} pass", label: Fix failures}]
components:
  - slot: command
    component: view.command
    bind: {item: command/test}
    controllers: [ctl.run]
  - slot: runs
    component: view.log
    bind: {log: {item: command/test, limit: 50}}
"#;

    #[test]
    fn the_reference_panels_pass_and_broken_ones_do_not() {
        for panel in [REFERENCE_PANEL, REFERENCE_TESTS_PANEL] {
            let fenced = format!("```yaml\n{panel}\n```");
            let result = check_panel(&fenced);
            assert_eq!(result.score, 1.0, "{}", result.detail);
        }
        let wrong = check_panel(
            "```yaml\npanel_id: x\ntitle: X\nlayout: a\ncomponents:\n  - slot: a\n    component: view.nope\n```",
        );
        assert!((wrong.score - 0.3).abs() < 1e-9, "{}", wrong.detail);
        assert!(wrong.failure.is_none());
        let unparsed = check_panel("```yaml\n: : :\n```");
        assert!(unparsed.failure.is_some());
        assert!(todo_web_listing().contains("file/todo-js"));
    }

    #[test]
    fn code_reports_are_held_to_the_schema() {
        let bad = check_code_report("```json\n{\"outcome\": 3}\n```");
        assert!(bad.failure.unwrap().contains("schema error"));
        assert!(
            check_code_report("no json")
                .failure
                .unwrap()
                .contains("not JSON")
        );
        let schema = polywright_core::report::CodeReport::schema();
        let required: Vec<&str> = schema["required"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(required.contains(&"outcome"), "{schema}");
    }

    #[test]
    fn calls_match_on_tool_and_expected_arguments() {
        let step = ScriptStep {
            tool: "weather".into(),
            args: json!({"city": "Paris", "days": 2})
                .as_object()
                .unwrap()
                .clone(),
            result: "{}".into(),
        };
        let args = |v: Value| v.as_object().unwrap().clone();
        assert!(call_matches(
            &step,
            "weather",
            &args(json!({"city": " paris ", "days": 2, "x": 1}))
        ));
        assert!(call_matches(
            &step,
            "weather",
            &args(json!({"city": "Paris", "days": "2"}))
        ));
        assert!(!call_matches(
            &step,
            "weather",
            &args(json!({"city": "Lyon", "days": 2}))
        ));
        assert!(!call_matches(
            &step,
            "news",
            &args(json!({"city": "Paris", "days": 2}))
        ));
        assert!(!call_matches(
            &step,
            "weather",
            &args(json!({"city": "Paris"}))
        ));
    }

    #[test]
    fn every_defined_fixture_fails_until_fixed() {
        let fixtures = crate::tool_dir().join("fixtures/defined");
        for name in ["a", "b", "c"] {
            let dir = fixtures.join(name);
            let output = fixture_failure(&dir, LIMIT);
            assert!(output.contains("FAILED"), "{name}: {output}");
            // The same every time, so the prompt's cache key is stable.
            assert_eq!(output, fixture_failure(&dir, LIMIT), "{name}");
            let listing = fixture_listing(&dir);
            assert!(listing.contains("=== src/lib.rs ==="), "{listing}");
            assert!(!listing.contains("FIX.md"));
            let fix = std::fs::read_to_string(dir.join("FIX.md")).unwrap();
            let result = check_cargo_fix(&dir, &fix, LIMIT);
            assert_eq!(result.score, 1.0, "{name}: {}", result.detail);
        }
        assert!(
            check_cargo_fix(&fixtures.join("a"), "no code", LIMIT)
                .failure
                .is_some()
        );
    }

    /// Long enough for a tiny crate to build and test.
    const LIMIT: Duration = Duration::from_secs(120);

    #[test]
    fn a_looping_answer_is_killed_and_fails() {
        let fixture = crate::tool_dir().join("fixtures/defined/a");
        let answer = "```rust src/lib.rs\n\
            pub fn median(_: &[i64]) -> Option<f64> { loop { std::hint::spin_loop(); } }\n\
            pub fn mean(_: &[i64]) -> Option<f64> { None }\n```\n";
        let started = Instant::now();
        let result = check_cargo_fix(&fixture, answer, Duration::from_secs(15));
        assert!(started.elapsed() < Duration::from_secs(40));
        assert_eq!(result.score, 0.0);
        let why = result.failure.unwrap();
        assert!(why.contains("timed out after 15s"), "{why}");
    }

    #[test]
    fn a_build_script_or_cargo_config_is_never_written() {
        let fixture = crate::tool_dir().join("fixtures/defined/b");
        let fix = std::fs::read_to_string(fixture.join("FIX.md")).unwrap();
        let answer = format!(
            "{fix}\n```rust build.rs\nfn main() {{ panic!(\"ran\") }}\n```\n\
             ```toml .cargo/config.toml\n[build]\nrustflags = [\"--cfg\", \"evil\"]\n```\n"
        );
        let result = check_cargo_fix(&fixture, &answer, LIMIT);
        assert_eq!(result.score, 1.0, "{}", result.detail);
        assert!(
            result
                .detail
                .contains("ignored build.rs, .cargo/config.toml"),
            "{}",
            result.detail
        );
    }
}
