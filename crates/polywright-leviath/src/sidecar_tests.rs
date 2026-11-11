//! Tests for the sidecar: start-up, readiness, the probe, restarts and
//! shutdown, against a fake `lev serve` and the mock sidecar.

use std::io::ErrorKind;
use std::path::PathBuf;

use super::*;
use crate::mock_tests::{
    FakeHost, Mock, Rig, STATUS, SpawnScript, daemon_status, data, eventually, failed, fast,
    gql_error, held, ok, probe_reply, process, served_types,
};
use crate::ops::{Named, TypeShape};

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
        "serve --host 127.0.0.1 --port 0 --name pw-w-1 --daemon attach --exit-on-stdin-eof --json \
         --workdir-root /p"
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
    assert_eq!(rig.spawner.args().len(), 5);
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
async fn a_stopped_daemon_is_started_first() {
    let rig = Rig::new(false).await;
    let spawner = Arc::new(crate::mock_tests::FakeSpawner::default());
    spawner
        .capable()
        .on(STATUS, ok(&daemon_status(false, None)))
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
        rig.spawner.args()[4],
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
        .capable()
        .on(STATUS, ok(&daemon_status(false, None)))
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
    spawner
        .capable()
        .on(STATUS, ok(&daemon_status(true, Some("older"))));
    let rig = Rig {
        mock: rig.mock,
        spawner,
    };
    let sidecar = Sidecar::new(rig.ctx(fast()));
    let status = sidecar.ensure().await.err().expect("refused");
    assert!(format!("{status:?}").contains(BUILD_REMEDY), "{status:?}");
    assert!(is_failed(&sidecar));
    // No serve was started.
    assert_eq!(
        rig.spawner.args(),
        vec!["--version", "serve --help", STATUS]
    );
}

