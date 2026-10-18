//! Tests for the sidecar: start-up, readiness, the probe, restarts and
//! shutdown, against a fake `lev serve` and the mock sidecar.

use std::io::ErrorKind;
use std::path::PathBuf;

use super::*;
use crate::mock_tests::{
    FakeHost, Rig, SpawnScript, data, eventually, failed, fast, gql_error, ok, process,
};
use crate::ops::{ConfigInfo, DaemonInfo, ServerInfo};

fn is_up(sidecar: &Sidecar) -> bool {
    matches!(sidecar.phase(), Phase::Up(_))
}

fn is_failed(sidecar: &Sidecar) -> bool {
    matches!(sidecar.phase(), Phase::Failed(_))
}

#[tokio::test]
async fn a_sidecar_starts_once_and_reports_its_version() {
    let _t = polywright_testkit::tracing_guard();
    let rig = Rig::new(true).await;
    let mut handle = rig.serve();
    let sidecar = Sidecar::new(rig.ctx(fast()));
    assert!(matches!(sidecar.phase(), Phase::Idle));
    let live = sidecar
        .ensure()
        .await
        .map_err(|s| format!("{s:?}"))
        .expect("up");
    assert_eq!(live.version, "lev 0.6.4");
    let endpoint = live.client.endpoint().clone();
    assert_eq!(endpoint.url, rig.mock.url);
    assert!(endpoint.subscriptions);
    assert_eq!(endpoint.token.expose().len(), 64);
    // The probe carried the token.
    let probe = rig.mock.requests("PolywrightProbe");
    assert_eq!(
        probe[0].auth,
        Some(format!("Bearer {}", endpoint.token.expose()))
    );
    // The serve command, with the token in its environment only.
    let calls = rig.spawner.calls.lock().expect("calls").clone();
    let serve = calls.last().expect("serve").clone();
    assert_eq!(
        crate::mock_tests::args_of(&serve),
        "serve --host 127.0.0.1 --port 0 --name pw-w-1 --request-timeout-secs 330 --workdir-root /p"
    );
    assert!(!crate::mock_tests::args_of(&serve).contains(endpoint.token.expose()));
    assert!(
        serve
            .env
            .contains(&("LEVIATH_API_TOKEN".into(), endpoint.token.expose().into()))
    );
    assert!(
        serve
            .env
            .contains(&("LEVIATH_SKIP_DOTENV".into(), "1".into()))
    );
    assert!(serve.env.contains(&("NO_COLOR".into(), "1".into())));
    assert_eq!(serve.cwd, Some(PathBuf::from("/home/u")));
    // A second ensure reuses it.
    let again = sidecar
        .ensure()
        .await
        .map_err(|s| format!("{s:?}"))
        .expect("up");
    assert!(Arc::ptr_eq(&live, &again));
    assert_eq!(rig.spawner.args().len(), 4);
    // Output after the ready line is drained to its end.
    handle.say("more output").await;
    handle.stdout = None;
    tokio::time::sleep(Duration::from_millis(20)).await;
    // Stopping kills it, and nothing starts again.
    sidecar.stop();
    assert!(handle.child.killed());
    assert!(matches!(sidecar.phase(), Phase::Shutdown));
    assert_eq!(sidecar.ensure().await.err(), Some(shutting_down()));
    assert!(sidecar.tail.text().contains("leviath: loading models"));
}

#[tokio::test]
async fn a_stopped_daemon_is_started_first_without_the_token() {
    let rig = Rig::new(false).await;
    let spawner = Arc::new(crate::mock_tests::FakeSpawner::default());
    spawner
        .on("--version", ok("lev 0.6.4"))
        .on("daemon status", ok("daemon not running"))
        .on("doctor --offline --json", ok(crate::mock_tests::DOCTOR_OK))
        .on("daemon start", ok("started"));
    let rig = Rig {
        mock: rig.mock,
        spawner,
    };
    let _handle = rig.serve();
    let sidecar = Sidecar::new(rig.ctx(fast()));
    let live = sidecar
        .ensure()
        .await
        .map_err(|s| format!("{s:?}"))
        .expect("up");
    assert!(!live.client.endpoint().subscriptions);
    assert_eq!(
        rig.spawner.args()[3],
        "daemon start",
        "{:?}",
        rig.spawner.args()
    );
    sidecar.stop();
}

