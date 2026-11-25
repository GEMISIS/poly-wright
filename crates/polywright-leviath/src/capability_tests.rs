//! Tests for connecting providers and installing the web tools through
//! [`LeviathBackend`]: the window's sidecar and the settings server are both
//! fake `lev serve` processes answering from one mock.

use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::Arc;

use leviath_core::mime::registry::MimeRow;
use polywright_backend::{Backend, RunFile};
use serde_json::{Value, json};

use super::*;
use crate::catalog::tests::{bundled, installed};
use crate::mock_tests::{FakeSpawner, Rig, SpawnScript, data, eventually, failed, fast, gql_error};
use crate::{LeviathConfig, Timings};

fn backend(rig: &Rig, timings: Timings) -> LeviathBackend {
    let config = LeviathConfig {
        workdir_root: PathBuf::from("/p"),
        lev: Some(PathBuf::from("/opt/lev")),
        window: "w1".into(),
    };
    LeviathBackend::with_parts(config, rig.parts(timings))
}

fn key() -> Secret {
    Secret::new("sk-secret-123".into())
}

fn api_key() -> ConnectHow {
    ConnectHow::ApiKey {
        provider: "openai".into(),
        get_key_url: None,
        steps: Vec::new(),
    }
}

fn sign_in() -> ConnectHow {
    ConnectHow::SignIn {
        provider: "codex".into(),
    }
}

fn updated() -> crate::mock_tests::Reply {
    data(json!({ "updateConfig": { "config": { "gateways": [] } } }))
}

fn refreshed() -> crate::mock_tests::Reply {
    data(json!({ "refreshModels": { "models": [] } }))
}

fn serve_args(rig: &Rig) -> Vec<String> {
    rig.spawner
        .args()
        .into_iter()
        .filter(|args| args.starts_with("serve --host"))
        .collect()
}

#[tokio::test]
async fn reads_go_to_the_window_s_own_sidecar() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    rig.mock
        .on(
            "PolywrightConfig",
            data(json!({ "config": {
                "routing": { "providerOrder": ["openai"] },
                "providers": [{ "id": "openai", "name": "OpenAI", "auth": "API_KEY", "isEnabled": true }],
                "gateways": [],
            } })),
        )
        .on(
            "PolywrightModels",
            data(json!({ "models": { "cursor": null, "results": [{
                "modelId": "gpt", "providerName": "openai", "displayName": "GPT",
                "supportsTools": true, "inputTypes": ["image/*"], "outputTypes": ["text/*"],
            }] } })),
        )
        .on(
            "PolywrightValidateSpawn",
            data(json!({ "validateSpawn": { "__typename": "SpawnRejectedOutput", "issues": [
                { "path": "graph", "code": "INVALID", "message": "no stages", "hint": null },
            ] } })),
        )
        .on(
            "PolywrightMcpServers",
            data(json!({ "mcpServers": { "cursor": null, "results": [
                { "name": "github", "command": "docker", "args": ["run", "ghcr.io/github/github-mcp-server"], "url": null, "configError": null },
            ] } })),
        )
        .on(
            "PolywrightWorkers",
            data(json!({ "run": { "children": { "cursor": null, "results": [
                { "id": "run_w", "status": "RUNNING", "finalOutput": { "content": "{}", "stage": "build_panel" } },
            ] } } })),
        )
        .on(
            "PolywrightCancel",
            data(json!({ "cancelRun": { "run": { "id": "run_w", "status": "CANCELLED" }, "warnings": [] } })),
        )
        .on(
            "PolywrightRegion",
            data(json!({ "run": { "context": { "regions": [
                { "name": "plan", "content": "Make index.html" },
            ] } } })),
        )
        .on(
            "PolywrightAgentDetail",
            data(json!({ "run": { "finalOutput": null, "logs": "checking\n" } })),
        )
        .on(
            "PolywrightStageTimes",
            data(json!({ "run": {
                "stages": { "results": [{ "name": "plan", "startedAt": 10, "endedAt": 49 }] },
                "inferences": { "cursor": null, "results": [{ "stage": "plan", "durationMs": 30000 }] },
            } })),
        )
        .on(
            "PolywrightAnsweredBy",
            data(json!({ "run": { "inferences": { "cursor": null, "results": [
                { "model": "acme/writer" },
            ] } } })),
        )
        .on(
            "PolywrightLastTry",
            data(json!({ "run": { "inferences": { "results": [
                { "model": "acme/writer", "outcome": { "kind": "FAILED" } },
            ] } } })),
        );
    let backend = backend(&rig, fast());
    let models = backend.models().await.expect("models");
    assert_eq!(models[0].display_name.as_deref(), Some("GPT"));
    let (providers, order) = backend.providers().await.expect("providers");
    assert_eq!((providers.len(), order), (1, vec!["openai".to_string()]));
    assert_eq!(
        backend.validate_graph(json!({})).await,
        Ok(vec!["graph: no stages".to_string()])
    );
    assert_eq!(
        rig.mock.requests("PolywrightValidateSpawn")[0].variables["request"]["workdir"],
        "/p"
    );
    let servers = backend.mcp_servers().await.expect("servers");
    assert_eq!(servers.len(), 1);
    assert!(servers[0].is_github());
    let outputs = backend
        .worker_outputs("run_1".into())
        .await
        .expect("outputs");
    assert_eq!(outputs[0].stage, "build_panel");
    assert!(outputs[0].running);
    assert_eq!(
        rig.mock.requests("PolywrightWorkers")[0].variables["id"],
        "run_1"
    );
    // A worker whose answer is in is stopped by its own run.
    assert_eq!(backend.cancel_run("run_w".into()).await, Ok(()));
    assert_eq!(
        rig.mock.requests("PolywrightCancel")[0].variables,
        json!({ "id": "run_w" })
    );
    assert_eq!(
        backend.run_region("run_s".into(), "plan".into()).await,
        Ok(Some("Make index.html".to_string()))
    );
    let times = backend.stage_times("run_s".into()).await.expect("times");
    assert_eq!(
        (times[0].wall_ms, times[0].model_ms, times[0].calls),
        (Some(39_000), 30_000, 1)
    );
    assert_eq!(
        backend.answered_models("run_s".into(), "plan".into()).await,
        Ok(Some(vec!["acme/writer".to_string()]))
    );
    assert_eq!(
        backend.failed_on("run_s".into(), "plan".into()).await,
        Ok(Some("acme/writer".to_string()))
    );
    rig.mock
        .on_get("/api/runs/run_s/artifacts/frame", 200, b"\x89PNG");
    assert_eq!(
        backend
            .run_file("run_s".into(), RunFile::Artifact("frame".into()))
            .await,
        Ok(b"\x89PNG".to_vec())
    );
    rig.mock
        .on_get("/api/runs/run_s/blobs", 200, br#"{"items":[]}"#);
    assert_eq!(backend.run_parts("run_s".into()).await, Ok(vec![]));
    let detail = backend.agent_detail("run_w".into()).await.expect("detail");
    assert_eq!(detail.log, "checking\n");
    assert_eq!(serve_args(&rig).len(), 1, "no settings server for reads");
    backend.shutdown().await;
}

