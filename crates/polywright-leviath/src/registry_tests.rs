//! Tests for the sidecar registry: its place, its entries, the process
//! lookups and the sweep, against a scripted machine and, for the lookups,
//! the real one.

use std::io::ErrorKind;
use std::sync::Arc;

use super::*;
use crate::host::SystemHost;
use crate::mock_tests::{FakeHost, FakeSpawner, error, failed, ok};
use crate::spawn::ProcessSpawner;

const T: Duration = Duration::from_secs(30);

/// The `ps` arguments that look `pid` up.
fn ps(pid: u32) -> String {
    format!("-o command= -p {pid}")
}

/// The PowerShell arguments that look `pid` up.
fn cim(pid: u32) -> String {
    format!(
        "-NoProfile -NonInteractive -Command $p = Get-CimInstance Win32_Process -Filter \
         'ProcessId={pid}'; if ($p) {{ 'alive:' + $p.CommandLine }} else {{ 'gone' }}"
    )
}

/// A Unix-like host whose own pid is 1.
fn unix() -> FakeHost {
    FakeHost {
        os: "linux",
        pid: 1,
        ..FakeHost::default()
    }
}

fn entry(owner_pid: u32, serve_pid: u32) -> Entry {
    Entry {
        owner_pid,
        serve_pid,
        port: Some(5123),
        started_at: 1_700_000_000,
    }
}

const SIDECAR: &str = "/Users/u/.cargo/bin/lev serve --host 127.0.0.1 --port 0 --name pw-todo-1a2b";

#[test]
fn the_registry_lives_in_the_local_data_dir() {
    let host = FakeHost {
        os: "macos",
        home: Some(PathBuf::from("/Users/u")),
        ..FakeHost::default()
    };
    assert_eq!(
        dir(&host),
        Some(PathBuf::from(
            "/Users/u/Library/Application Support/dev.polywright.app/sidecars"
        ))
    );
    assert_eq!(dir(&FakeHost::plain()), None);
}

#[test]
fn now_is_after_2023_and_ports_read_from_urls() {
    assert!(now() > 1_700_000_000);
    assert_eq!(port_of("http://127.0.0.1:53124"), Some(53124));
    assert_eq!(port_of("http://127.0.0.1:53124/"), Some(53124));
    assert_eq!(port_of("http://127.0.0.1:x"), None);
    assert_eq!(port_of("nowhere"), None);
}

#[test]
fn entries_are_saved_whole_and_removed() {
    let root = tempfile::tempdir().expect("temp dir");
    let dir = root.path().join("a").join("sidecars");
    let path = save(&dir, &entry(10, 20)).expect("saved");
    assert_eq!(path, dir.join("20.json"));
    let text = std::fs::read_to_string(&path).expect("read");
    assert_eq!(
        serde_json::from_str::<Entry>(&text).expect("an entry"),
        entry(10, 20)
    );
    assert!(!dir.join("20.json.partial").exists());
    // Saving again replaces it.
    let mut listening = entry(10, 20);
    listening.port = None;
    save(&dir, &listening).expect("saved again");
    let text = std::fs::read_to_string(&path).expect("read");
    assert!(text.contains("\"port\":null"), "{text}");
    remove(&path);
    assert!(!path.exists());
    // Removing what is gone is fine.
    remove(&path);
}

#[test]
fn saving_fails_cleanly_at_every_step() {
    let root = tempfile::tempdir().expect("temp dir");
    // The directory cannot be made: a file is in the way.
    let file = root.path().join("file");
    std::fs::write(&file, "x").expect("write");
    assert!(save(&file.join("sidecars"), &entry(1, 2)).is_err());
    // The partial file cannot be written: a directory is in the way.
    let dir = root.path().join("d1");
    std::fs::create_dir_all(dir.join("2.json.partial")).expect("dir");
    assert!(save(&dir, &entry(1, 2)).is_err());
    // It cannot be renamed into place: a directory with something in it is
    // in the way.
    let dir = root.path().join("d2");
    std::fs::create_dir_all(dir.join("2.json").join("inside")).expect("dir");
    assert!(save(&dir, &entry(1, 2)).is_err());
}

#[test]
fn sidecars_are_told_by_their_command_line() {
    assert!(is_sidecar(SIDECAR));
    assert!(is_sidecar(
        "\"C:\\Program Files\\lev\\LEV.EXE\" serve --name pw-x --port 0"
    ));
    assert!(!is_sidecar("/usr/local/bin/lev daemon run"));
    assert!(!is_sidecar("lev serve --name mine"));
    assert!(!is_sidecar(""));
}

#[tokio::test]
async fn processes_are_looked_up_with_ps() {
    let spawner = FakeSpawner::default();
    spawner
        .on(&ps(7), ok(&format!("{SIDECAR}\n")))
        .on(&ps(8), failed("", ""))
        .on(&ps(9), error(ErrorKind::NotFound));
    let host = unix();
    assert_eq!(
        process(7, &host, &spawner, T).await,
        Proc::Alive(SIDECAR.into())
    );
    assert_eq!(process(8, &host, &spawner, T).await, Proc::Gone);
    assert_eq!(process(9, &host, &spawner, T).await, Proc::Unknown);
}

