//! Tests for finding `lev`.

use std::io::ErrorKind;
use std::time::Duration;

use super::*;
use crate::mock_tests::{FakeHost, FakeSpawner, error, failed, ok};

const T: Duration = Duration::from_secs(1);

/// An absolute path on every OS.
fn abs(name: &str) -> PathBuf {
    std::env::temp_dir().join("pwl-resolve").join(name)
}

fn text(path: &Path) -> String {
    path.display().to_string()
}

/// A host whose daemon pid file names pid 7.
fn with_daemon(os: &'static str) -> FakeHost {
    let mut host = FakeHost::plain();
    host.os = os;
    host.files
        .insert(PathBuf::from("/home/u/.leviath/daemon.pid"), "7\n".into());
    host
}

#[tokio::test]
async fn the_configured_lev_wins() {
    let spawner = FakeSpawner::default();
    let path = lev_path(
        Some(Path::new("/opt/lev")),
        &with_daemon("macos"),
        &spawner,
        T,
    )
    .await;
    assert_eq!(path, PathBuf::from("/opt/lev"));
    assert!(spawner.args().is_empty());
}

#[tokio::test]
async fn on_macos_the_daemon_s_own_executable_comes_first() {
    let mut host = with_daemon("macos");
    host.existing.push(abs("cargo-lev"));
    let spawner = FakeSpawner::default();
    spawner.on(
        "-o comm= -p 7",
        ok(&format!("{}\n", text(&abs("cargo-lev")))),
    );
    let path = lev_path(None, &host, &spawner, T).await;
    assert_eq!(path, abs("cargo-lev"));
    let calls = spawner.calls.lock().expect("calls").clone();
    assert_eq!(calls[0].program, "/bin/ps");
}

#[tokio::test]
async fn on_linux_the_daemon_s_exe_link_is_read_even_once_replaced() {
    let mut host = with_daemon("linux");
    host.links.insert(
        PathBuf::from("/proc/7/exe"),
        PathBuf::from(format!("{} (deleted)", text(&abs("usr-lev")))),
    );
    host.existing.push(abs("usr-lev"));
    let spawner = FakeSpawner::default();
    assert_eq!(lev_path(None, &host, &spawner, T).await, abs("usr-lev"));
    host.links
        .insert(PathBuf::from("/proc/7/exe"), abs("usr-lev"));
    assert_eq!(lev_path(None, &host, &spawner, T).await, abs("usr-lev"));
}

#[tokio::test]
async fn a_daemon_that_cannot_be_read_falls_back_to_plain_lev() {
    let spawner = FakeSpawner::default();
    // No home and no LEVIATH_HOME: no pid file to read.
    assert_eq!(
        lev_path(None, &FakeHost::default(), &spawner, T).await,
        PathBuf::from("lev")
    );
    // No pid file.
    let mut host = FakeHost::plain();
    host.os = "macos";
    assert_eq!(
        lev_path(None, &host, &spawner, T).await,
        PathBuf::from("lev")
    );
    // A pid file that is not a number.
    host.files
        .insert(PathBuf::from("/home/u/.leviath/daemon.pid"), "x".into());
    assert_eq!(
        lev_path(None, &host, &spawner, T).await,
        PathBuf::from("lev")
    );
    // Another OS: no lookup at all.
    assert_eq!(
        lev_path(None, &with_daemon("windows"), &spawner, T).await,
        PathBuf::from("lev")
    );
    // Linux, with no such process.
    assert_eq!(
        lev_path(None, &with_daemon("linux"), &spawner, T).await,
        PathBuf::from("lev")
    );
}

#[tokio::test]
async fn a_dead_or_missing_daemon_executable_is_skipped() {
    let spawner = FakeSpawner::default();
    spawner
        .on("-o comm= -p 7", failed("", "no such process"))
        .on("-o comm= -p 7", error(ErrorKind::NotFound))
        .on("-o comm= -p 7", ok("lev\n"))
        .on("-o comm= -p 7", ok(&format!("{}\n", text(&abs("gone")))));
    let host = with_daemon("macos");
    for _ in 0..4 {
        assert_eq!(
            lev_path(None, &host, &spawner, T).await,
            PathBuf::from("lev")
        );
    }
}

#[tokio::test]
async fn the_login_shell_s_lev_comes_next() {
    let mut host = FakeHost::plain();
    host.vars.insert("SHELL".into(), "/bin/zsh".into());
    host.existing.push(abs("brew-lev"));
    let spawner = FakeSpawner::default();
    spawner.on(
        "-l -c command -v lev",
        ok(&format!("Welcome!\n{}\nbye\n", text(&abs("brew-lev")))),
    );
    assert_eq!(lev_path(None, &host, &spawner, T).await, abs("brew-lev"));
    let calls = spawner.calls.lock().expect("calls").clone();
    assert_eq!(calls[0].program, "/bin/zsh");
    assert_eq!(calls[0].cwd, Some(PathBuf::from("/home/u")));
}

#[tokio::test]
async fn a_login_shell_that_finds_nothing_falls_back_to_plain_lev() {
    let mut host = FakeHost::plain();
    host.vars.insert("SHELL".into(), "/bin/zsh".into());
    let spawner = FakeSpawner::default();
    spawner
        .on("-l -c command -v lev", error(ErrorKind::TimedOut))
        .on("-l -c command -v lev", failed(&text(&abs("brew-lev")), ""))
        .on("-l -c command -v lev", ok("lev: not found\n"))
        .on("-l -c command -v lev", ok(&text(&abs("missing"))));
    for _ in 0..4 {
        // The last one names a path that does not exist.
        assert_eq!(
            lev_path(None, &host, &spawner, T).await,
            PathBuf::from("lev")
        );
    }
}