#[tokio::test]
async fn nothing_is_asked_of_a_leviath_that_is_not_ready() {
    let rig = Rig::new(false).await;
    let spawner = Arc::new(FakeSpawner::default());
    spawner.on("--version", failed("", "broken"));
    let rig = Rig {
        mock: rig.mock,
        spawner,
    };
    let backend = backend(&rig, fast());
    let unavailable = |result: Result<(), BackendError>| {
        assert!(
            matches!(result, Err(BackendError::Unavailable(_))),
            "{result:?}"
        );
    };
    unavailable(backend.models().await.map(drop));
    unavailable(backend.providers().await.map(drop));
    unavailable(backend.validate_graph(json!({})).await.map(drop));
    unavailable(backend.mcp_servers().await.map(drop));
    unavailable(backend.mime_rows().await.map(drop));
    unavailable(
        backend
            .upsert_mime_row("application/x-thing".into(), MimeRow::default())
            .await
            .map(drop),
    );
    unavailable(backend.worker_outputs("run_1".into()).await.map(drop));
    unavailable(backend.cancel_run("run_1".into()).await);
    unavailable(
        backend
            .run_region("run_1".into(), "plan".into())
            .await
            .map(drop),
    );
    unavailable(backend.stage_times("run_1".into()).await.map(drop));
    unavailable(
        backend
            .answered_models("run_1".into(), "plan".into())
            .await
            .map(drop),
    );
    unavailable(
        backend
            .failed_on("run_1".into(), "plan".into())
            .await
            .map(drop),
    );
    unavailable(backend.run_parts("run_1".into()).await.map(drop));
    unavailable(backend.run_outputs("run_1".into()).await.map(drop));
    unavailable(backend.child_outputs("run_1".into()).await.map(drop));
    unavailable(
        backend
            .run_file("run_1".into(), RunFile::Blob("ab".into()))
            .await
            .map(drop),
    );
    unavailable(backend.agent_detail("run_1".into()).await.map(drop));
    unavailable(backend.blueprints(Vec::new()).await.map(drop));
    unavailable(
        backend
            .install_blueprint("polywright-coder".into(), "m".into())
            .await
            .map(drop),
    );
    unavailable(
        backend
            .update_blueprint("polywright-coder".into(), "d".into(), "m".into())
            .await
            .map(drop),
    );
    unavailable(backend.installed_agents().await.map(drop));
    unavailable(
        backend
            .remove_blueprint("tidy".into(), "d".into())
            .await
            .map(drop),
    );
    unavailable(backend.connect(api_key(), Some(key())).await.map(drop));
    unavailable(backend.install_web_tools(None).await);
    unavailable(backend.web_tools_ready().await.map(drop));
    unavailable(
        backend
            .share_key("openrouter".into(), key())
            .await
            .map(drop),
    );
    unavailable(backend.append_provider("openrouter".into()).await.map(drop));
    unavailable(backend.forget_key("openrouter".into()).await);
    unavailable(
        backend
            .withdraw_provider("openrouter".into())
            .await
            .map(drop),
    );
    unavailable(backend.sign_out("codex".into()).await);
    unavailable(backend.provider_states().await.map(drop));
}