#[tokio::test]
async fn the_workspaces_folder_is_made_before_the_sidecar_starts() {
    let _t = polywright_testkit::tracing_guard();
    for fails in [false, true] {
        let rig = Rig::new(true).await;
        let _handle = rig.serve();
        let host = Arc::new(FakeHost {
            make_dir_fails: fails,
            ..FakeHost::plain()
        });
        let mut ctx = rig.ctx(fast());
        ctx.host = Arc::clone(&host) as Arc<dyn crate::host::Host>;
        // A folder that cannot be made is only logged: `lev serve` says
        // what is wrong with it.
        let up = Sidecar::new(ctx).ensure().await;
        assert!(up.is_ok(), "{fails}");
        assert_eq!(*host.made.lock().unwrap(), [PathBuf::from("/p")]);
    }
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
async fn a_sidecar_that_says_why_it_could_not_start_is_believed() {
    let rig = Rig::new(true).await;
    let (script, _handle) = process(
        &[
            r#"{"event":"error","code":"daemon_unavailable","message":"no leviath daemon is running"}"#,
        ],
        &["something else"],
    );
    rig.spawner.spawn_next(script);
    let status = Sidecar::new(rig.ctx(fast())).ensure().await.err();
    assert!(
        format!("{status:?}").contains("stopped before it was ready: no leviath daemon is running"),
        "{status:?}"
    );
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

/// What a probe answers with `capabilities` (and `spawn.idempotency`), a
/// daemon `reachable` that advises `advised`, and every type PolyWright
/// needs.
fn probe(capabilities: &[&str], reachable: bool, advised: Option<&str>) -> ProbeData {
    let mut answer = serde_json::json!({
        "config": { "server": {
            "apiVersion": "0.6.4",
            "capabilities": capabilities.iter().chain(&["spawn.idempotency"]).collect::<Vec<_>>(),
        } },
        "daemon": { "reachable": reachable, "version": null, "build": null, "restartAdvised": advised },
    });
    served_types(&mut answer);
    serde_json::from_value(answer).expect("a probe")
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

#[test]
fn a_server_older_than_polywright_needs_is_refused_with_what_it_lacks() {
    let mut old = probe(&["graphql"], true, None);
    // A type it does not have at all, and one that lacks the field.
    old.types.insert("ModelPricingOutput".into(), None);
    old.types.insert(
        "RunTreeStatusOutput".into(),
        Some(TypeShape {
            fields: vec![Named {
                name: "rollup".into(),
            }],
            input_fields: Vec::new(),
        }),
    );
    old.config
        .server
        .capabilities
        .retain(|c| c != "spawn.idempotency");
    assert_eq!(
        verdict(&old),
        Err(outdated(
            "its API lacks ModelPricingOutput.unit, RunTreeStatusOutput.cost, spawn.idempotency"
        ))
    );
    assert!(format!("{:?}", verdict(&old)).contains("Your lev is older than PolyWright needs"));
    // A routing that still has `defaultProvider`: outdated, said plainly,
    // beside anything else it lacks.
    let mut routed = probe(&["graphql"], true, None);
    routed.types.insert(
        "RoutingConfigOutput".into(),
        Some(TypeShape {
            fields: vec![
                Named {
                    name: "providerOrder".into(),
                },
                Named {
                    name: "defaultProvider".into(),
                },
            ],
            input_fields: Vec::new(),
        }),
    );
    let still = "its provider routing still has `default_provider`, which newer Leviath \
                 replaced with `provider_order` alone";
    assert_eq!(verdict(&routed), Err(outdated(still)));
    assert!(!identity_pending(&routed));
    routed.types.insert("ModelPricingOutput".into(), None);
    assert_eq!(
        verdict(&routed),
        Err(outdated(&format!(
            "its API lacks ModelPricingOutput.unit; {still}"
        )))
    );
    // Without it, the same server passes.
    assert_eq!(verdict(&probe(&["graphql"], true, None)), Ok(false));
    // A type the answer left out altogether.
    let mut bare = probe(&["graphql"], true, None);
    bare.types.remove("ConfigOutput");
    assert_eq!(
        verdict(&bare),
        Err(outdated("its API lacks ConfigOutput.toolCredentials"))
    );
}

#[test]
fn a_server_without_the_blueprint_api_is_used_and_keeps_none() {
    // A Leviath from before blueprints were written over GraphQL: no
    // blueprint mutations, and blueprints without a digest.
    let mut old = probe(&["graphql"], true, None);
    assert!(old.keeps_blueprints());
    old.types.insert(
        "Mutation".into(),
        Some(TypeShape {
            fields: vec![Named {
                name: "spawnRun".into(),
            }],
            input_fields: Vec::new(),
        }),
    );
    old.types.insert("BlueprintOutput".into(), None);
    assert_eq!(verdict(&old), Ok(false), "usable, as before");
    assert!(!old.keeps_blueprints());
}

/// A probe answer from a server that has not heard who its daemon is yet:
/// no build, and so no `spawn.idempotency`.
fn unidentified() -> crate::mock_tests::Reply {
    let mut answer = serde_json::json!({
        "config": { "server": { "apiVersion": "0.6.4", "capabilities": ["graphql", "graphql.subscriptions"] } },
        "daemon": { "reachable": true, "version": null, "build": null, "restartAdvised": null },
    });
    served_types(&mut answer);
    data(answer)
}

#[test]
fn only_a_missing_idempotency_from_a_daemon_not_yet_heard_from_is_pending() {
    let mut early = probe(&["graphql"], true, None);
    early
        .config
        .server
        .capabilities
        .retain(|c| c != "spawn.idempotency");
    assert!(identity_pending(&early));
    // A daemon the server cannot reach has not said who it is either.
    let mut unreachable = early.clone();
    unreachable.daemon.build = Some("b".into());
    unreachable.daemon.reachable = false;
    assert!(identity_pending(&unreachable));
    // One that has said, and keeps no keys, is old.
    let mut heard = unreachable.clone();
    heard.daemon.reachable = true;
    assert!(!identity_pending(&heard));
    // A server missing anything else is old whatever its daemon said.
    let mut old = early.clone();
    old.types.insert("ModelPricingOutput".into(), None);
    assert!(!identity_pending(&old));
    let mut bare = early.clone();
    bare.config.server.capabilities.clear();
    assert!(!identity_pending(&bare));
    // Nothing missing: nothing pending.
    assert!(!identity_pending(&probe(&["graphql"], true, None)));
}

#[tokio::test]
async fn a_probe_before_the_daemon_said_who_it_is_is_asked_again() {
    let rig = Rig::new(true).await;
    let mock = Mock::start().await;
    mock.on("PolywrightProbe", unidentified())
        .on("PolywrightProbe", unidentified())
        .on("PolywrightProbe", probe_reply(true));
    let rig = Rig {
        mock,
        spawner: rig.spawner,
    };
    let _handle = rig.serve();
    let sidecar = Sidecar::new(rig.ctx(fast()));
    let live = sidecar.ensure().await.map_err(|s| format!("{s:?}"));
    assert!(live.expect("up").client.endpoint().subscriptions);
    assert_eq!(rig.mock.requests("PolywrightProbe").len(), 3);
    sidecar.stop();
}

#[tokio::test]
async fn a_daemon_that_never_says_who_it_is_is_called_outdated_in_the_end() {
    let rig = Rig::new(true).await;
    let mock = Mock::start().await;
    mock.on("PolywrightProbe", unidentified());
    let rig = Rig {
        mock,
        spawner: rig.spawner,
    };
    let handle = rig.serve();
    let status = Sidecar::new(rig.ctx(fast())).ensure().await.err();
    assert_eq!(status, Some(outdated("its API lacks spawn.idempotency")));
    assert!(rig.mock.requests("PolywrightProbe").len() > 1);
    assert!(handle.child.killed());
}

/// A probe answer whose daemon is `reachable`, and advises a restart when
/// `advised`.
fn daemon_says(reachable: bool, advised: Option<&str>) -> crate::mock_tests::Reply {
    let mut answer = serde_json::json!({
        "config": { "server": { "apiVersion": "0.6.4", "capabilities": ["graphql", "spawn.idempotency"] } },
        "daemon": { "reachable": reachable, "version": "0.6.5", "build": "b", "restartAdvised": advised },
    });
    served_types(&mut answer);
    data(answer)
}

#[tokio::test]
async fn a_recheck_reports_the_daemon_s_trouble_and_keeps_the_sidecar() {
    let rig = Rig::new(true).await;
    let (sidecar, handle) = rig.up(fast()).await;
    let Phase::Up(live) = sidecar.phase() else {
        unreachable!("up")
    };
    assert_eq!(sidecar.recheck(&live).await, Ok(()));
    rig.mock
        .on("PolywrightProbe", daemon_says(true, Some("restart")))
        .on("PolywrightProbe", daemon_says(false, None));
    // The first queued answer is used up by the probe; then the new ones.
    let _ = sidecar.recheck(&live).await;
    let advised = sidecar.recheck(&live).await;
    assert!(format!("{advised:?}").contains(BUILD_REMEDY), "{advised:?}");
    let unreachable = sidecar.recheck(&live).await;
    assert!(
        format!("{unreachable:?}").contains("cannot reach the Leviath daemon"),
        "{unreachable:?}"
    );
    // The server answered each time: it stays up, and is not restarted.
    assert!(!handle.child.killed());
    assert!(is_up(&sidecar));
    sidecar.stop();
}

#[tokio::test]
async fn a_recheck_restarts_a_sidecar_whose_server_does_not_answer() {
    let rig = Rig::new(true).await;
    let (sidecar, handle) = rig.up(fast()).await;
    let Phase::Up(live) = sidecar.phase() else {
        unreachable!("up")
    };
    rig.mock
        .on("PolywrightProbe", gql_error("INTERNAL", "boom"))
        .on("PolywrightProbe", gql_error("INTERNAL", "boom"));
    let _ = sidecar.recheck(&live).await;
    let status = sidecar.recheck(&live).await;
    assert!(
        format!("{status:?}").contains("did not answer"),
        "{status:?}"
    );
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
            .filter(|a| a.starts_with("serve --host"))
            .count()
            == 3
            && is_up(&sidecar)
    })
    .await;
    // Preflight ran again before each start.
    let versions = rig.spawner.args().iter().filter(|a| *a == STATUS).count();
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
            .filter(|a| a.starts_with("serve --host"))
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
            .filter(|a| a.starts_with("serve --host"))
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
            .filter(|a| a.starts_with("serve --host"))
            .count(),
        1
    );
}

