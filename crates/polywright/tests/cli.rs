//! End-to-end tests of the real `polywright` binary.
//!
//! Each test spawns the built executable with every per-user directory
//! pointed into a temp dir and the log variables removed, so nothing reads or
//! writes the developer's real settings. Only headless commands run here:
//! `open`, `new`, or the bare binary, would open a window and hang CI.
//!
//! `chat`, `setup` and `key` reach the real service (the OS keychain,
//! Leviath, Meta's API), so only what they do before starting it runs here:
//! their help, and the refusals. Their behaviour against a scripted service
//! is tested through `Host`'s seams in the library's unit tests.

use std::path::Path;
use std::process::{Command, Output, Stdio};

use polywright_testkit::TempProject;

/// The per-user directories eframe and the OS might consult.
const HOME_VARS: [&str; 6] = [
    "HOME",
    "USERPROFILE",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "APPDATA",
    "LOCALAPPDATA",
];

fn polywright(home: &Path, args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_polywright"));
    command
        .args(args)
        .stdin(Stdio::null())
        .env_remove("POLYWRIGHT_LOG")
        .env_remove("RUST_LOG");
    for var in HOME_VARS {
        command.env(var, home);
    }
    command.output().expect("run the polywright binary")
}

fn run(args: &[&str]) -> Output {
    let home = tempfile::tempdir().unwrap();
    polywright(home.path(), args)
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

fn sample() -> TempProject {
    TempProject::named("todo-web")
        .with_file("index.html", "<!doctype html>")
        .with_file("app.js", "")
        .with_dir("assets")
}

fn path_arg(path: &Path) -> &str {
    path.to_str().expect("temp paths are Unicode")
}

#[test]
fn version_prints_the_crate_version() {
    let output = run(&["--version"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout(&output),
        format!("polywright {}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn help_lists_the_commands() {
    let output = run(&["--help"]);
    assert_eq!(output.status.code(), Some(0));
    let text = stdout(&output);
    for needle in [
        "Usage: polywright",
        "open",
        "new",
        "chat",
        "info",
        "setup",
        "key",
        "--log <FILTER>",
        "--debug-ui",
    ] {
        assert!(text.contains(needle), "missing {needle:?} in:\n{text}");
    }
}

#[test]
fn every_new_command_has_help() {
    for (command, needles) in [
        (
            "chat",
            &[
                "Usage: polywright chat [OPTIONS] [DIR]",
                "/answer N|TEXT",
                "/approve",
                "/land",
                "/undo",
                "/quit",
            ][..],
        ),
        (
            "setup",
            &["Usage: polywright setup [OPTIONS] [DIR]", "--json"],
        ),
        (
            "key",
            &["Usage: polywright key [OPTIONS]", "--provider", "stdin"],
        ),
        (
            "new",
            &[
                "Usage: polywright new [OPTIONS] <DIR>",
                "--exit-after-frames <N>",
                "--debug-ui",
            ],
        ),
    ] {
        let output = run(&[command, "--help"]);
        assert_eq!(output.status.code(), Some(0), "{command}");
        let text = stdout(&output);
        for needle in needles {
            assert!(
                text.contains(needle),
                "{command}: missing {needle:?} in:\n{text}"
            );
        }
    }
}

#[test]
fn key_without_a_key_on_stdin_is_a_usage_error() {
    // stdin is null: empty, and not a terminal.
    let output = run(&["key"]);
    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    assert_eq!(
        stderr(&output),
        "error: pipe exactly one API key into stdin, for example `polywright key < key.txt`\n"
    );
    assert!(output.stdout.is_empty());
}

#[test]
fn new_needs_a_folder() {
    let output = run(&["new"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("<DIR>"), "{}", stderr(&output));
}

#[test]
fn chat_and_setup_refuse_a_missing_folder_before_starting_anything() {
    let project = TempProject::new();
    let missing = project.path().join("missing");
    for command in ["chat", "setup"] {
        let output = run(&[command, path_arg(&missing)]);
        assert_eq!(output.status.code(), Some(1), "{command}");
        assert!(
            stderr(&output).trim_end().ends_with("does not exist"),
            "{command}: {}",
            stderr(&output)
        );
    }
}

#[test]
fn info_prints_a_summary() {
    let project = sample();
    let output = run(&["info", path_arg(project.path())]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let text = stdout(&output);
    assert!(text.starts_with("todo-web\n"), "{text}");
    assert!(text.contains("  .polywright/: not present"), "{text}");
    assert!(text.contains("  entries:      3\n"), "{text}");
    assert!(text.contains("    assets/\n"), "{text}");
    assert_eq!(stderr(&output), "", "the default filter is quiet");
}

#[test]
fn info_json_is_a_parseable_summary() {
    let project = sample();
    let output = run(&["info", path_arg(project.path()), "--json"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["name"], "todo-web");
    assert_eq!(value["polywright_dir"], false);
    assert_eq!(value["truncated"], false);
    assert_eq!(value["polywright_version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(
        value["entries"],
        serde_json::json!([
            { "name": "assets", "kind": "dir" },
            { "name": "app.js", "kind": "file" },
            { "name": "index.html", "kind": "file" },
        ])
    );
    let root = value["root"].as_str().unwrap();
    assert!(Path::new(root).is_absolute(), "{root}");
}

#[test]
fn debug_lines_reach_stderr_through_the_log_thread() {
    // The log thread, not the logging one, writes each line to the real
    // stderr, and the binary waits for it before exiting.
    let project = sample();
    let output = run(&[
        "--log",
        "polywright=debug",
        "info",
        path_arg(project.path()),
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let text = stderr(&output);
    assert!(text.contains("logging configured"), "{text}");
    assert!(text.contains("filter=polywright=debug"), "{text}");
}

#[test]
fn a_missing_folder_fails_with_exit_1() {
    let project = TempProject::new();
    let missing = project.path().join("missing");
    let output = run(&["info", path_arg(&missing)]);
    assert_eq!(output.status.code(), Some(1));
    let text = stderr(&output);
    assert!(text.starts_with("error: "), "{text}");
    assert!(text.trim_end().ends_with("does not exist"), "{text}");
    assert!(output.stdout.is_empty());
}

#[test]
fn an_unknown_flag_is_a_usage_error() {
    let output = run(&["--no-such-flag"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        stderr(&output).starts_with("error: unexpected argument '--no-such-flag'"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn an_invalid_log_filter_is_a_usage_error() {
    let project = sample();
    let output = run(&["--log", "polywright=loud", "info", path_arg(project.path())]);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        stderr(&output).starts_with("error: invalid log filter \"polywright=loud\" from --log"),
        "{}",
        stderr(&output)
    );
    assert!(output.stdout.is_empty());
}

#[test]
fn info_rejects_window_options() {
    let project = sample();
    let output = run(&["info", path_arg(project.path()), "--debug-ui"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        stderr(&output).starts_with("error: unexpected argument '--debug-ui'"),
        "{}",
        stderr(&output)
    );
}