/// A config with Anthropic, OpenRouter and Codex, those in `enabled` set up.
fn config(order: &[&str], enabled: &[&str]) -> crate::mock_tests::Reply {
    let rows: Vec<Value> = ["anthropic", "openrouter", "codex"]
        .iter()
        .map(|id| {
            json!({ "id": id, "name": id, "auth": "API_KEY", "isEnabled": enabled.contains(id) })
        })
        .collect();
    data(json!({ "config": {
        "routing": { "providerOrder": order },
        "providers": rows,
        "gateways": [],
    } }))
}

fn update_writes(rig: &Rig) -> Vec<Value> {
    rig.mock
        .requests("PolywrightUpdateConfig")
        .into_iter()
        .map(|request| request.variables["request"].clone())
        .collect()
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(ToString::to_string).collect()
}

#[tokio::test]
async fn a_shared_key_fills_an_empty_preference_in_the_same_session() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let admin = rig.serve();
    rig.mock
        .on("PolywrightUpdateConfig", updated())
        .on("PolywrightConfig", config(&[], &["openrouter"]))
        .on("PolywrightRefreshModels", refreshed());
    let backend = backend(&rig, fast());
    assert_eq!(
        backend.share_key("openrouter".into(), key()).await,
        Ok(PreferenceChange {
            standing: polywright_core::setup::ProviderPreference::Preferred,
            added: names(&["openrouter"]),
        })
    );
    assert_eq!(
        update_writes(&rig),
        vec![
            json!({ "providers": [{ "provider": "openrouter", "key": "sk-secret-123" }] }),
            json!({ "set": { "providerOrder": ["openrouter"] } }),
        ]
    );
    assert_eq!(serve_args(&rig).len(), 2, "one settings server for both");
    assert!(admin.child.killed());
    assert_eq!(
        rig.mock.requests("PolywrightRefreshModels")[0].variables,
        json!({ "request": { "provider": "openrouter" } })
    );
    backend.shutdown().await;
}

#[tokio::test]
async fn sharing_a_key_reports_each_way_it_can_fail() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    rig.spawner
        .spawn_next(SpawnScript::Fail(ErrorKind::PermissionDenied));
    let backend = backend(&rig, fast());
    let refused = backend.share_key("openrouter".into(), key()).await;
    assert!(
        matches!(refused, Err(BackendError::Unavailable(_))),
        "{refused:?}"
    );

    let admin = rig.serve();
    rig.mock
        .on(
            "PolywrightUpdateConfig",
            gql_error("BAD_USER_INPUT", "sk-secret-123 is not a key it takes"),
        )
        .on("PolywrightUpdateConfig", updated())
        .on(
            "PolywrightConfig",
            config(&["anthropic"], &["anthropic", "openrouter"]),
        );
    assert_eq!(
        backend.share_key("openrouter".into(), key()).await,
        Err(BackendError::Rejected(
            "*** is not a key it takes (BAD_USER_INPUT)".into()
        ))
    );
    assert!(admin.child.killed());
    assert!(rig.mock.requests("PolywrightRefreshModels").is_empty());

    let _admin = rig.serve();
    let unrefreshed = backend.share_key("openrouter".into(), key()).await;
    assert!(
        format!("{unrefreshed:?}").contains("could not list its models yet"),
        "{unrefreshed:?}"
    );
    backend.shutdown().await;
}

#[tokio::test]
async fn letting_specialists_use_a_provider_appends_it_through_a_settings_server() {
    let rig = Rig::new(false).await;
    let admin = rig.serve();
    rig.mock
        .on(
            "PolywrightConfig",
            config(&["anthropic"], &["anthropic", "openrouter"]),
        )
        .on("PolywrightUpdateConfig", updated());
    let backend = backend(&rig, fast());
    assert_eq!(
        backend.append_provider("openrouter".into()).await,
        Ok(PreferenceChange {
            standing: polywright_core::setup::ProviderPreference::Preferred,
            added: names(&["openrouter"]),
        })
    );
    assert_eq!(
        update_writes(&rig),
        vec![json!({ "set": { "providerOrder": ["anthropic", "openrouter"] } })]
    );
    assert!(admin.child.killed());
    let serves = serve_args(&rig);
    assert!(serves[0].ends_with("--allow-admin"), "{serves:?}");
    backend.shutdown().await;
}

