//! Giving a provider its key, signing in and out, reading and changing the
//! preference, and stopping a sandbox's daemon, against a fake `lev` and the
//! mock settings server.

use std::io::ErrorKind;
use std::sync::{Arc, Mutex};

use serde_json::json;

use super::*;
use crate::mock_tests::{
    FakeSpawner, Rig, STATUS, daemon_status, data, error, failed, fast, gql_error, ok,
};
use polywright_core::provider_commands::SIGN_IN_UNFINISHED;

fn key() -> Secret {
    Secret::new("sk-secret-123".into())
}

fn lev() -> Option<&'static Path> {
    Some(Path::new("/opt/lev"))
}

fn updated() -> crate::mock_tests::Reply {
    data(json!({ "updateConfig": { "config": { "gateways": [] } } }))
}

/// A config with Anthropic, OpenRouter and Codex, those in `enabled` set up.
fn config(order: &[&str], default: &str, enabled: &[&str]) -> crate::mock_tests::Reply {
    let rows: Vec<serde_json::Value> = ["anthropic", "openrouter", "codex"]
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

fn states(signed_in: bool) -> crate::mock_tests::Reply {
    data(json!({ "providers": { "cursor": null, "results": [
        { "name": "codex", "enabled": true, "signedIn": signed_in, "account": null, "plan": null }
    ] } }))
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

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(ToString::to_string).collect()
}

/// Parts whose `lev --version` fails, so nothing is started.
fn broken() -> crate::LeviathParts {
    let spawner = Arc::new(FakeSpawner::default());
    spawner.on("--version", failed("", "broken"));
    crate::LeviathParts {
        host: Arc::new(crate::mock_tests::FakeHost::plain()),
        spawner,
        timings: fast(),
    }
}

fn says_lev_is_broken<T: std::fmt::Debug>(result: T) {
    let text = format!("{result:?}");
    assert!(text.contains("lev --version"), "{text}");
}

/// The `lev serve` a settings server was started with.
fn serve(rig: &Rig) -> String {
    rig.spawner
        .args()
        .into_iter()
        .find(|args| args.starts_with("serve --host"))
        .expect("a settings server")
}

#[tokio::test]
async fn a_shared_key_is_written_through_a_settings_server_that_is_then_closed() {
    let rig = Rig::new(false).await;
    let admin = rig.serve();
    rig.mock.on("PolywrightUpdateConfig", updated()).on(
        "PolywrightConfig",
        config(&[], "anthropic", &["openrouter"]),
    );
    assert_eq!(
        share_key(lev(), &rig.parts(fast()), "openrouter", &key()).await,
        Ok(PreferenceChange {
            standing: ProviderPreference::Preferred { made_default: true },
            added: names(&["openrouter"]),
        }),
        "a fresh home gets the provider as its default"
    );
    assert_eq!(
        writes(&rig),
        vec![
            json!({ "providers": [{ "provider": "openrouter", "key": "sk-secret-123" }] }),
            json!({ "set": { "defaultProvider": "openrouter" } }),
        ]
    );
    assert!(admin.child.killed(), "the settings server is closed");
    let serve = serve(&rig);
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
        config(&[], "anthropic", &["anthropic", "openrouter"]),
    );
    assert_eq!(
        share_key(lev(), &rig.parts(fast()), "openrouter", &key()).await,
        Ok(PreferenceChange::unchanged(left_out()))
    );
    assert_eq!(writes(&rig).len(), 1, "only the key is written");
}

#[tokio::test]
async fn letting_specialists_use_a_provider_puts_it_after_the_user_s_own() {
    let rig = Rig::new(false).await;
    let admin = rig.serve();
    rig.mock
        .on(
            "PolywrightConfig",
            config(
                &["codex"],
                "anthropic",
                &["anthropic", "openrouter", "codex"],
            ),
        )
        .on("PolywrightUpdateConfig", updated());
    assert_eq!(
        prefer_provider(lev(), &rig.parts(fast()), "openrouter", &names(&["codex"])).await,
        Ok(PreferenceChange {
            standing: ProviderPreference::Preferred {
                made_default: false
            },
            added: names(&["openrouter"]),
        })
    );
    assert_eq!(
        writes(&rig),
        vec![json!({ "set": { "providerOrder": ["openrouter", "codex"] } })]
    );
    assert!(admin.child.killed(), "the settings server is closed");
    assert!(serve(&rig).ends_with(
        "--name pw-admin-prefer --daemon attach --exit-on-stdin-eof --json --allow-admin"
    ));
}