#[tokio::test]
async fn a_daemon_that_will_not_start_stops_the_launch() {
    let rig = Rig::new(true).await;
    let spawner = Arc::new(crate::mock_tests::FakeSpawner::default());
    spawner
        .on("--version", ok("lev 0.6.4"))
        .on("daemon status", ok("daemon not running"))
        .on("doctor --offline --json", ok(crate::mock_tests::DOCTOR_OK))
        .on("daemon start", failed("", "no"));
    let rig = Rig {
        mock: rig.mock,
        spawner,
    };
    let sidecar = Sidecar::new(rig.ctx(fast()));
    assert!(sidecar.ensure().await.is_err());
    assert!(is_failed(&sidecar));
}

#[tokio::test]
async fn a_daemon_of_another_build_means_no_sidecar() {
    let rig = Rig::new(true).await;
    let spawner = Arc::new(crate::mock_tests::FakeSpawner::default());
    spawner.on("--version", ok("lev 0.6.4")).on(
        "daemon status",
        ok("daemon running (3 agents)\nbuild: 8729, older than this lev (93ed); restart\n"),
    );
    let rig = Rig {
        mock: rig.mock,
        spawner,
    };
    let sidecar = Sidecar::new(rig.ctx(fast()));
    let status = sidecar.ensure().await.err().expect("refused");
    assert!(format!("{status:?}").contains(BUILD_REMEDY), "{status:?}");
    assert!(is_failed(&sidecar));
    // No serve was started.
    assert_eq!(rig.spawner.args(), vec!["--version", "daemon status"]);
}

#[tokio::test]
async fn token_and_spawn_failures_are_reported() {
    let rig = Rig::new(true).await;
    let mut ctx = rig.ctx(fast());
    ctx.host = Arc::new(FakeHost {
        random_fails: true,
        ..FakeHost::plain()
    });
    let status = Sidecar::new(ctx).ensure().await.err();
    assert!(
        format!("{status:?}").contains("could not make a token"),
        "{status:?}"
    );
    rig.spawner
        .spawn_next(SpawnScript::Fail(ErrorKind::PermissionDenied));
    let status = Sidecar::new(rig.ctx(fast())).ensure().await.err();
    assert!(
        format!("{status:?}").contains("could not start `lev serve`"),
        "{status:?}"
    );
}

#[tokio::test]
async fn a_sidecar_that_exits_early_says_why() {
    let _t = polywright_testkit::tracing_guard();
    let rig = Rig::new(true).await;
    let (script, mut handle) = process(&["not ready"], &["Error: --workdir-root does not exist"]);
    rig.spawner.spawn_next(script);
    handle.exit("exit status: 1");
    let sidecar = Sidecar::new(rig.ctx(fast()));
    let status = sidecar.ensure().await.err().expect("failed");
    assert_eq!(
        status,
        BackendStatus::NeedsAttention {
            problem: "Leviath's API server (lev serve) stopped before it was ready: Error: \
                      --workdir-root does not exist"
                .into(),
            remedy: format!(
                "See its log at {}, and run `lev doctor --offline` in a terminal.",
                PathBuf::from("/home/u")
                    .join(".leviath")
                    .join("serve-pw-w-1.log")
                    .display()
            ),
        }
    );
    assert!(handle.child.killed());
}