#[tokio::test]
async fn adding_after_a_sign_in_and_signing_out_each_use_a_settings_server() {
    let rig = Rig::new(false).await;
    let filling = rig.serve();
    rig.mock
        .on("PolywrightConfig", config(&[], &["codex"]))
        .on("PolywrightUpdateConfig", updated())
        .on(
            "PolywrightSignOut",
            data(json!({ "signOutProvider": { "provider": { "name": "codex", "signedIn": false } } })),
        );
    let backend = backend(&rig, fast());
    let filled = backend
        .append_provider("codex".into())
        .await
        .expect("added");
    assert_eq!(filled.added, names(&["codex"]));
    assert!(filling.child.killed());
    let signing_out = rig.serve();
    assert_eq!(backend.sign_out("codex".into()).await, Ok(()));
    assert!(signing_out.child.killed());
    // Taking codex out finds nothing to change in this config, so writes
    // nothing.
    let withdrawing = rig.serve();
    let kept = backend.withdraw_provider("codex".into()).await;
    assert_eq!(kept, Ok(false), "codex is still turned on");
    assert!(withdrawing.child.killed());
    assert_eq!(
        update_writes(&rig),
        vec![json!({ "set": { "providerOrder": ["codex"] } })]
    );
    assert_eq!(
        rig.mock.requests("PolywrightSignOut")[0].variables,
        json!({ "request": { "provider": "codex" } })
    );
    assert!(
        serve_args(&rig)
            .iter()
            .all(|args| args.ends_with("--allow-admin"))
    );
    backend.shutdown().await;
}

#[tokio::test]
async fn a_forgotten_key_is_taken_out_then_the_catalog_refreshed() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let admin = rig.serve();
    rig.mock
        .on("PolywrightUpdateConfig", updated())
        .on("PolywrightRefreshModels", refreshed());
    let backend = backend(&rig, fast());
    assert_eq!(backend.forget_key("openrouter".into()).await, Ok(()));
    assert!(admin.child.killed());
    assert_eq!(
        update_writes(&rig),
        vec![json!({ "providers": [{ "provider": "openrouter", "clearKey": true }] })]
    );
    assert_eq!(
        rig.mock.requests("PolywrightRefreshModels")[0].variables,
        json!({ "request": { "provider": "openrouter" } })
    );
    backend.shutdown().await;
}

#[tokio::test]
async fn forgetting_says_when_leviath_refused_or_the_catalog_lagged() {
    // No settings server could start.
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    rig.spawner
        .spawn_next(SpawnScript::Fail(ErrorKind::PermissionDenied));
    let unstarted = backend(&rig, fast());
    let refused = unstarted.forget_key("openrouter".into()).await;
    assert!(
        matches!(refused, Err(BackendError::Unavailable(_))),
        "{refused:?}"
    );
    unstarted.shutdown().await;

    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let _admin = rig.serve();
    rig.mock
        .on(
            "PolywrightUpdateConfig",
            gql_error("BAD_USER_INPUT", "no key"),
        )
        .on("PolywrightRefreshModels", refreshed());
    let refusing = backend(&rig, fast());
    assert_eq!(
        refusing.forget_key("openrouter".into()).await,
        Err(BackendError::Rejected("no key (BAD_USER_INPUT)".into()))
    );
    assert!(rig.mock.requests("PolywrightRefreshModels").is_empty());
    refusing.shutdown().await;

    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let _admin = rig.serve();
    rig.mock
        .on("PolywrightUpdateConfig", updated())
        .on("PolywrightRefreshModels", gql_error("INTERNAL", "busy"));
    let backend = backend(&rig, fast());
    assert_eq!(
        backend.forget_key("meta".into()).await,
        Err(BackendError::Unavailable(
            "the key for that provider is gone, but Leviath could not list the models again yet"
                .into()
        ))
    );
    backend.shutdown().await;
}

#[tokio::test]
async fn sign_in_states_are_read_on_the_window_s_sidecar() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    rig.mock.on(
        "PolywrightProviderStates",
        data(json!({ "providers": { "cursor": null, "results": [
            { "name": "codex", "enabled": true, "signedIn": true, "account": "me", "plan": null }
        ] } })),
    );
    let backend = backend(&rig, fast());
    let states = backend.provider_states().await.expect("states");
    assert_eq!(states.len(), 1);
    assert!(states[0].signed_in);
    assert_eq!(serve_args(&rig).len(), 1, "no settings server for reads");
    backend.shutdown().await;
}

fn toml_row() -> Value {
    json!({
        "mimeType": "application/toml", "family": "text", "isText": true,
        "extensions": ["toml"], "magic": null, "standIn": null,
        "tokens": { "__typename": "PerByteOutput", "tokensPerByte": 0.25 },
    })
}

