//! Tests for the short-lived settings server, against a fake `lev serve` and
//! the mock sidecar.

use std::io::ErrorKind;

use serde_json::json;

use super::*;
use crate::mock_tests::{
    FakeHost, FakeSpawner, Rig, SpawnScript, args_of, data, failed, fast, ok, process,
};

fn parts(rig: &Rig) -> LeviathParts {
    rig.parts(fast())
}

fn lev() -> Option<&'static Path> {
    Some(Path::new("/opt/lev"))
}

fn unavailable(error: Result<AdminSession, BackendError>) -> String {
    match error {
        Err(BackendError::Unavailable(text)) => text,
        Err(other) => format!("not unavailable: {other:?}"),
        Ok(_) => "it opened".into(),
    }
}

#[tokio::test]
async fn a_session_runs_lev_serve_with_admin_rights_and_closes_it() {
    let rig = Rig::new(false).await;
    let handle = rig.serve();
    let session = AdminSession::open(lev(), &parts(&rig), "w 1")
        .await
        .map_err(|e| format!("{e:?}"))
        .expect("open");
    assert_eq!(session.client().endpoint().url, rig.mock.url);
    let token = session.client().endpoint().token.expose().to_string();
    assert_eq!(token.len(), 64);
    let calls = rig.spawner.calls.lock().expect("calls").clone();
    let serve = calls.last().expect("serve").clone();
    assert_eq!(
        args_of(&serve),
        "serve --host 127.0.0.1 --port 0 --name pw-admin-w-1 --allow-admin"
    );
    assert!(
        serve
            .env
            .contains(&("LEVIATH_API_TOKEN".into(), token.into()))
    );
    assert_eq!(
        rig.mock.requests("PolywrightProbe")[0].auth,
        Some(format!(
            "Bearer {}",
            session.client().endpoint().token.expose()
        ))
    );
    session.close().await;
    assert!(handle.child.killed());
}

#[tokio::test]
async fn a_session_is_written_down_while_it_runs() {
    let home = tempfile::tempdir().expect("home");
    let rig = Rig::new(false).await;
    let _handle = rig.serve();
    let parts = LeviathParts {
        host: Arc::new(FakeHost {
            os: "macos",
            home: Some(home.path().to_path_buf()),
            pid: 77,
            ..FakeHost::default()
        }),
        spawner: rig.spawner.clone(),
        timings: fast(),
    };
    let session = AdminSession::open(lev(), &parts, "w").await.expect("open");
    let dir = registry::dir(parts.host.as_ref()).expect("a registry");
    let entries: Vec<_> = std::fs::read_dir(&dir).expect("dir").collect();
    assert_eq!(entries.len(), 1);
    let path = session.entry.clone().expect("written down");
    let entry: Entry =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("entry")).expect("an entry");
    assert_eq!(
        (entry.owner_pid, entry.port),
        (77, registry::port_of(&rig.mock.url))
    );
    session.close().await;
    assert!(!path.exists(), "taken away once it exited");
}

#[tokio::test]
async fn a_stopped_daemon_is_started_first() {
    let rig = Rig::new(false).await;
    let spawner = Arc::new(FakeSpawner::default());
    spawner
        .on("--version", ok("lev 0.6.4"))
        .on("daemon status", ok("daemon not running"))
        .on("daemon start", ok("started"));
    let rig = Rig {
        mock: rig.mock,
        spawner,
    };
    let _handle = rig.serve();
    let session = AdminSession::open(lev(), &parts(&rig), "w")
        .await
        .expect("open");
    assert_eq!(rig.spawner.args()[2], "daemon start");
    assert!(
        !rig.spawner
            .args()
            .iter()
            .any(|args| args.starts_with("doctor")),
        "a Leviath with no provider still gets a settings server"
    );
    session.close().await;
    // One that will not start stops the session before any serve.
    let spawner = Arc::new(FakeSpawner::default());
    spawner
        .on("--version", ok("lev 0.6.4"))
        .on("daemon status", ok("daemon not running"))
        .on("daemon start", failed("", "no"));
    let rig = Rig {
        mock: rig.mock,
        spawner,
    };
    let text = unavailable(AdminSession::open(lev(), &parts(&rig), "w").await);
    assert!(text.contains("daemon would not start"), "{text}");
}