#[tokio::test]
async fn a_sidecar_that_never_gets_ready_is_killed() {
    let rig = Rig::new(true).await;
    let (script, handle) = process(&[], &[]);
    rig.spawner.spawn_next(script);
    let mut timings = fast();
    timings.ready = Duration::from_millis(100);
    let mut ctx = rig.ctx(timings);
    ctx.host = Arc::new(FakeHost::default());
    let status = Sidecar::new(ctx).ensure().await.err().expect("failed");
    assert_eq!(
        status,
        BackendStatus::NeedsAttention {
            problem: "Leviath's API server (lev serve) did not start within 0 s: (it printed \
                      nothing)"
                .into(),
            remedy: "Run `lev doctor --offline` in a terminal.".into(),
        }
    );
    assert!(handle.child.killed());
}

#[tokio::test]
async fn a_sidecar_whose_probe_fails_is_killed() {
    let rig = Rig::new(true).await;
    let mock = crate::mock_tests::Mock::start().await;
    mock.on("PolywrightProbe", gql_error("INTERNAL", "boom"));
    let rig = Rig {
        mock,
        spawner: rig.spawner,
    };
    let handle = rig.serve();
    let status = Sidecar::new(rig.ctx(fast())).ensure().await.err();
    assert!(
        format!("{status:?}").contains("did not answer"),
        "{status:?}"
    );
    assert!(handle.child.killed());
    let mock = crate::mock_tests::Mock::start().await;
    mock.on("PolywrightProbe", data(serde_json::json!({ "config": 1 })));
    let rig = Rig {
        mock,
        spawner: rig.spawner,
    };
    let _handle = rig.serve();
    let status = Sidecar::new(rig.ctx(fast())).ensure().await.err();
    assert!(
        format!("{status:?}").contains("unexpected answer"),
        "{status:?}"
    );
}

fn probe(capabilities: &[&str], reachable: bool, advised: Option<&str>) -> ProbeData {
    ProbeData {
        config: ConfigInfo {
            server: ServerInfo {
                api_version: "0.6.4".into(),
                capabilities: capabilities.iter().map(|c| c.to_string()).collect(),
            },
        },
        daemon: DaemonInfo {
            reachable,
            version: None,
            build: None,
            restart_advised: advised.map(str::to_string),
        },
    }
}

#[test]
fn probe_verdicts() {
    assert_eq!(verdict(&probe(&["graphql"], true, None)), Ok(false));
    assert_eq!(
        verdict(&probe(
            &["x", "graphql", "graphql.subscriptions"],
            true,
            None
        )),
        Ok(true)
    );
    assert!(format!("{:?}", verdict(&probe(&[], true, None))).contains("no GraphQL API"));
    assert_eq!(
        verdict(&probe(&["graphql"], true, Some("restart lev serve"))),
        Err(attention(
            "The Leviath daemon runs different code from `lev serve`: restart lev serve".into(),
            BUILD_REMEDY
        ))
    );
    assert!(format!("{:?}", verdict(&probe(&["graphql"], false, None))).contains("cannot reach"));
}

#[tokio::test]
async fn a_recheck_restarts_a_sidecar_that_no_longer_answers_well() {
    let rig = Rig::new(true).await;
    let (sidecar, handle) = rig.up(fast()).await;
    let Phase::Up(live) = sidecar.phase() else {
        unreachable!("up")
    };
    assert_eq!(sidecar.recheck(&live).await, Ok(()));
    let mock = rig.mock.clone();
    mock.on(
        "PolywrightProbe",
        data(serde_json::json!({
            "config": { "server": { "apiVersion": "0.6.4", "capabilities": ["graphql"] } },
            "daemon": { "reachable": true, "version": "0.6.5", "build": "b", "restartAdvised": "restart" },
        })),
    );
    // The first queued answer is used up by the probe; the new one repeats.
    let _ = sidecar.recheck(&live).await;
    let status = sidecar.recheck(&live).await;
    assert!(format!("{status:?}").contains(BUILD_REMEDY), "{status:?}");
    assert!(handle.child.killed());
    sidecar.stop();
}