#[tokio::test]
async fn mime_rows_are_read_on_the_sidecar_and_written_by_a_settings_server() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let admin = rig.serve();
    rig.mock
        .on(
            "PolywrightMimeRows",
            data(json!({ "mimeRows": { "cursor": null, "results": [toml_row()] } })),
        )
        .on(
            "PolywrightUpsertMimeRow",
            data(json!({ "upsertMimeRow": { "mimeRow": toml_row() } })),
        );
    let backend = backend(&rig, fast());
    let rows = backend.mime_rows().await.expect("rows");
    assert_eq!(rows["application/toml"].text, Some(true));
    let row = MimeRow {
        text: Some(true),
        ..MimeRow::default()
    };
    let written = backend
        .upsert_mime_row("application/toml".into(), row)
        .await
        .expect("written");
    assert_eq!(written.extensions, Some(vec!["toml".to_string()]));
    assert!(admin.child.killed());
    let serves = serve_args(&rig);
    assert!(serves[1].ends_with("--allow-admin"), "{serves:?}");
    backend.shutdown().await;
}

#[tokio::test]
async fn a_key_is_written_by_a_settings_server_and_the_catalog_refreshed() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let admin = rig.serve();
    rig.mock
        .on("PolywrightUpdateConfig", updated())
        .on("PolywrightRefreshModels", refreshed());
    let backend = backend(&rig, fast());
    assert_eq!(
        backend.connect(api_key(), Some(key())).await,
        Ok(ConnectOutcome::Done)
    );
    assert!(admin.child.killed(), "the settings server is closed");
    let serves = serve_args(&rig);
    assert!(!serves[0].contains("--allow-admin"), "{serves:?}");
    assert!(
        serves[1].ends_with(
            "--name pw-admin-w1 --daemon attach --exit-on-stdin-eof --json --allow-admin"
        ),
        "{serves:?}"
    );
    assert_eq!(
        rig.mock.requests("PolywrightRefreshModels")[0].variables,
        json!({ "request": { "provider": "openai" } })
    );
    backend.shutdown().await;
}

#[tokio::test]
async fn a_missing_key_is_refused_before_anything_starts() {
    let rig = Rig::new(false).await;
    let backend = backend(&rig, fast());
    assert_eq!(
        backend.connect(api_key(), None).await,
        Err(BackendError::Rejected(
            "openai needs an API key to connect".into()
        ))
    );
    assert!(rig.spawner.args().is_empty());
}

#[tokio::test]
async fn a_refused_write_closes_its_server_and_never_repeats_the_key() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let admin = rig.serve();
    rig.mock.on(
        "PolywrightUpdateConfig",
        gql_error("BAD_USER_INPUT", "sk-secret-123 is not a key openai takes"),
    );
    let backend = backend(&rig, fast());
    assert_eq!(
        backend.connect(api_key(), Some(key())).await,
        Err(BackendError::Rejected(
            "*** is not a key openai takes (BAD_USER_INPUT)".into()
        ))
    );
    assert!(admin.child.killed());
    assert!(rig.mock.requests("PolywrightRefreshModels").is_empty());
    backend.shutdown().await;
}

#[tokio::test]
async fn a_settings_server_that_will_not_start_or_a_refresh_that_fails_is_reported() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    rig.spawner
        .spawn_next(SpawnScript::Fail(ErrorKind::PermissionDenied));
    let backend = backend(&rig, fast());
    let refused = backend.connect(api_key(), Some(key())).await;
    assert!(
        matches!(refused, Err(BackendError::Unavailable(_))),
        "{refused:?}"
    );

    let _admin = rig.serve();
    rig.mock.on("PolywrightUpdateConfig", updated());
    let refreshed = backend.connect(api_key(), Some(key())).await;
    assert!(
        format!("{refreshed:?}").contains("could not list its models yet"),
        "{refreshed:?}"
    );
    backend.shutdown().await;
}

fn sign_in_started() -> crate::mock_tests::Reply {
    data(json!({ "signInProvider": { "authorizeUrl": "http://localhost:1455/auth" } }))
}

fn signed(signed_in: bool) -> crate::mock_tests::Reply {
    data(json!({ "provider": { "enabled": true, "signedIn": signed_in } }))
}

#[tokio::test]
async fn a_sign_in_keeps_its_server_up_until_the_user_finishes() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let admin = rig.serve();
    let (gate, reply) = crate::mock_tests::held(signed(true));
    rig.mock
        .on("PolywrightSignIn", sign_in_started())
        .on("PolywrightProvider", reply)
        .on("PolywrightRefreshModels", refreshed());
    let backend = backend(&rig, fast());
    assert_eq!(
        backend.connect(sign_in(), None).await,
        Ok(ConnectOutcome::OpenInBrowser {
            url: "http://localhost:1455/auth".into()
        })
    );
    rig.mock.wait_for("PolywrightProvider", 1).await;
    assert!(!admin.child.killed(), "the sign-in listens inside it");
    gate.send_replace(true);
    rig.mock.wait_for("PolywrightRefreshModels", 1).await;
    eventually("the settings server to close", &mut || admin.child.killed()).await;
    // The refresh's answer is read before the window closes.
    eventually("the sign-in to end", &mut || {
        let waiting = backend.sign_ins.lock().unwrap();
        waiting.iter().all(tokio::task::JoinHandle::is_finished)
    })
    .await;
    backend.shutdown().await;
}