#[tokio::test]
async fn a_failed_preflight_token_or_spawn_is_reported() {
    let rig = Rig::new(false).await;
    let spawner = Arc::new(FakeSpawner::default());
    spawner.on("--version", failed("", "broken"));
    let broken = Rig {
        mock: rig.mock.clone(),
        spawner,
    };
    let text = unavailable(AdminSession::open(lev(), &parts(&broken), "w").await);
    assert!(text.contains("lev --version"), "{text}");

    let mut no_entropy = parts(&rig);
    no_entropy.host = Arc::new(FakeHost {
        random_fails: true,
        ..FakeHost::plain()
    });
    let text = unavailable(AdminSession::open(lev(), &no_entropy, "w").await);
    assert!(text.contains("could not make a token"), "{text}");

    rig.spawner
        .spawn_next(SpawnScript::Fail(ErrorKind::PermissionDenied));
    let text = unavailable(AdminSession::open(lev(), &parts(&rig), "w").await);
    assert!(text.contains("could not start `lev serve`"), "{text}");
}

#[tokio::test]
async fn a_server_that_never_gets_ready_says_why() {
    let rig = Rig::new(false).await;
    let (script, mut handle) = process(&["not ready"], &["Error: --allow-admin is unknown"]);
    rig.spawner.spawn_next(script);
    handle.exit("exit status: 2");
    let text = unavailable(AdminSession::open(lev(), &parts(&rig), "w").await);
    assert_eq!(
        text,
        "Leviath's API server for settings (lev serve --allow-admin) did not start: Error: \
         --allow-admin is unknown"
    );
    assert!(handle.child.killed());

    // Silent past the ready deadline.
    let (script, handle) = process(&[], &[]);
    rig.spawner.spawn_next(script);
    let mut slow = parts(&rig);
    slow.timings.ready = Duration::from_millis(30);
    let text = unavailable(AdminSession::open(lev(), &slow, "w").await);
    assert!(text.contains("did not start"), "{text}");
    assert!(handle.child.killed());
}

#[tokio::test]
async fn a_reading_server_has_no_admin_rights_and_needs_the_daemon_running() {
    let rig = Rig::new(false).await;
    let handle = rig.serve();
    let session = AdminSession::open_reader(lev(), &parts(&rig), "w")
        .await
        .map_err(|e| format!("{e:?}"))
        .expect("open");
    let calls = rig.spawner.calls.lock().expect("calls").clone();
    assert_eq!(
        args_of(calls.last().expect("serve")),
        "serve --host 127.0.0.1 --port 0 --name pw-read-w"
    );
    session.close().await;
    assert!(handle.child.killed());

    let (script, mut handle) = process(&["not ready"], &["Error: no"]);
    rig.spawner.spawn_next(script);
    handle.exit("exit status: 2");
    let text = unavailable(AdminSession::open_reader(lev(), &parts(&rig), "w").await);
    assert_eq!(
        text,
        "Leviath's API server for settings (lev serve) did not start: Error: no"
    );

    let spawner = Arc::new(FakeSpawner::default());
    spawner
        .on("--version", ok("lev 0.6.4"))
        .on("daemon status", ok("daemon not running"));
    let stopped = Rig {
        mock: rig.mock,
        spawner,
    };
    let text = unavailable(AdminSession::open_reader(lev(), &parts(&stopped), "w").await);
    assert_eq!(text, DAEMON_STOPPED);
    assert_eq!(stopped.spawner.args().len(), 2, "nothing was started");
}

#[tokio::test]
async fn a_server_whose_probe_fails_is_closed() {
    let rig = Rig::new(false).await;
    let mock = crate::mock_tests::Mock::start().await;
    mock.on(
        "PolywrightProbe",
        data(json!({
            "config": { "server": { "apiVersion": "0.6.4", "capabilities": ["graphql"] } },
            "daemon": { "reachable": false, "version": null, "build": null, "restartAdvised": null },
        })),
    );
    let rig = Rig {
        mock,
        spawner: rig.spawner,
    };
    let handle = rig.serve();
    let text = unavailable(AdminSession::open(lev(), &parts(&rig), "w").await);
    assert!(text.contains("cannot reach the Leviath daemon"), "{text}");
    assert!(handle.child.killed());
}

#[tokio::test]
async fn a_server_that_will_not_stop_is_left_for_the_next_sweep() {
    let _t = polywright_testkit::tracing_guard();
    let rig = Rig::new(false).await;
    let handle = rig.serve();
    let mut quick = parts(&rig);
    quick.timings.grace = Duration::from_millis(20);
    let session = AdminSession::open(lev(), &quick, "w").await.expect("open");
    handle.child.ignore_kills();
    session.close().await;
    assert!(handle.child.killed());
}

#[tokio::test]
async fn dropping_a_session_kills_its_server() {
    let rig = Rig::new(false).await;
    let handle = rig.serve();
    let session = AdminSession::open(lev(), &parts(&rig), "w")
        .await
        .expect("open");
    drop(session);
    assert!(handle.child.killed());
}
