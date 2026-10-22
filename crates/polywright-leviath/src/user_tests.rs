//! Sharing a key and stopping a sandbox's daemon, against a fake `lev` and
//! the mock settings server.

use std::io::ErrorKind;
use std::sync::Arc;

use serde_json::json;

use super::*;
use crate::mock_tests::{
    FakeSpawner, Rig, STATUS, daemon_status, data, error, failed, fast, gql_error, ok,
};

fn key() -> Secret {
    Secret::new("sk-secret-123".into())
}

fn lev() -> Option<&'static Path> {
    Some(Path::new("/opt/lev"))
}

fn updated() -> crate::mock_tests::Reply {
    data(json!({ "updateConfig": { "config": { "gateways": [] } } }))
}

/// A config with Meta and Anthropic, those in `enabled` set up.
fn config(order: &[&str], default: &str, enabled: &[&str]) -> crate::mock_tests::Reply {
    let rows: Vec<serde_json::Value> = ["anthropic", "meta"]
        .iter()
        .map(|id| {
            json!({ "id": id, "name": id, "auth": "API_KEY", "isEnabled": enabled.contains(id) })
        })
        .collect();
    data(json!({ "config": {
        "routing": { "defaultProvider": default, "providerOrder": order },
        "providers": rows,
        "gateways": [],
    } }))
}

fn writes(rig: &Rig) -> Vec<serde_json::Value> {
    rig.mock
        .requests("PolywrightUpdateConfig")
        .into_iter()
        .map(|request| request.variables["request"].clone())
        .collect()
}

fn left_out() -> ProviderPreference {
    ProviderPreference::LeftOut {
        preference: vec!["anthropic".into()],
    }
}

#[tokio::test]
async fn a_shared_key_is_written_through_a_settings_server_that_is_then_closed() {
    let rig = Rig::new(false).await;
    let admin = rig.serve();
    rig.mock
        .on("PolywrightUpdateConfig", updated())
        .on("PolywrightConfig", config(&[], "anthropic", &["meta"]));
    assert_eq!(
        share_key(lev(), &rig.parts(fast()), META_PROVIDER, &key()).await,
        Ok(ProviderPreference::Preferred { made_default: true }),
        "a fresh home gets Meta as its default"
    );
    assert_eq!(
        writes(&rig),
        vec![
            json!({ "providers": [{ "provider": "meta", "key": "sk-secret-123" }] }),
            json!({ "set": { "defaultProvider": "meta" } }),
        ]
    );
    assert!(admin.child.killed(), "the settings server is closed");
    let serve = rig
        .spawner
        .args()
        .into_iter()
        .find(|args| args.starts_with("serve --host"))
        .expect("a settings server");
    assert!(
        serve.ends_with(
            "--name pw-admin-key --daemon attach --exit-on-stdin-eof --json --allow-admin"
        ),
        "{serve}"
    );
}

#[tokio::test]
async fn a_shared_key_leaves_a_preference_the_user_has() {
    let rig = Rig::new(false).await;
    let _admin = rig.serve();
    rig.mock.on("PolywrightUpdateConfig", updated()).on(
        "PolywrightConfig",
        config(&[], "anthropic", &["anthropic", "meta"]),
    );
    assert_eq!(
        share_key(lev(), &rig.parts(fast()), META_PROVIDER, &key()).await,
        Ok(left_out())
    );
    assert_eq!(writes(&rig).len(), 1, "only the key is written");
}

#[tokio::test]
async fn letting_specialists_use_meta_puts_it_after_the_default() {
    let rig = Rig::new(false).await;
    let admin = rig.serve();
    rig.mock
        .on(
            "PolywrightConfig",
            config(&[], "anthropic", &["anthropic", "meta"]),
        )
        .on("PolywrightUpdateConfig", updated());
    assert_eq!(
        prefer_provider(lev(), &rig.parts(fast()), META_PROVIDER).await,
        Ok(ProviderPreference::Preferred {
            made_default: false
        })
    );
    assert_eq!(
        writes(&rig),
        vec![json!({ "set": { "providerOrder": ["anthropic", "meta"] } })]
    );
    assert!(admin.child.killed(), "the settings server is closed");
    assert!(rig.spawner.args().iter().any(|args| args.ends_with(
        "--name pw-admin-prefer --daemon attach --exit-on-stdin-eof --json --allow-admin"
    )));
}

#[test]
fn preferring_without_a_runtime_makes_its_own() {
    let spawner = Arc::new(FakeSpawner::default());
    spawner.on("--version", failed("", "broken"));
    let parts = crate::LeviathParts {
        host: Arc::new(crate::mock_tests::FakeHost::plain()),
        spawner,
        timings: fast(),
    };
    let refused = prefer_meta_now(&parts);
    assert!(
        format!("{refused:?}").contains("lev --version"),
        "{refused:?}"
    );
}

#[tokio::test]
async fn the_preference_is_read_without_admin_rights() {
    let rig = Rig::new(false).await;
    let reader = rig.serve();
    rig.mock.on(
        "PolywrightConfig",
        config(&[], "anthropic", &["anthropic", "meta"]),
    );
    assert_eq!(
        read_preference(lev(), &rig.parts(fast()), META_PROVIDER).await,
        left_out()
    );
    assert!(reader.child.killed(), "the reading server is closed");
    let serve = rig
        .spawner
        .args()
        .into_iter()
        .find(|args| args.starts_with("serve --host"))
        .expect("a reading server");
    assert!(
        serve.ends_with("--name pw-read-read --daemon attach --exit-on-stdin-eof --json"),
        "{serve}"
    );
    assert!(writes(&rig).is_empty());
}

#[tokio::test]
async fn a_preference_that_cannot_be_read_is_unknown() {
    let _t = polywright_testkit::tracing_guard();
    // The daemon is stopped: nothing is started to read it.
    let rig = Rig::new(false).await;
    let spawner = Arc::new(FakeSpawner::default());
    spawner
        .capable()
        .on(STATUS, ok(&daemon_status(false, None)));
    let stopped = Rig {
        mock: rig.mock.clone(),
        spawner,
    };
    assert_eq!(
        read_preference(lev(), &stopped.parts(fast()), META_PROVIDER).await,
        ProviderPreference::Unknown
    );
    assert_eq!(
        stopped.spawner.args(),
        vec!["--version", "serve --help", STATUS]
    );
    // The config cannot be read.
    let reader = rig.serve();
    rig.mock
        .on("PolywrightConfig", gql_error("INTERNAL", "no config"));
    assert_eq!(
        read_preference(lev(), &rig.parts(fast()), META_PROVIDER).await,
        ProviderPreference::Unknown
    );
    assert!(reader.child.killed());
}

#[test]
fn reading_without_a_runtime_makes_its_own() {
    let _t = polywright_testkit::tracing_guard();
    let spawner = Arc::new(FakeSpawner::default());
    spawner.on("--version", failed("", "broken"));
    let parts = crate::LeviathParts {
        host: Arc::new(crate::mock_tests::FakeHost::plain()),
        spawner,
        timings: fast(),
    };
    assert_eq!(meta_preference_now(&parts), ProviderPreference::Unknown);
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