#[tokio::test]
async fn an_exited_sidecar_is_started_again_after_a_failed_try() {
    let _t = polywright_testkit::tracing_guard();
    let rig = Rig::new(true).await;
    let (sidecar, first) = rig.up(fast()).await;
    // The first restart cannot spawn; the second can.
    rig.spawner
        .spawn_next(SpawnScript::Fail(ErrorKind::PermissionDenied));
    let _second = rig.serve();
    first.child.exit("exit status: 9");
    eventually("a restart", &mut || {
        rig.spawner
            .args()
            .iter()
            .filter(|a| a.starts_with("serve"))
            .count()
            == 3
            && is_up(&sidecar)
    })
    .await;
    // Preflight ran again before each start.
    let versions = rig
        .spawner
        .args()
        .iter()
        .filter(|a| *a == "daemon status")
        .count();
    assert_eq!(versions, 3);
    sidecar.stop();
}

#[tokio::test]
async fn restarts_start_over_after_a_stable_run() {
    let rig = Rig::new(true).await;
    let mut timings = fast();
    timings.stable_after = Duration::ZERO;
    let (sidecar, first) = rig.up(timings).await;
    let _second = rig.serve();
    first.child.exit("exit status: 1");
    eventually("a restart", &mut || {
        rig.spawner
            .args()
            .iter()
            .filter(|a| a.starts_with("serve"))
            .count()
            == 2
            && is_up(&sidecar)
    })
    .await;
    sidecar.stop();
}

#[tokio::test]
async fn a_sidecar_that_exits_during_shutdown_is_not_restarted() {
    let rig = Rig::new(true).await;
    let (sidecar, first) = rig.up(fast()).await;
    let supervisor = sidecar
        .supervisor
        .lock()
        .expect("lock")
        .take()
        .expect("supervised");
    // Shutting down, but the supervisor not yet stopped.
    sidecar.phase.send_replace(Phase::Shutdown);
    first.child.exit("exit status: 0");
    supervisor.await.expect("it returned");
    assert_eq!(
        rig.spawner
            .args()
            .iter()
            .filter(|a| a.starts_with("serve"))
            .count(),
        1
    );
}

#[tokio::test]
async fn a_shutdown_during_the_backoff_stops_the_restart() {
    let rig = Rig::new(true).await;
    let mut timings = fast();
    timings.restart_base = Duration::from_millis(500);
    timings.restart_max = Duration::from_millis(500);
    let (sidecar, first) = rig.up(timings).await;
    let supervisor = sidecar
        .supervisor
        .lock()
        .expect("lock")
        .take()
        .expect("supervised");
    first.child.exit("exit status: 0");
    eventually("the sidecar to be down", &mut || {
        matches!(sidecar.phase(), Phase::Idle)
    })
    .await;
    sidecar.phase.send_replace(Phase::Shutdown);
    supervisor.await.expect("it returned");
    assert_eq!(
        rig.spawner
            .args()
            .iter()
            .filter(|a| a.starts_with("serve"))
            .count(),
        1
    );
}

#[tokio::test]
async fn a_start_that_lands_after_shutdown_is_undone() {
    let rig = Rig::new(true).await;
    // Ready only once the test says so.
    let (script, mut handle) = process(&[], &[]);
    rig.spawner.spawn_next(script);
    let sidecar = Sidecar::new(rig.ctx(fast()));
    let starting = tokio::spawn({
        let sidecar = Arc::clone(&sidecar);
        async move { sidecar.ensure().await.map(drop) }
    });
    eventually("serve to start", &mut || {
        rig.spawner.args().iter().any(|a| a.starts_with("serve"))
    })
    .await;
    sidecar.stop();
    handle.say(&rig.ready_line()).await;
    assert_eq!(starting.await.expect("joined"), Err(shutting_down()));
    assert!(handle.child.killed());
}