#[tokio::test]
async fn processes_are_looked_up_with_powershell_on_windows() {
    let spawner = FakeSpawner::default();
    spawner
        .on(&cim(7), ok("alive:lev.exe serve --name pw-x\r\n"))
        .on(&cim(8), ok("gone\r\n"))
        .on(&cim(9), ok("Get-CimInstance : Access denied"))
        .on(&cim(10), failed("", "no"))
        .on(&cim(11), error(ErrorKind::NotFound));
    let host = FakeHost::plain();
    assert_eq!(
        process(7, &host, &spawner, T).await,
        Proc::Alive("lev.exe serve --name pw-x".into())
    );
    assert_eq!(process(8, &host, &spawner, T).await, Proc::Gone);
    for pid in [9, 10, 11] {
        assert_eq!(process(pid, &host, &spawner, T).await, Proc::Unknown);
    }
}

#[tokio::test]
async fn kills_use_the_system_s_own_tool() {
    let spawner = FakeSpawner::default();
    spawner
        .on("-KILL 7", ok(""))
        .on("-KILL 8", failed("", "no such process"))
        .on("-KILL 9", error(ErrorKind::NotFound))
        .on("/PID 7 /T /F", ok("SUCCESS"));
    assert!(kill(7, &unix(), &spawner, T).await);
    assert!(!kill(8, &unix(), &spawner, T).await);
    assert!(!kill(9, &unix(), &spawner, T).await);
    assert!(kill(7, &FakeHost::plain(), &spawner, T).await);
    let calls = spawner.calls.lock().expect("calls").clone();
    assert_eq!(calls[0].program, "kill");
    assert_eq!(calls[3].program, "taskkill");
}

/// This test binary, re-run as a child that sleeps or exits at once (see
/// `spawn::tests::child_main`).
fn child(mode: &str) -> ProcessSpec {
    let exe = std::env::current_exe().expect("test binary");
    let mut spec = ProcessSpec::new(
        exe.as_os_str(),
        &["--exact", "spawn::tests::child_main", "--test-threads=1"],
    );
    spec.env = vec![("PWL_CHILD".into(), mode.into())];
    spec
}

#[tokio::test]
async fn the_real_machine_answers_lookups_and_kills() {
    let host = SystemHost;
    let spawner = ProcessSpawner::default();
    let me = process(std::process::id(), &host, &spawner, T).await;
    assert!(
        format!("{me:?}").contains("polywright_leviath"),
        "this process: {me:?}"
    );
    // A process that ran and is gone.
    let done = spawner.spawn(&child("fail")).expect("spawned");
    let pid = done.child.id().expect("a pid");
    done.child.wait().await;
    assert_eq!(process(pid, &host, &spawner, T).await, Proc::Gone);
    // A process that is killed by pid.
    let sleeping = spawner.spawn(&child("sleep")).expect("spawned");
    let pid = sleeping.child.id().expect("a pid");
    assert!(kill(pid, &host, &spawner, T).await);
    tokio::time::timeout(T, sleeping.child.wait())
        .await
        .expect("it stopped");
}

/// Write `entries` into a fresh registry directory.
fn registry(entries: &[Entry]) -> (tempfile::TempDir, PathBuf) {
    let root = tempfile::tempdir().expect("temp dir");
    let dir = root.path().join("sidecars");
    for entry in entries {
        save(&dir, entry).expect("saved");
    }
    (root, dir)
}

#[tokio::test]
async fn a_sweep_of_no_registry_does_nothing() {
    let root = tempfile::tempdir().expect("temp dir");
    let spawner = FakeSpawner::default();
    sweep(&root.path().join("missing"), &unix(), &spawner, T).await;
    assert!(spawner.args().is_empty());
}

#[tokio::test]
async fn a_sweep_stops_only_the_sidecars_of_dead_owners() {
    let _t = polywright_testkit::tracing_guard();
    let (_root, dir) = registry(&[
        // Ours: left alone.
        entry(1, 100),
        // Its owner lives, or cannot be asked about: left alone.
        entry(2, 200),
        entry(3, 300),
        // Its owner died and it is still a sidecar: killed and dropped.
        entry(4, 400),
        // As 400, but the kill fails: kept for the next sweep.
        entry(5, 500),
        // Its pid went to something else: dropped, not killed.
        entry(6, 600),
        // It exited already: dropped.
        entry(7, 700),
        // It cannot be asked about: kept.
        entry(8, 800),
    ]);
    std::fs::write(dir.join("junk.json"), "{ not an entry").expect("write");
    std::fs::write(dir.join("notes.txt"), "kept").expect("write");
    let spawner = Arc::new(FakeSpawner::default());
    spawner
        .on(&ps(2), ok("/Applications/PolyWright.app/polywright open ."))
        .on(&ps(3), error(ErrorKind::PermissionDenied));
    for owner in [4, 5, 6, 7, 8] {
        spawner.on(&ps(owner), failed("", ""));
    }
    spawner
        .on(&ps(400), ok(SIDECAR))
        .on(&ps(500), ok(SIDECAR))
        .on(&ps(600), ok("/usr/bin/vim notes.txt"))
        .on(&ps(700), failed("", ""))
        .on(&ps(800), error(ErrorKind::PermissionDenied))
        .on("-KILL 400", ok(""))
        .on("-KILL 500", failed("", "not permitted"));
    sweep(&dir, &unix(), spawner.as_ref(), T).await;
    let mut left: Vec<String> = std::fs::read_dir(&dir)
        .expect("listing")
        .map(|item| {
            item.expect("item")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    left.sort();
    assert_eq!(
        left,
        [
            "100.json",
            "200.json",
            "300.json",
            "500.json",
            "800.json",
            "notes.txt"
        ]
    );
    let kills: Vec<String> = spawner
        .args()
        .into_iter()
        .filter(|args| args.starts_with("-KILL"))
        .collect();
    assert_eq!(kills, ["-KILL 400", "-KILL 500"]);
    // Our own entry was never looked up.
    assert!(!spawner.args().contains(&ps(1)));
}