#[tokio::test]
async fn filling_the_default_uses_a_settings_server_of_its_own() {
    let rig = Rig::new(false).await;
    let admin = rig.serve();
    rig.mock
        .on("PolywrightConfig", config(&[], "anthropic", &["codex"]))
        .on("PolywrightUpdateConfig", updated());
    let filled = fill_default(lev(), &rig.parts(fast()), "codex").await;
    assert_eq!(filled.map(|change| change.added), Ok(names(&["codex"])));
    assert!(admin.child.killed());
    assert!(serve(&rig).contains("--name pw-admin-default "));
}

#[tokio::test]
async fn withdrawing_a_provider_uses_a_settings_server_of_its_own() {
    let rig = Rig::new(false).await;
    let admin = rig.serve();
    rig.mock
        .on(
            "PolywrightConfig",
            config(&["openrouter", "codex"], "openrouter", &["codex"]),
        )
        .on("PolywrightUpdateConfig", updated());
    let parts = rig.parts(fast());
    let withdrawn = withdraw_provider(
        lev(),
        &parts,
        "openrouter",
        Some(&["openrouter".to_string(), "codex".to_string()][..]),
    )
    .await;
    let promoted = Some("codex".to_string());
    assert_eq!(withdrawn.map(|w| w.promoted), Ok(promoted));
    assert!(admin.child.killed());
    assert!(serve(&rig).contains("--name pw-admin-withdraw "));
    assert_eq!(
        writes(&rig),
        vec![json!({ "set": { "providerOrder": ["codex"], "defaultProvider": "codex" } })]
    );
}

#[tokio::test]
async fn withdrawing_leaves_a_default_polywright_did_not_fill() {
    let rig = Rig::new(false).await;
    let _admin = rig.serve();
    rig.mock
        .on(
            "PolywrightConfig",
            config(&["openrouter", "codex"], "openrouter", &["codex"]),
        )
        .on("PolywrightUpdateConfig", updated());
    let parts = rig.parts(fast());
    let withdrawn = withdraw_provider(lev(), &parts, "openrouter", None).await;
    assert_eq!(withdrawn.map(|w| w.promoted), Ok(None));
    assert_eq!(
        writes(&rig),
        vec![json!({ "set": { "providerOrder": ["codex"] } })]
    );
}

#[tokio::test]
async fn the_preference_is_read_without_admin_rights() {
    let rig = Rig::new(false).await;
    let reader = rig.serve();
    rig.mock.on(
        "PolywrightConfig",
        config(&[], "anthropic", &["anthropic", "openrouter"]),
    );
    assert_eq!(
        read_preference(lev(), &rig.parts(fast()), "openrouter").await,
        left_out()
    );
    assert!(reader.child.killed(), "the reading server is closed");
    let serve = serve(&rig);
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
        read_preference(lev(), &stopped.parts(fast()), "openrouter").await,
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
        read_preference(lev(), &rig.parts(fast()), "openrouter").await,
        ProviderPreference::Unknown
    );
    assert!(reader.child.killed());
}

#[tokio::test]
async fn providers_and_sign_ins_are_read_in_one_reading_server() {
    let rig = Rig::new(false).await;
    let reader = rig.serve();
    rig.mock
        .on(
            "PolywrightConfig",
            config(&["openrouter"], "anthropic", &["openrouter"]),
        )
        .on("PolywrightProviderStates", states(true));
    let ((known, order), states) = read_providers(lev(), &rig.parts(fast()))
        .await
        .expect("read");
    assert_eq!(known.len(), 3);
    assert_eq!(order, names(&["openrouter"]));
    assert_eq!(states.len(), 1);
    assert!(reader.child.killed());
    assert!(serve(&rig).contains("--name pw-read-providers "));
    assert!(writes(&rig).is_empty());
}

#[tokio::test]
async fn providers_that_cannot_be_read_are_an_error() {
    let rig = Rig::new(false).await;
    let _reader = rig.serve();
    rig.mock
        .on("PolywrightConfig", gql_error("INTERNAL", "no config"))
        .on("PolywrightProviderStates", states(false));
    assert!(read_providers(lev(), &rig.parts(fast())).await.is_err());
    // The config reads, but the sign-ins do not.
    let rig = Rig::new(false).await;
    let _reader = rig.serve();
    rig.mock
        .on("PolywrightConfig", config(&[], "anthropic", &[]))
        .on(
            "PolywrightProviderStates",
            gql_error("INTERNAL", "no store"),
        );
    assert!(read_providers(lev(), &rig.parts(fast())).await.is_err());
}

