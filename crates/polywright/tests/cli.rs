//! End-to-end tests of the real `polywright` binary.
//!
//! Each test spawns the built executable with every per-user directory
//! pointed into a temp dir and the log variables removed, so nothing reads or
//! writes the developer's real settings. Only headless commands run here:
//! `open`, or the bare binary, would open a window and hang CI.

use std::path::Path;
use std::process::{Command, Output};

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
        "info",
        "--log <FILTER>",
        "--debug-ui",
    ] {
        assert!(text.contains(needle), "missing {needle:?} in:\n{text}");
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
