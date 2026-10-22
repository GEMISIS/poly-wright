//! Tests for the process seam, against real child processes.
//!
//! The child is this test binary itself, re-run with `--exact` on
//! [`child_main`] and told what to do through `PWL_CHILD`, so the tests need
//! no shell and behave the same on every OS.
//! They run the production factory, `polywright_core::process::command`.

use std::ffi::OsStr;
use std::io::{Read, Write};
use std::time::Duration;

use tokio::io::AsyncReadExt;

use super::*;

/// What the real child does, chosen by `PWL_CHILD`. Without it, nothing: it
/// is an ordinary passing test.
#[test]
fn child_main() {
    let Some(mode) = std::env::var_os("PWL_CHILD") else {
        return;
    };
    let mut out = std::io::stdout();
    match mode.to_string_lossy().as_ref() {
        "echo" => {
            // Canonical, as the test's side is: Windows may report a short
            // (8.3) name such as RUNNER~1 for the same folder.
            let cwd = std::env::current_dir().expect("cwd");
            writeln!(out, "MARK cwd={}", dunce_like(&cwd)).expect("write");
            let set = std::env::var("PWL_SET").unwrap_or_default();
            let removed = std::env::var("PWL_REMOVED").is_ok();
            writeln!(out, "MARK set={set} removed={removed}").expect("write");
            let mut stdin = String::new();
            let read = std::io::stdin().read_to_string(&mut stdin).expect("stdin");
            writeln!(out, "MARK stdin={read}").expect("write");
            eprintln!("MARK err");
        }
        "say" => {
            writeln!(
                out,
                "MARK set={}",
                std::env::var("PWL_SET").unwrap_or_default()
            )
            .expect("write");
            eprintln!("MARK err");
        }
        // Stops at stdin's end, as `lev serve --exit-on-stdin-eof` does.
        "eof" => {
            let mut stdin = String::new();
            let _ = std::io::stdin().read_to_string(&mut stdin);
        }
        "fail" => std::process::exit(3),
        _ => std::thread::sleep(Duration::from_secs(60)),
    }
}

/// This binary, re-run as the child in `mode`.
fn child(mode: &str) -> ProcessSpec {
    let exe = std::env::current_exe().expect("test binary");
    let mut spec = ProcessSpec::new(
        exe.as_os_str(),
        &[
            "--exact",
            "spawn::tests::child_main",
            "--nocapture",
            "--test-threads=1",
        ],
    );
    spec.env = vec![
        ("PWL_CHILD".into(), mode.into()),
        ("PWL_SET".into(), "yes".into()),
    ];
    spec
}

#[test]
fn a_spec_displays_as_its_command_line() {
    let spec = ProcessSpec::new(OsStr::new("lev"), &["daemon", "status"]);
    assert_eq!(spec.display(), "lev daemon status");
    assert_eq!(spec.cwd, None);
}

#[test]
fn the_default_spawner_builds_from_the_process_helper() {
    let spawner = ProcessSpawner::default();
    assert_eq!(
        spawner.make as usize,
        polywright_core::process::command as CommandFactory as usize
    );
}

#[tokio::test]
async fn output_runs_a_command_with_its_env_cwd_and_closed_stdin() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut spec = child("echo");
    spec.cwd = Some(dir.path().to_path_buf());
    spec.env_remove = vec!["PWL_REMOVED".into()];
    let spawner = ProcessSpawner::default();
    let output = spawner
        .output(&spec, Duration::from_secs(60))
        .await
        .expect("ran");
    assert!(output.success, "{output:?}");
    let cwd = dunce_like(dir.path());
    assert!(
        output.stdout.contains(&format!("MARK cwd={cwd}")),
        "{}",
        output.stdout
    );
    assert!(
        output.stdout.contains("MARK set=yes removed=false"),
        "{}",
        output.stdout
    );
    assert!(output.stdout.contains("MARK stdin=0"), "{}", output.stdout);
    assert!(output.stderr.contains("MARK err"), "{}", output.stderr);
}

/// The directory as the child sees it: canonical, since macOS's temp dir is
/// behind a symlink.
fn dunce_like(path: &std::path::Path) -> String {
    let canonical = std::fs::canonicalize(path).expect("canonical");
    let text = canonical.display().to_string();
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_string()
}

#[tokio::test]
async fn output_reports_failure_and_missing_programs() {
    let spawner = ProcessSpawner::default();
    let output = spawner
        .output(&child("fail"), Duration::from_secs(60))
        .await
        .expect("ran");
    assert!(!output.success);
    let missing = ProcessSpec::new(OsStr::new("/definitely/not/a/lev"), &[]);
    let error = spawner
        .output(&missing, Duration::from_secs(5))
        .await
        .expect_err("missing");
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
}

#[tokio::test]
async fn output_stops_a_command_that_takes_too_long() {
    let spawner = ProcessSpawner::default();
    let error = spawner
        .output(&child("sleep"), Duration::from_millis(300))
        .await
        .expect_err("timed out");
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    assert!(
        error.to_string().contains("took longer than 0 s"),
        "{error}"
    );
}

#[tokio::test]
async fn spawning_a_missing_program_fails() {
    let spawner = ProcessSpawner::default();
    let missing = ProcessSpec::new(OsStr::new("/definitely/not/a/lev"), &[]);
    let error = spawner.spawn(&missing).err().expect("missing");
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
}

#[tokio::test]
async fn spawn_pipes_output_and_reports_the_exit() {
    let spawner = ProcessSpawner::default();
    let mut spawned = spawner.spawn(&child("say")).expect("spawned");

    let mut stdout = String::new();
    spawned
        .stdout
        .read_to_string(&mut stdout)
        .await
        .expect("stdout");
    let mut stderr = String::new();
    spawned
        .stderr
        .read_to_string(&mut stderr)
        .await
        .expect("stderr");
    assert!(stdout.contains("MARK set=yes"), "{stdout}");
    assert!(stderr.contains("MARK err"), "{stderr}");
    let exit = spawned.child.wait().await;
    assert!(!exit.is_empty());
    // Waiting again answers at once.
    assert_eq!(spawned.child.wait().await, exit);
}

#[tokio::test]
async fn a_spawned_child_s_stdin_stays_open_until_it_is_stopped() {
    let spawner = ProcessSpawner::default();
    let spawned = spawner.spawn(&child("eof")).expect("spawned");
    // With stdin closed it would have read its end and exited at once.
    let early = tokio::time::timeout(Duration::from_millis(500), spawned.child.wait()).await;
    assert!(early.is_err(), "{early:?}");
    spawned.child.kill();
    let exit = tokio::time::timeout(Duration::from_secs(30), spawned.child.wait())
        .await
        .expect("it stopped");
    assert!(!exit.is_empty());
}

#[tokio::test]
async fn kill_stops_a_running_child_once() {
    let spawner = ProcessSpawner::default();
    let spawned = spawner.spawn(&child("sleep")).expect("spawned");
    spawned.child.kill();
    spawned.child.kill();
    let exit = tokio::time::timeout(Duration::from_secs(30), spawned.child.wait())
        .await
        .expect("it stopped");
    assert!(!exit.is_empty());
}

#[test]
fn describe_says_how_a_child_ended() {
    assert_eq!(
        describe(Err(std::io::Error::other("gone"))),
        "could not wait for it: gone"
    );
}