#[tokio::test]
async fn sign_in_states_are_read_without_admin_rights() {
    let rig = Rig::new(false).await;
    let reader = rig.serve();
    rig.mock.on("PolywrightProviderStates", states(true));
    let states = provider_states(lev(), &rig.parts(fast())).await;
    assert_eq!(states.map(|states| states[0].signed_in), Ok(true));
    assert!(reader.child.killed());
    assert!(serve(&rig).contains("--name pw-read-states "));
}

#[tokio::test]
async fn a_sign_in_opens_the_browser_then_waits_for_the_grant() {
    let rig = Rig::new(false).await;
    let admin = rig.serve();
    rig.mock
        .on(
            "PolywrightSignIn",
            data(json!({ "signInProvider": { "authorizeUrl": "https://auth.example/x" } })),
        )
        .on(
            "PolywrightProvider",
            data(json!({ "provider": { "enabled": false, "signedIn": false } })),
        )
        .on(
            "PolywrightProvider",
            data(json!({ "provider": { "enabled": true, "signedIn": true } })),
        )
        .on("PolywrightConfig", config(&[], "anthropic", &["codex"]))
        .on("PolywrightUpdateConfig", updated());
    let opened = Mutex::new(Vec::new());
    let how = ConnectHow::SignIn {
        provider: "codex".into(),
    };
    let outcome = connect(lev(), &rig.parts(fast()), &how, None, &|url| {
        opened.lock().unwrap().push(url);
    })
    .await;
    assert_eq!(
        outcome.map(|change| change.added),
        Ok(names(&["codex"])),
        "the preference is filled in the same session"
    );
    assert_eq!(*opened.lock().unwrap(), ["https://auth.example/x"]);
    assert_eq!(
        writes(&rig),
        vec![json!({ "set": { "defaultProvider": "codex" } })]
    );
    assert!(admin.child.killed(), "closed once the grant is in");
    assert_eq!(
        rig.spawner
            .args()
            .iter()
            .filter(|args| args.starts_with("serve --host"))
            .count(),
        1,
        "one settings server for the sign-in and the preference"
    );
    assert!(serve(&rig).contains("--name pw-admin-connect "));
}

#[tokio::test]
async fn a_sign_in_that_never_finishes_is_refused() {
    let rig = Rig::new(false).await;
    let _admin = rig.serve();
    rig.mock
        .on(
            "PolywrightSignIn",
            data(json!({ "signInProvider": { "authorizeUrl": "https://auth.example/x" } })),
        )
        .on(
            "PolywrightProvider",
            data(json!({ "provider": { "enabled": false, "signedIn": false } })),
        );
    let timings = crate::Timings {
        sign_in: std::time::Duration::from_millis(50),
        ..fast()
    };
    let how = ConnectHow::SignIn {
        provider: "codex".into(),
    };
    assert_eq!(
        connect(lev(), &rig.parts(timings), &how, None, &|_| {}).await,
        Err(BackendError::Unavailable(SIGN_IN_UNFINISHED.into()))
    );
}

#[tokio::test]
async fn a_key_connects_at_once_and_a_refusal_never_repeats_it() {
    let rig = Rig::new(false).await;
    let _admin = rig.serve();
    rig.mock.on("PolywrightUpdateConfig", updated()).on(
        "PolywrightConfig",
        config(&[], "anthropic", &["anthropic", "openrouter"]),
    );
    let how = ConnectHow::ApiKey {
        provider: "openrouter".into(),
        get_key_url: None,
        steps: Vec::new(),
    };
    let parts = rig.parts(fast());
    assert_eq!(
        connect(lev(), &parts, &how, Some(&key()), &|_| {}).await,
        Ok(PreferenceChange::unchanged(left_out()))
    );
    let rig = Rig::new(false).await;
    let _admin = rig.serve();
    let parts = rig.parts(fast());
    rig.mock.on(
        "PolywrightUpdateConfig",
        gql_error("BAD_USER_INPUT", "sk-secret-123 is no good"),
    );
    assert_eq!(
        connect(lev(), &parts, &how, Some(&key()), &|_| {}).await,
        Err(BackendError::Rejected(
            "*** is no good (BAD_USER_INPUT)".into()
        ))
    );
    // No key at all is refused before anything starts.
    let refused = connect(lev(), &parts, &how, None, &|_| {}).await;
    assert!(
        matches!(refused, Err(BackendError::Rejected(_))),
        "{refused:?}"
    );
}

