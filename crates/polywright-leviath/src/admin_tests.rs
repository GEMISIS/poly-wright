//! Tests for the short-lived settings server, against a fake `lev serve` and
//! the mock sidecar.

use std::io::ErrorKind;

use serde_json::json;

use super::*;
use crate::mock_tests::{
    FakeHost, FakeSpawner, Rig, STATUS, SpawnScript, args_of, daemon_status, data, failed, fast,
    ok, process,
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
        "serve --host 127.0.0.1 --port 0 --name pw-admin-w-1 --daemon attach --exit-on-stdin-eof \
         --json --allow-admin"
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
async fn a_stopped_daemon_is_started_first() {
    let rig = Rig::new(false).await;
    let spawner = Arc::new(FakeSpawner::default());
    spawner
        .capable()
        .on(STATUS, ok(&daemon_status(false, None)))
        .on("daemon start", ok("started"));
    let rig = Rig {
        mock: rig.mock,
        spawner,
    };
    let _handle = rig.serve();
    let session = AdminSession::open(lev(), &parts(&rig), "w")
        .await
        .expect("open");
    assert_eq!(rig.spawner.args()[3], "daemon start");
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
        .capable()
        .on(STATUS, ok(&daemon_status(false, None)))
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

    // One that says why it could not start is taken at its word.
    let (script, _handle) = process(
        &[r#"{"event":"error","code":"bind_failed","message":"address in use"}"#],
        &["something else"],
    );
    rig.spawner.spawn_next(script);
    let text = unavailable(AdminSession::open(lev(), &parts(&rig), "w").await);
    assert_eq!(
        text,
        "Leviath's API server for settings (lev serve --allow-admin) did not start: address \
         in use"
    );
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
        "serve --host 127.0.0.1 --port 0 --name pw-read-w --daemon attach --exit-on-stdin-eof --json"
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
        .capable()
        .on(STATUS, ok(&daemon_status(false, None)));
    let stopped = Rig {
        mock: rig.mock,
        spawner,
    };
    let text = unavailable(AdminSession::open_reader(lev(), &parts(&stopped), "w").await);
    assert_eq!(text, DAEMON_STOPPED);
    assert_eq!(stopped.spawner.args().len(), 3, "nothing was started");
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
    // It names none of the types PolyWright needs: too old, whatever else.
    assert!(text.contains(preflight::OUTDATED), "{text}");
    assert!(handle.child.killed());
}

#[tokio::test]
async fn a_server_that_will_not_stop_is_given_up_on() {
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

/// What [`ADMIN_PROBE`] answers when the types are as given.
fn types(answer: serde_json::Value) -> AdminTypes {
    serde_json::from_value(answer).unwrap()
}

#[test]
fn only_a_definite_answer_that_a_request_is_absent_is_outdated() {
    let full = types(json!({
        "SignOutProviderRequest": { "inputFields": [{ "name": "provider" }] },
        "ProviderConfigWrite": { "inputFields": [{ "name": "key" }, { "name": "clearKey" }] },
    }));
    assert_eq!(has(&full, Need::SignOut), Ok(()));
    assert_eq!(has(&full, Need::ClearKey), Ok(()));
    let old = types(json!({
        "SignOutProviderRequest": null,
        "ProviderConfigWrite": { "inputFields": [{ "name": "key" }] },
    }));
    assert_eq!(
        has(&old, Need::SignOut),
        Err(BackendError::Outdated {
            needs: "sign out of a provider".to_string()
        })
    );
    assert_eq!(
        has(&old, Need::ClearKey),
        Err(BackendError::Outdated {
            needs: "forget a provider's key".to_string()
        })
    );
    // An answer that says nothing about the type is no verdict.
    assert!(matches!(
        has(&types(json!({})), Need::SignOut),
        Err(BackendError::Unavailable(_))
    ));
}

/// A rig whose admin probe answers `reply`, or nothing at all.
async fn probing(reply: Option<crate::mock_tests::Reply>) -> Rig {
    let mock = crate::mock_tests::Mock::start().await;
    mock.on("PolywrightProbe", crate::mock_tests::probe_reply(false));
    if let Some(reply) = reply {
        mock.on("PolywrightAdminProbe", reply);
    }
    let spawner = Arc::new(FakeSpawner::default());
    spawner.healthy();
    Rig { mock, spawner }
}

#[tokio::test]
async fn a_session_asks_the_probe_once_and_only_when_an_operation_needs_it() {
    let rig = probing(Some(crate::mock_tests::admin_probe_reply())).await;
    let _handle = rig.serve();
    let session = AdminSession::open(lev(), &parts(&rig), "w")
        .await
        .expect("open");
    assert!(
        rig.mock.requests("PolywrightAdminProbe").is_empty(),
        "opening asks nothing"
    );
    assert_eq!(session.require(Need::SignOut).await, Ok(()));
    assert_eq!(session.require(Need::ClearKey).await, Ok(()));
    assert_eq!(rig.mock.requests("PolywrightAdminProbe").len(), 1);
    session.close().await;
}

#[tokio::test]
async fn a_probe_that_fails_is_an_ordinary_failure_never_outdated() {
    // The mock answers an unscripted request with an INTERNAL error.
    let rig = probing(None).await;
    let _handle = rig.serve();
    let session = AdminSession::open(lev(), &parts(&rig), "w")
        .await
        .expect("open");
    let failed = session.require(Need::SignOut).await;
    assert!(
        matches!(failed, Err(BackendError::Unavailable(_))),
        "{failed:?}"
    );
    // Not kept: the next operation asks again.
    let _ = session.require(Need::SignOut).await;
    assert_eq!(rig.mock.requests("PolywrightAdminProbe").len(), 2);
    session.close().await;

    let rig = probing(Some(data(json!({ "ProviderConfigWrite": 5 })))).await;
    let _handle = rig.serve();
    let session = AdminSession::open(lev(), &parts(&rig), "w")
        .await
        .expect("open");
    let odd = session.require(Need::ClearKey).await;
    assert!(matches!(odd, Err(BackendError::Unavailable(_))), "{odd:?}");
    session.close().await;
}

#[tokio::test]
async fn a_lev_without_a_request_is_outdated_for_that_operation_only() {
    let old = data(json!({ "SignOutProviderRequest": null, "ProviderConfigWrite": null }));
    let rig = probing(Some(old)).await;
    let _handle = rig.serve();
    let session = AdminSession::open(lev(), &parts(&rig), "w")
        .await
        .expect("an old lev still opens a settings session");
    assert_eq!(
        session.require(Need::SignOut).await,
        Err(BackendError::Outdated {
            needs: Need::SignOut.needs().to_string()
        })
    );
    session.close().await;
}