#[tokio::test]
async fn a_sign_in_that_lapses_or_whose_refresh_fails_ends_quietly() {
    let _t = polywright_testkit::tracing_guard();
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let first = rig.serve();
    let second = rig.serve();
    rig.mock
        .on("PolywrightSignIn", sign_in_started())
        .on("PolywrightProvider", gql_error("INTERNAL", "lost"))
        .on("PolywrightProvider", signed(true));
    let backend = backend(&rig, fast());
    // The first gives up at once: the question fails.
    backend.connect(sign_in(), None).await.expect("first");
    eventually("the first to close", &mut || first.child.killed()).await;
    // The second signs in, but there is no refresh to be had.
    backend.connect(sign_in(), None).await.expect("second");
    eventually("the second to close", &mut || second.child.killed()).await;
    rig.mock.wait_for("PolywrightRefreshModels", 1).await;
    // Its failure is only logged: wait for it, so shutting down does not
    // cut it short.
    eventually("the sign-in to end", &mut || {
        let waiting = backend.sign_ins.lock().unwrap();
        waiting.iter().all(tokio::task::JoinHandle::is_finished)
    })
    .await;
    backend.shutdown().await;
}

#[tokio::test]
async fn closing_the_window_stops_waiting_for_a_sign_in() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let admin = rig.serve();
    rig.mock
        .on("PolywrightSignIn", sign_in_started())
        .on("PolywrightProvider", signed(false));
    let backend = backend(&rig, fast());
    backend.connect(sign_in(), None).await.expect("started");
    rig.mock.wait_for("PolywrightProvider", 1).await;
    backend.shutdown().await;
    eventually("the settings server to close", &mut || admin.child.killed()).await;
}

#[tokio::test]
async fn the_backend_says_whether_the_web_tools_are_installed() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    rig.mock.on(
        "PolywrightBundledTools",
        bundled(&[("web_search", true, true), ("web_fetch", true, true)]),
    );
    let backend = backend(&rig, fast());
    assert_eq!(backend.web_tools_ready().await, Ok(true));
    backend.shutdown().await;
}

#[tokio::test]
async fn web_tools_already_there_need_no_settings_server() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    rig.mock.on(
        "PolywrightBundledTools",
        bundled(&[("web_search", true, true), ("web_fetch", true, true)]),
    );
    let backend = backend(&rig, fast());
    assert_eq!(backend.install_web_tools(None).await, Ok(()));
    assert_eq!(serve_args(&rig).len(), 1);
    backend.shutdown().await;
}

#[tokio::test]
async fn web_tools_are_installed_and_a_brave_key_stored_in_one_session() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let first = rig.serve();
    let second = rig.serve();
    rig.mock
        .on(
            "PolywrightBundledTools",
            bundled(&[("web_search", false, false), ("web_fetch", true, false)]),
        )
        .on(
            "PolywrightBundledTools",
            bundled(&[("web_search", true, true), ("web_fetch", true, true)]),
        )
        .on("PolywrightInstallTool", installed(Some(true), None))
        .on(
            "PolywrightUpdateConfig",
            data(json!({ "updateConfig": { "config": { "gateways": [] } } })),
        );
    let backend = backend(&rig, fast());
    assert_eq!(backend.install_web_tools(None).await, Ok(()));
    assert!(first.child.killed());
    assert_eq!(rig.mock.requests("PolywrightInstallTool").len(), 2);
    // Already installed: only the key is stored.
    let brave = Secret::new("brave-key".into());
    assert_eq!(backend.install_web_tools(Some(brave)).await, Ok(()));
    assert!(second.child.killed());
    assert_eq!(rig.mock.requests("PolywrightInstallTool").len(), 2);
    let stored = &rig.mock.requests("PolywrightUpdateConfig")[0].variables;
    assert_eq!(
        stored["request"]["toolCredentials"],
        json!([{ "name": "BRAVE_API_KEY", "value": "brave-key" }])
    );
    backend.shutdown().await;
}

#[tokio::test]
async fn a_tool_that_will_not_install_keeps_the_key_and_masks_it() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let _admin = rig.serve();
    rig.mock
        .on(
            "PolywrightBundledTools",
            bundled(&[("web_search", false, false), ("web_fetch", true, true)]),
        )
        .on(
            "PolywrightInstallTool",
            installed(Some(false), Some("brave-key is wrong")),
        );
    let backend = backend(&rig, fast());
    let refused = backend
        .install_web_tools(Some(Secret::new("brave-key".into())))
        .await;
    assert_eq!(
        refused,
        Err(BackendError::Rejected(
            "Leviath's web_search tool does not compile: *** is wrong".into()
        ))
    );
    assert!(rig.mock.requests("PolywrightUpdateConfig").is_empty());
    // No settings server: refused as unavailable.
    rig.spawner
        .spawn_next(SpawnScript::Fail(ErrorKind::PermissionDenied));
    let refused = backend.install_web_tools(None).await;
    assert!(
        matches!(refused, Err(BackendError::Unavailable(_))),
        "{refused:?}"
    );
    backend.shutdown().await;
}

