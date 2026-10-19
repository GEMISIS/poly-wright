//! Sharing a key and stopping a sandbox's daemon, against a fake `lev` and
//! the mock settings server.

use std::io::ErrorKind;
use std::sync::Arc;

use serde_json::json;

use super::*;
use crate::mock_tests::{FakeSpawner, Rig, data, error, failed, fast, gql_error, ok};

fn key() -> Secret {
    Secret::new("sk-secret-123".into())
}

fn lev() -> Option<&'static Path> {
    Some(Path::new("/opt/lev"))
}

#[tokio::test]
async fn a_shared_key_is_written_through_a_settings_server_that_is_then_closed() {
    let rig = Rig::new(false).await;
    let admin = rig.serve();
    rig.mock.on(
        "PolywrightUpdateConfig",
        data(json!({ "updateConfig": { "config": { "gateways": [] } } })),
    );
    share_key(lev(), &rig.parts(fast()), META_PROVIDER, &key())
        .await
        .expect("shared");
    assert_eq!(
        rig.mock.requests("PolywrightUpdateConfig")[0].variables,
        json!({ "request": { "providers": [{ "provider": "meta", "key": "sk-secret-123" }] } })
    );
    assert!(admin.child.killed(), "the settings server is closed");
    let serve = rig
        .spawner
        .args()
        .into_iter()
        .find(|args| args.starts_with("serve"))
        .expect("a settings server");
    assert!(
        serve.ends_with("--name pw-admin-key --allow-admin"),
        "{serve}"
    );
}

#[tokio::test]
async fn a_refused_key_never_repeats_it() {
    let rig = Rig::new(false).await;
    let admin = rig.serve();
    rig.mock.on(
        "PolywrightUpdateConfig",
        gql_error("BAD_USER_INPUT", "sk-secret-123 is not a key meta takes"),
    );
    let refused = share_key(lev(), &rig.parts(fast()), META_PROVIDER, &key()).await;
    assert_eq!(
        refused,
        Err(BackendError::Rejected(
            "*** is not a key meta takes (BAD_USER_INPUT)".into()
        ))
    );
    assert!(admin.child.killed());
}

#[tokio::test]
async fn a_settings_server_that_cannot_start_is_reported() {
    let rig = Rig::new(false).await;
    let spawner = Arc::new(FakeSpawner::default());
    spawner.on("--version", failed("", "broken"));
    let broken = Rig {
        mock: rig.mock,
        spawner,
    };
    let refused = share_key(lev(), &broken.parts(fast()), META_PROVIDER, &key()).await;
    let text = format!("{refused:?}");
    assert!(text.contains("lev --version"), "{text}");
}

#[test]
fn sharing_without_a_runtime_makes_its_own() {
    let spawner = Arc::new(FakeSpawner::default());
    spawner.on("--version", failed("", "broken"));
    let parts = crate::LeviathParts {
        host: Arc::new(crate::mock_tests::FakeHost::plain()),
        spawner,
        timings: fast(),
    };
    let refused = share_key_now(&parts, &key());
    assert!(
        format!("{refused:?}").contains("lev --version"),
        "{refused:?}"
    );
}

#[tokio::test]
async fn stopping_the_daemon_says_what_lev_answered() {
    let spawner = Arc::new(FakeSpawner::default());
    spawner.on("daemon stop", ok("daemon stopped\n"));
    let parts = crate::LeviathParts {
        host: Arc::new(crate::mock_tests::FakeHost::plain()),
        spawner: spawner.clone(),
        timings: fast(),
    };
    assert_eq!(
        stop_daemon(lev(), &parts).await,
        Ok("daemon stopped".to_string())
    );
    let spec = spawner.calls.lock().unwrap()[0].clone();
    assert_eq!(spec.program, std::ffi::OsString::from("/opt/lev"));

    let spawner = Arc::new(FakeSpawner::default());
    spawner.on("daemon stop", failed("", "permission denied"));
    let parts = crate::LeviathParts { spawner, ..parts };
    assert_eq!(
        stop_daemon(lev(), &parts).await,
        Err("`lev daemon stop` failed: permission denied".to_string())
    );
}

#[test]
fn stopping_without_lev_says_so() {
    let spawner = Arc::new(FakeSpawner::default());
    spawner.on("daemon stop", error(ErrorKind::NotFound));
    let parts = crate::LeviathParts {
        host: Arc::new(crate::mock_tests::FakeHost::plain()),
        spawner,
        timings: fast(),
    };
    assert_eq!(
        stop_daemon_now(&parts),
        Err("could not run `lev daemon stop`: scripted failure".to_string())
    );
}
