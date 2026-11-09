//! Tests for listing, installing and replacing blueprints, against the mock
//! sidecar, and through [`LeviathBackend`] on the window's own sidecar.

use std::path::PathBuf;

use polywright_backend::Backend;
use polywright_core::Secret;
use serde_json::{Value, json};

use super::*;
use crate::gql::Endpoint;
use crate::mock_tests::{Mock, Reply, Rig, data, fast, gql_error};
use crate::{LeviathBackend, LeviathConfig};

const T: Duration = Duration::from_secs(5);

async fn mock() -> (Mock, Client) {
    let mock = Mock::start().await;
    let client = Client::new(Endpoint {
        url: mock.url.clone(),
        token: Secret::new("token".into()),
        subscriptions: false,
    });
    (mock, client)
}

fn names() -> Vec<String> {
    vec!["polywright-coder".to_string(), "writer".to_string()]
}

fn row(name: &str, digest: &str) -> Value {
    json!({ "name": name, "digest": digest, "version": "0.4.0" })
}

fn page(cursor: Option<&str>, rows: Value) -> Reply {
    data(json!({ "blueprints": { "cursor": cursor, "results": rows } }))
}

fn installed(name: &str, digest: &str) -> InstalledBlueprint {
    InstalledBlueprint {
        name: name.into(),
        digest: digest.into(),
        version: "0.4.0".into(),
    }
}

#[tokio::test]
async fn every_installed_blueprint_is_read_page_by_page() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightBlueprints",
        page(Some("c1"), json!([row("polywright-coder", "d1")])),
    )
    .on(
        "PolywrightBlueprints",
        page(None, json!([row("writer", "d2")])),
    );
    let found = list(&client, &names(), T).await.expect("listed");
    assert_eq!(
        found,
        [
            installed("polywright-coder", "d1"),
            installed("writer", "d2")
        ]
    );
    let asked = mock.requests("PolywrightBlueprints");
    let asked_for = json!(["polywright-coder", "writer"]);
    assert_eq!(
        asked[0].variables,
        json!({ "names": asked_for, "after": null })
    );
    assert_eq!(
        asked[1].variables,
        json!({ "names": asked_for, "after": "c1" })
    );
}

#[tokio::test]
async fn listing_stops_after_its_last_page_it_reads() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightBlueprints",
        page(Some("more"), json!([row("a", "d")])),
    );
    let found = list(&client, &names(), T).await.expect("listed");
    assert_eq!(found.len(), MAX_BLUEPRINT_PAGES);
}

#[tokio::test]
async fn a_blueprint_is_installed_and_replaced_at_the_revision_seen() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightCreateBlueprint",
        data(json!({ "createBlueprint": { "blueprint": row("polywright-coder", "d1") } })),
    )
    .on(
        "PolywrightUpdateBlueprint",
        data(json!({ "updateBlueprint": { "blueprint": row("polywright-coder", "d2") } })),
    );
    let made = create(&client, "polywright-coder", "[blueprint]", T).await;
    assert_eq!(made, Ok(installed("polywright-coder", "d1")));
    assert_eq!(
        mock.requests("PolywrightCreateBlueprint")[0].variables,
        json!({ "request": { "name": "polywright-coder", "manifest": "[blueprint]" } })
    );
    let replaced = update(&client, "polywright-coder", "d1", "[blueprint] 2", T).await;
    assert_eq!(replaced, Ok(installed("polywright-coder", "d2")));
    assert_eq!(
        mock.requests("PolywrightUpdateBlueprint")[0].variables,
        json!({ "request": {
            "blueprint": { "name": "polywright-coder", "digest": "d1" },
            "manifest": "[blueprint] 2",
        } })
    );
}