#[tokio::test]
async fn web_tools_that_cannot_be_planned_start_no_settings_server() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    rig.mock
        .on("PolywrightBundledTools", gql_error("INTERNAL", "down"));
    let backend = backend(&rig, fast());
    assert!(backend.install_web_tools(None).await.is_err());
    assert_eq!(serve_args(&rig).len(), 1);
    backend.shutdown().await;
}

/// What `lev doctor --offline --json` prints for a Leviath whose default
/// provider is not set up.
const DOCTOR_NO_PROVIDER: &str =
    r#"{"checks":[{"name":"resolve","status":"fail","detail":"no provider"}],"passed":false}"#;

/// A rig whose doctor fails for want of a provider `failures` times, then
/// passes.
async fn fresh(failures: usize) -> Rig {
    let mock = crate::mock_tests::Mock::start().await;
    mock.on("PolywrightProbe", crate::mock_tests::probe_reply(false));
    mock.on(
        "PolywrightAdminProbe",
        crate::mock_tests::admin_probe_reply(),
    );
    let spawner = Arc::new(FakeSpawner::default());
    spawner.capable().on(
        crate::mock_tests::STATUS,
        crate::mock_tests::ok(&crate::mock_tests::daemon_status(true, Some("same"))),
    );
    for _ in 0..failures {
        spawner.on("doctor --offline --json", failed(DOCTOR_NO_PROVIDER, ""));
    }
    spawner.on(
        "doctor --offline --json",
        crate::mock_tests::ok(crate::mock_tests::DOCTOR_OK),
    );
    Rig { mock, spawner }
}

#[tokio::test]
async fn a_fresh_leviath_takes_its_first_key_then_starts_its_sidecar() {
    let rig = fresh(1).await;
    let admin = rig.serve();
    let _sidecar = rig.serve();
    rig.mock
        .on("PolywrightUpdateConfig", updated())
        .on("PolywrightConfig", config(&[], &["openrouter"]))
        .on("PolywrightRefreshModels", refreshed());
    let backend = backend(&rig, fast());
    let shared = backend.share_key("openrouter".into(), key()).await;
    assert!(shared.is_ok(), "{shared:?}");
    assert!(admin.child.killed());
    let serves = serve_args(&rig);
    assert!(
        serves[0].ends_with("--allow-admin"),
        "the write comes first"
    );
    assert!(
        !serves[1].ends_with("--allow-admin"),
        "then the window's own"
    );
    assert_eq!(rig.mock.requests("PolywrightRefreshModels").len(), 1);
    backend.shutdown().await;
}

#[tokio::test]
async fn a_leviath_that_still_cannot_start_keeps_the_key_without_a_refresh() {
    let _t = polywright_testkit::tracing_guard();
    let rig = fresh(usize::from(u8::MAX)).await;
    let _admin = rig.serve();
    rig.mock
        .on("PolywrightUpdateConfig", updated())
        .on("PolywrightConfig", config(&[], &["openrouter"]));
    let backend = backend(&rig, fast());
    assert!(backend.share_key("openrouter".into(), key()).await.is_ok());
    assert!(rig.mock.requests("PolywrightRefreshModels").is_empty());
    assert_eq!(serve_args(&rig).len(), 1, "only the settings server");
    backend.shutdown().await;
}

#[tokio::test]
async fn a_fresh_leviath_s_sign_in_starts_the_sidecar_once_it_lands() {
    let rig = fresh(1).await;
    let admin = rig.serve();
    let _sidecar = rig.serve();
    rig.mock
        .on("PolywrightSignIn", sign_in_started())
        .on("PolywrightProvider", signed(true))
        .on("PolywrightRefreshModels", refreshed());
    let backend = backend(&rig, fast());
    backend.connect(sign_in(), None).await.expect("started");
    rig.mock.wait_for("PolywrightRefreshModels", 1).await;
    eventually("the settings server to close", &mut || admin.child.killed()).await;
    // The refresh's answer is read before the window closes.
    eventually("the sign-in to end", &mut || {
        let waiting = backend.sign_ins.lock().unwrap();
        waiting.iter().all(tokio::task::JoinHandle::is_finished)
    })
    .await;
    backend.shutdown().await;
}

/// A rig whose settings servers lack every request an older `lev` lacks.
async fn outdated_rig() -> Rig {
    let mock = crate::mock_tests::Mock::start().await;
    mock.on("PolywrightProbe", crate::mock_tests::probe_reply(false));
    mock.on(
        "PolywrightAdminProbe",
        data(json!({ "SignOutProviderRequest": null, "ProviderConfigWrite": null })),
    );
    let spawner = Arc::new(FakeSpawner::default());
    spawner.healthy();
    Rig { mock, spawner }
}

