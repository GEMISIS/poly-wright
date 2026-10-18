//! Integration tests for the `xtask` binary: spawn it and check its exit
//! codes and output, end to end through `main` and `dispatch`.

use std::path::Path;
use std::process::Command;

/// Run the compiled `xtask` from `dir` and return (success, stdout, stderr).
fn run_xtask_in(dir: &Path, args: &[&str]) -> (bool, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("spawning the xtask binary");
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// The workspace root: xtask's parent directory.
fn workspace_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask sits under the workspace root")
}

#[test]
fn help_lists_every_command() {
    for spelling in [&[][..], &["help"], &["--help"], &["-h"]] {
        let (ok, stdout, _) = run_xtask_in(workspace_root(), spelling);
        assert!(ok, "{spelling:?} should exit 0");
        assert!(stdout.contains("Usage: cargo xtask"), "{stdout}");
        for command in ["coverage", "structure", "version", "debug"] {
            assert!(stdout.contains(command), "{command} missing from {stdout}");
        }
    }
}

#[test]
fn an_unknown_command_exits_nonzero_and_names_itself() {
    let (ok, _, stderr) = run_xtask_in(workspace_root(), &["frobnicate"]);
    assert!(!ok, "an unknown command should fail");
    assert!(stderr.contains("unknown command `frobnicate`"), "{stderr}");
}

#[test]
fn a_bad_argument_exits_nonzero() {
    let (ok, _, stderr) = run_xtask_in(workspace_root(), &["structure", "--bogus"]);
    assert!(!ok);
    assert!(stderr.contains("--bogus"), "{stderr}");
}

#[test]
fn structure_passes_on_the_real_workspace() {
    let (ok, stdout, stderr) = run_xtask_in(workspace_root(), &["structure"]);
    assert!(ok, "structure failed on the real tree:\n{stdout}\n{stderr}");
    assert!(stdout.starts_with("structure: "), "{stdout}");
}

#[test]
fn structure_list_prints_every_counted_file() {
    let (ok, stdout, _) = run_xtask_in(workspace_root(), &["structure", "--list"]);
    assert!(ok);
    assert!(stdout.contains("xtask/src/structure.rs"), "{stdout}");
    assert!(
        !stdout.contains("xtask/tests/integration.rs"),
        "test files are not counted: {stdout}"
    );
}

#[test]
fn structure_outside_a_workspace_fails_clearly() {
    let dir = tempfile::tempdir().expect("creating a tempdir");
    let (ok, _, stderr) = run_xtask_in(dir.path(), &["structure"]);
    assert!(!ok, "structure should fail where there is no workspace");
    assert!(stderr.contains("crates"), "{stderr}");
}