#[tokio::test]
async fn a_refused_write_says_why() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightCreateBlueprint",
        gql_error("CONFLICT", "Blueprint 'polywright-coder' already exists"),
    )
    .on(
        "PolywrightUpdateBlueprint",
        gql_error("CONFLICT", "the digest does not match"),
    )
    .on(
        "PolywrightBlueprints",
        gql_error("INTERNAL", "the agents directory could not be read"),
    );
    let made = create(&client, "polywright-coder", "m", T).await;
    assert!(
        matches!(&made, Err(BackendError::Rejected(why)) if why.contains("already exists")),
        "{made:?}"
    );
    let replaced = update(&client, "polywright-coder", "old", "m", T).await;
    assert!(
        matches!(replaced, Err(BackendError::Rejected(_))),
        "{replaced:?}"
    );
    let listed = list(&client, &names(), T).await;
    assert!(
        matches!(listed, Err(BackendError::Unavailable(_))),
        "{listed:?}"
    );
}

#[tokio::test]
async fn the_backend_keeps_blueprints_on_the_window_s_own_sidecar() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    rig.mock
        .on(
            "PolywrightBlueprints",
            page(None, json!([row("polywright-coder", "d1")])),
        )
        .on(
            "PolywrightCreateBlueprint",
            data(json!({ "createBlueprint": { "blueprint": row("polywright-scout", "d3") } })),
        )
        .on(
            "PolywrightUpdateBlueprint",
            data(json!({ "updateBlueprint": { "blueprint": row("polywright-coder", "d2") } })),
        );
    let config = LeviathConfig {
        workdir_root: PathBuf::from("/p"),
        lev: Some(PathBuf::from("/opt/lev")),
        window: "w1".into(),
    };
    let backend = LeviathBackend::with_parts(config, rig.parts(fast()));
    assert!(!backend.keeps_blueprints(), "not until its sidecar is up");
    assert_eq!(
        backend.blueprints(names()).await,
        Ok(vec![installed("polywright-coder", "d1")])
    );
    assert!(backend.keeps_blueprints());
    assert_eq!(
        backend
            .install_blueprint("polywright-scout".into(), "m".into())
            .await,
        Ok(installed("polywright-scout", "d3"))
    );
    assert_eq!(
        backend
            .update_blueprint("polywright-coder".into(), "d1".into(), "m".into())
            .await,
        Ok(installed("polywright-coder", "d2"))
    );
    let serves = rig
        .spawner
        .args()
        .into_iter()
        .filter(|args| args.starts_with("serve --host"))
        .count();
    assert_eq!(serves, 1, "no admin server for a blueprint");
    backend.shutdown().await;
}

#[tokio::test]
async fn a_leviath_without_the_blueprint_api_keeps_none_and_still_runs() {
    let mock = Mock::start().await;
    let mut probe = json!({
        "config": { "server": { "apiVersion": "0.6.4", "capabilities": ["graphql", "spawn.idempotency"] } },
        "daemon": { "reachable": true, "version": "0.6.4", "build": "abc", "restartAdvised": null },
    });
    crate::mock_tests::served_types(&mut probe);
    probe
        .as_object_mut()
        .expect("an object")
        .remove("BlueprintOutput");
    mock.on("PolywrightProbe", data(probe));
    mock.on(
        "PolywrightAdminProbe",
        crate::mock_tests::admin_probe_reply(),
    );
    let spawner = std::sync::Arc::new(crate::mock_tests::FakeSpawner::default());
    spawner.healthy();
    let rig = Rig { mock, spawner };
    let _serve = rig.serve();
    let config = LeviathConfig {
        workdir_root: PathBuf::from("/p"),
        lev: Some(PathBuf::from("/opt/lev")),
        window: "w1".into(),
    };
    let backend = LeviathBackend::with_parts(config, rig.parts(fast()));
    let status = backend.probe().await;
    assert!(
        matches!(status, polywright_backend::BackendStatus::Ready { .. }),
        "{status:?}"
    );
    assert!(!backend.keeps_blueprints());
    backend.shutdown().await;
}