#[tokio::test]
async fn a_start_that_lands_after_shutdown_is_undone() {
    let rig = Rig::new(true).await;
    // The probe answers only once the test says so.
    let mock = Mock::start().await;
    let (gate, reply) = held(probe_reply(true));
    mock.on("PolywrightProbe", reply);
    let rig = Rig {
        mock,
        spawner: rig.spawner,
    };
    let handle = rig.serve();
    let sidecar = Sidecar::new(rig.ctx(fast()));
    let starting = tokio::spawn({
        let sidecar = Arc::clone(&sidecar);
        async move { sidecar.ensure().await.map(drop) }
    });
    rig.mock.wait_for("PolywrightProbe", 1).await;
    assert_eq!(sidecar.stop().map(|_| ()), None);
    gate.send_replace(true);
    assert_eq!(starting.await.expect("joined"), Err(shutting_down()));
    assert!(handle.child.killed());
}

#[tokio::test]
async fn a_shutdown_while_serve_starts_stops_it_at_once() {
    let rig = Rig::new(true).await;
    // Never ready.
    let (script, handle) = process(&[], &[]);
    rig.spawner.spawn_next(script);
    let sidecar = Sidecar::new(rig.ctx(fast()));
    let starting = tokio::spawn({
        let sidecar = Arc::clone(&sidecar);
        async move { sidecar.ensure().await.map(drop) }
    });
    eventually("serve to start", &mut || {
        rig.spawner
            .args()
            .iter()
            .any(|a| a.starts_with("serve --host"))
    })
    .await;
    // Waits for the start under way to undo itself.
    sidecar.shutdown().await;
    assert!(handle.child.killed());
    assert!(starting.is_finished());
    assert_eq!(starting.await.expect("joined"), Err(shutting_down()));
}