#[tokio::test]
async fn signing_out_and_forgetting_a_key_use_settings_servers() {
    let rig = Rig::new(false).await;
    let signing_out = rig.serve();
    rig.mock
        .on(
            "PolywrightSignOut",
            data(json!({ "signOutProvider": { "provider": { "name": "codex", "signedIn": false } } })),
        )
        .on("PolywrightUpdateConfig", updated());
    assert_eq!(sign_out(lev(), &rig.parts(fast()), "codex").await, Ok(()));
    assert!(signing_out.child.killed());
    let forgetting = rig.serve();
    assert_eq!(
        forget_key(lev(), &rig.parts(fast()), "openrouter").await,
        Ok(())
    );
    assert!(forgetting.child.killed());
    assert_eq!(
        writes(&rig),
        vec![json!({ "providers": [{ "provider": "openrouter", "clearKey": true }] })]
    );
}

#[test]
fn every_blocking_call_makes_its_own_runtime() {
    let _t = polywright_testkit::tracing_guard();
    let parts = broken();
    says_lev_is_broken(share_key_now(&parts, "openrouter", &key()));
    says_lev_is_broken(prefer_now(&parts, "openrouter", &[]));
    says_lev_is_broken(fill_default_now(&parts, "openrouter"));
    says_lev_is_broken(read_providers_now(&parts));
    says_lev_is_broken(provider_states_now(&parts));
    says_lev_is_broken(sign_out_now(&parts, "codex"));
    says_lev_is_broken(forget_key_now(&parts, "openrouter"));
    says_lev_is_broken(withdraw_now(&parts, "openrouter", None));
    let how = ConnectHow::SignIn {
        provider: "codex".into(),
    };
    says_lev_is_broken(connect_now(&parts, &how, None, &|_| {}));
    assert_eq!(
        read_preference_now(&parts, "openrouter"),
        ProviderPreference::Unknown
    );
}

#[tokio::test]
async fn a_refused_key_never_repeats_it() {
    let rig = Rig::new(false).await;
    let admin = rig.serve();
    rig.mock.on(
        "PolywrightUpdateConfig",
        gql_error("BAD_USER_INPUT", "sk-secret-123 is not a key it takes"),
    );
    let refused = share_key(lev(), &rig.parts(fast()), "openrouter", &key()).await;
    assert_eq!(
        refused,
        Err(BackendError::Rejected(
            "*** is not a key it takes (BAD_USER_INPUT)".into()
        ))
    );
    assert!(admin.child.killed());
}

#[tokio::test]
async fn a_settings_server_that_cannot_start_is_reported() {
    let parts = broken();
    says_lev_is_broken(share_key(lev(), &parts, "openrouter", &key()).await);
    says_lev_is_broken(prefer_provider(lev(), &parts, "openrouter", &[]).await);
    says_lev_is_broken(fill_default(lev(), &parts, "openrouter").await);
    says_lev_is_broken(read_providers(lev(), &parts).await);
    says_lev_is_broken(provider_states(lev(), &parts).await);
    says_lev_is_broken(sign_out(lev(), &parts, "codex").await);
    says_lev_is_broken(forget_key(lev(), &parts, "openrouter").await);
    says_lev_is_broken(withdraw_provider(lev(), &parts, "openrouter", None).await);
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

#[tokio::test]
async fn an_older_lev_cannot_sign_out_or_forget_a_key_from_the_start_page() {
    let mock = crate::mock_tests::Mock::start().await;
    mock.on("PolywrightProbe", crate::mock_tests::probe_reply(false));
    mock.on(
        "PolywrightAdminProbe",
        data(json!({ "SignOutProviderRequest": null, "ProviderConfigWrite": null })),
    );
    let spawner = Arc::new(FakeSpawner::default());
    spawner.healthy();
    let rig = Rig { mock, spawner };
    let _signing_out = rig.serve();
    assert_eq!(
        sign_out(lev(), &rig.parts(fast()), "codex").await,
        Err(BackendError::Outdated {
            needs: "sign out of a provider".into()
        })
    );
    let _forgetting = rig.serve();
    assert_eq!(
        forget_key(lev(), &rig.parts(fast()), "openrouter").await,
        Err(BackendError::Outdated {
            needs: "forget a provider's key".into()
        })
    );
    assert!(writes(&rig).is_empty());
    assert!(rig.mock.requests("PolywrightSignOut").is_empty());
}