#[tokio::test]
async fn an_older_lev_refuses_only_what_it_lacks() {
    let rig = outdated_rig().await;
    let _sidecar = rig.serve();
    let forgetting = rig.serve();
    let backend = backend(&rig, fast());
    assert_eq!(
        backend.forget_key("openrouter".into()).await,
        Err(BackendError::Outdated {
            needs: "forget a provider's key".into()
        })
    );
    assert!(forgetting.child.killed());
    let _signing_out = rig.serve();
    assert_eq!(
        backend.sign_out("codex".into()).await,
        Err(BackendError::Outdated {
            needs: "sign out of a provider".into()
        })
    );
    assert!(update_writes(&rig).is_empty(), "nothing was written");
    // Giving a key needs nothing it lacks, and asks no probe.
    let asked = rig.mock.requests("PolywrightAdminProbe").len();
    let _sharing = rig.serve();
    rig.mock
        .on("PolywrightUpdateConfig", updated())
        .on("PolywrightConfig", config(&["openrouter"], &["openrouter"]))
        .on("PolywrightRefreshModels", refreshed());
    assert!(backend.share_key("openrouter".into(), key()).await.is_ok());
    assert_eq!(rig.mock.requests("PolywrightAdminProbe").len(), asked);
    backend.shutdown().await;
}

#[tokio::test]
async fn providers_are_read_on_the_sidecar_when_it_is_up_and_on_a_reader_otherwise() {
    let states = data(json!({ "providers": { "cursor": null, "results": [
        { "name": "codex", "enabled": true, "signedIn": true, "account": null, "plan": null }
    ] } }));
    // A Leviath short of a provider: no sidecar, one reader.
    let rig = fresh(usize::from(u8::MAX)).await;
    let reader = rig.serve();
    rig.mock
        .on("PolywrightConfig", config(&["anthropic"], &["openrouter"]))
        .on("PolywrightProviderStates", states.clone());
    let short = backend(&rig, fast());
    let ((known, order), read) = short.read_providers().await.expect("read");
    assert_eq!(order, names(&["anthropic"]));
    assert!(
        known
            .iter()
            .any(|row| row.id == "openrouter" && row.configured)
    );
    assert_eq!(read.len(), 1);
    assert!(reader.child.killed());
    let serves = serve_args(&rig);
    assert_eq!(serves.len(), 1);
    assert!(serves[0].contains("pw-read-"), "{serves:?}");
    short.shutdown().await;

    // Ready, with its sidecar up: read there.
    let rig = Rig::new(false).await;
    let _sidecar = rig.serve();
    rig.mock
        .on("PolywrightConfig", config(&["openrouter"], &["openrouter"]))
        .on("PolywrightProviderStates", states);
    let backend = backend(&rig, fast());
    assert!(matches!(
        backend.probe().await,
        polywright_core::setup::BackendStatus::Ready { .. }
    ));
    assert!(backend.read_providers().await.is_ok());
    assert_eq!(serve_args(&rig).len(), 1, "no reader beside it");
    backend.shutdown().await;

    // A failing read on the sidecar is said, whichever half fails.
    for failing in ["PolywrightConfig", "PolywrightProviderStates"] {
        let rig = Rig::new(false).await;
        let _sidecar = rig.serve();
        rig.mock
            .on("PolywrightConfig", config(&["openrouter"], &["openrouter"]))
            .on(
                "PolywrightProviderStates",
                data(json!({ "providers": { "cursor": null, "results": [] } })),
            );
        let failed_read = backend_on(&rig);
        failed_read.probe().await;
        rig.mock.on(failing, gql_error("INTERNAL", "lost"));
        rig.mock.on(failing, gql_error("INTERNAL", "lost"));
        let _ = failed_read.read_providers().await;
        assert!(failed_read.read_providers().await.is_err(), "{failing}");
        failed_read.shutdown().await;
    }
}

fn backend_on(rig: &Rig) -> LeviathBackend {
    backend(rig, fast())
}

#[tokio::test]
async fn a_sign_in_on_a_leviath_that_still_cannot_start_ends_quietly() {
    let _t = polywright_testkit::tracing_guard();
    let rig = fresh(usize::from(u8::MAX)).await;
    let admin = rig.serve();
    rig.mock
        .on("PolywrightSignIn", sign_in_started())
        .on("PolywrightProvider", signed(true));
    let backend = backend(&rig, fast());
    backend.connect(sign_in(), None).await.expect("started");
    eventually("the settings server to close", &mut || admin.child.killed()).await;
    eventually("the sign-in to end", &mut || {
        let waiting = backend.sign_ins.lock().unwrap();
        waiting.iter().all(tokio::task::JoinHandle::is_finished)
    })
    .await;
    assert!(rig.mock.requests("PolywrightRefreshModels").is_empty());
    backend.shutdown().await;
}