#[tokio::test]
async fn a_sidecar_that_will_not_die_is_given_up_on() {
    let _t = polywright_testkit::tracing_guard();
    let rig = Rig::new(true).await;
    let mut timings = fast();
    timings.shutdown = Duration::from_millis(50);
    let handle = rig.serve();
    handle.child.ignore_kills();
    let sidecar = Sidecar::new(rig.ctx(timings.clone()));
    sidecar.ensure().await.map(drop).expect("up");
    sidecar.shutdown().await;
    assert!(handle.child.killed());
    // The same at a failed start: killed, and waited for no longer.
    let (script, handle) = process(&[], &[]);
    handle.child.ignore_kills();
    rig.spawner.spawn_next(script);
    timings.ready = Duration::from_millis(50);
    timings.grace = Duration::from_millis(50);
    let sidecar = Sidecar::new(rig.ctx(timings));
    assert!(sidecar.ensure().await.is_err());
    assert!(handle.child.killed());
}

#[tokio::test]
async fn a_shutdown_with_nothing_running_returns_at_once() {
    let rig = Rig::new(true).await;
    let sidecar = Sidecar::new(rig.ctx(fast()));
    sidecar.shutdown().await;
    assert!(matches!(sidecar.phase(), Phase::Shutdown));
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
        rig.spawner
            .args()
            .iter()
            .any(|a| a.starts_with("serve --host"))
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
    let (url, rest) = ready(pipe(concat!(
        "{\"event\":\"daemon_starting\",\"step\":\"models\",\"done\":1,\"total\":2}\n",
        "{\"event\":\"ready\",\"schema\":1,\"url\":\"http://127.0.0.1:9\",\"pid\":3}\n",
        "after\nmore\n",
    )))
    .await
    .expect("ready");
    assert_eq!(url, "http://127.0.0.1:9");
    drain_stdout(rest).await;
    assert_eq!(ready(pipe("booting\n")).await.err(), Some(String::new()));
    let failed =
        r#"{"event":"error","code":"daemon_unavailable","message":"no leviath daemon is running"}"#;
    assert_eq!(
        ready(pipe(failed)).await.err(),
        Some("no leviath daemon is running".to_string())
    );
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
        parse_ready(r#"{"event":"ready","url":"http://127.0.0.1:5123","pid":1}"#),
        Some(Ok("http://127.0.0.1:5123".into()))
    );
    assert_eq!(
        parse_ready(r#"{"event":"error","code":"bind_failed","message":"in use"}"#),
        Some(Err("in use".into()))
    );
    assert_eq!(parse_ready(r#"{"event":"ready","url":"https://x"}"#), None);
    assert_eq!(parse_ready(r#"{"event":"ready"}"#), None);
    assert_eq!(parse_ready(r#"{"event":"daemon_started"}"#), None);
    assert_eq!(
        parse_ready("Leviath API server listening on http://127.0.0.1:1"),
        None
    );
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