#[tokio::test]
async fn a_start_that_fails_after_shutdown_reports_its_own_failure() {
    let rig = Rig::new(true).await;
    let (script, mut handle) = process(&[], &[]);
    rig.spawner.spawn_next(script);
    let sidecar = Sidecar::new(rig.ctx(fast()));
    let starting = tokio::spawn({
        let sidecar = Arc::clone(&sidecar);
        async move { sidecar.ensure().await.map(drop) }
    });
    eventually("serve to start", &mut || {
        rig.spawner.args().iter().any(|a| a.starts_with("serve"))
    })
    .await;
    sidecar.stop();
    handle.exit("exit status: 1");
    let status = starting.await.expect("joined");
    assert!(
        format!("{status:?}").contains("stopped before it was ready"),
        "{status:?}"
    );
    assert!(matches!(sidecar.phase(), Phase::Shutdown));
}

#[tokio::test]
async fn killing_with_no_child_does_nothing() {
    let rig = Rig::new(true).await;
    let sidecar = Sidecar::new(rig.ctx(fast()));
    sidecar.kill_child();
    assert!(matches!(sidecar.phase(), Phase::Idle));
}

/// A pipe that yields `text` and ends.
fn pipe(text: &str) -> Pipe {
    Box::new(std::io::Cursor::new(text.as_bytes().to_vec()))
}

#[tokio::test]
async fn the_pipes_are_read_to_their_end() {
    let _t = polywright_testkit::tracing_guard();
    let (url, rest) = ready(pipe(
        "booting\nLeviath API server listening on http://127.0.0.1:9\nafter\nmore\n",
    ))
    .await
    .expect("ready");
    assert_eq!(url, "http://127.0.0.1:9");
    drain_stdout(rest).await;
    assert_eq!(ready(pipe("booting\n")).await.err(), Some(()));
    let tail = Tail::default();
    drain_stderr(pipe("leviath: loading models\nwarning: x\n"), tail.clone()).await;
    assert_eq!(tail.text(), "leviath: loading models / warning: x");
}

#[test]
fn backoff_doubles_up_to_the_cap() {
    let timings = fast();
    assert_eq!(backoff(&timings, 0), Duration::from_millis(10));
    assert_eq!(backoff(&timings, 1), Duration::from_millis(20));
    assert_eq!(backoff(&timings, 5), Duration::from_millis(40));
    assert_eq!(backoff(&timings, u32::MAX), Duration::from_millis(40));
}

#[test]
fn serve_names_use_only_the_letters_leviath_allows() {
    assert_eq!(serve_name("w 1/é"), "pw-w-1--");
    assert_eq!(serve_name("a.b_c-d"), "pw-a.b_c-d");
    assert_eq!(serve_name(""), "pw-window");
    assert_eq!(serve_name(&"x".repeat(60)).len(), 51);
}

#[test]
fn ready_lines_parse() {
    assert_eq!(
        parse_ready("Leviath API server listening on http://127.0.0.1:5123"),
        Some("http://127.0.0.1:5123".into())
    );
    assert_eq!(
        parse_ready("2026 INFO Leviath API server listening on http://127.0.0.1:1 now"),
        Some("http://127.0.0.1:1".into())
    );
    assert_eq!(parse_ready("Leviath API server listening on "), None);
    assert_eq!(
        parse_ready("Leviath API server listening on https://x"),
        None
    );
    assert_eq!(parse_ready("Listening on http://x"), None);
}

#[test]
fn a_tail_keeps_the_last_lines() {
    let tail = Tail::default();
    assert_eq!(tail.text(), "(it printed nothing)");
    for i in 0..30 {
        tail.push(format!("line {i}"));
    }
    assert_eq!(
        tail.text(),
        "line 25 / line 26 / line 27 / line 28 / line 29"
    );
    assert_eq!(tail.0.lock().expect("lock").len(), TAIL_LINES);
}

#[test]
fn shutting_down_and_failures_have_remedies() {
    assert!(format!("{:?}", shutting_down()).contains("Open the project again"));
    assert!(format!("{:?}", no_token("x".into())).contains("x"));
    assert!(format!("{:?}", could_not_start(std::io::Error::other("y"))).contains("y"));
}
