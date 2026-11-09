//! Tests for reading every installed blueprint as an agent and removing
//! one, against the mock sidecar, and through [`LeviathBackend`].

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

/// A reviewer with two stages, an effort, a turn cap and two inputs.
fn reviewer() -> Value {
    json!({
        "name": "tidy-reviewer",
        "digest": "d1",
        "version": "3",
        "description": "Reviews for tidiness.",
        "entryStageName": "read",
        "inputs": [
            { "name": "task", "required": true, "description": "What to review.",
              "type": { "__typename": "TextInputTypeOutput" } },
            { "name": "strict", "required": false, "description": null,
              "type": { "__typename": "BoolInputTypeOutput" } },
        ],
        "stages": [
            { "name": "read", "mode": "AUTONOMOUS", "description": "Reads the code.",
              "availableTools": ["read_file"], "maxIterations": 12,
              "model": { "models": [{ "model": "muse-spark-1.3" }], "effort": "high" },
              "transitions": [{ "targetName": "report", "condition": "ALWAYS" },
                              { "targetName": "report", "condition": "ERROR" }] },
            { "name": "report", "mode": "OUTPUT", "description": null,
              "availableTools": [], "maxIterations": null,
              "model": { "models": [], "effort": null },
              "transitions": [] },
        ],
    })
}

/// A blueprint with no stages, inputs or entry.
fn bare(name: &str) -> Value {
    json!({
        "name": name, "digest": "d2", "version": "", "description": "",
        "entryStageName": null, "inputs": [], "stages": [],
    })
}

fn page(cursor: Option<&str>, rows: Value) -> Reply {
    data(json!({ "blueprints": { "cursor": cursor, "results": rows } }))
}

#[test]
fn a_blueprint_reads_back_as_the_graph_polywright_writes() {
    let agent: Agent = serde_json::from_value(reviewer()).unwrap();
    let agent: BlueprintAgent = agent.into();
    assert_eq!(agent.name, "tidy-reviewer");
    assert_eq!(agent.digest, "d1");
    assert_eq!(agent.version, "3");
    assert_eq!(agent.description, "Reviews for tidiness.");
    assert_eq!(
        agent.graph,
        json!({
            "title": "tidy-reviewer",
            "entry": "read",
            "stages": [
                { "name": "read", "mode": "autonomous", "description": "Reads the code.",
                  "tools": ["read_file"], "max_iterations": 12,
                  "model": { "models": [{ "model": "muse-spark-1.3" }], "effort": "high" } },
                { "name": "report", "mode": "output", "tools": [],
                  "model": { "models": [] } },
            ],
            "edges": [
                { "from": "read", "to": "report", "when": "always" },
                { "from": "read", "to": "report", "when": "error" },
            ],
            "inputs": [
                { "name": "task", "required": true, "description": "What to review.",
                  "type": { "kind": "text" } },
                { "name": "strict", "required": false, "description": "",
                  "type": { "kind": "bool" } },
            ],
        })
    );
    let bare: Agent = serde_json::from_value(bare("x")).unwrap();
    assert!(graph(&bare).get("entry").is_none());
    assert_eq!(type_word("Odd"), "odd");
}

#[tokio::test]
async fn every_installed_blueprint_is_read_page_by_page() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightInstalledAgents",
        page(Some("c1"), json!([reviewer()])),
    )
    .on(
        "PolywrightInstalledAgents",
        page(None, json!([bare("lint")])),
    );
    let found = list(&client, T).await.expect("listed");
    let names: Vec<&str> = found.iter().map(|agent| agent.name.as_str()).collect();
    assert_eq!(names, ["tidy-reviewer", "lint"]);
    let asked = mock.requests("PolywrightInstalledAgents");
    assert_eq!(asked[0].variables, json!({ "after": null }));
    assert_eq!(asked[1].variables, json!({ "after": "c1" }));
}

#[tokio::test]
async fn listing_stops_after_its_last_page_it_reads() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightInstalledAgents",
        page(Some("more"), json!([bare("a")])),
    );
    let found = list(&client, T).await.expect("listed");
    assert_eq!(found.len(), MAX_BLUEPRINT_PAGES);
}

#[tokio::test]
async fn a_blueprint_is_removed_at_the_revision_seen_or_says_why_not() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightDeleteBlueprint",
        data(json!({ "deleteBlueprint": { "deletedId": "tidy@d1" } })),
    )
    .on(
        "PolywrightDeleteBlueprint",
        gql_error("CONFLICT", "the digest does not match"),
    );
    assert_eq!(delete(&client, "tidy", "d1", T).await, Ok(()));
    assert_eq!(
        mock.requests("PolywrightDeleteBlueprint")[0].variables,
        json!({ "request": { "blueprint": { "name": "tidy", "digest": "d1" } } })
    );
    let refused = delete(&client, "tidy", "old", T).await;
    assert!(
        matches!(refused, Err(BackendError::Rejected(_))),
        "{refused:?}"
    );
    mock.on(
        "PolywrightInstalledAgents",
        gql_error("INTERNAL", "the agents directory could not be read"),
    );
    let listed = list(&client, T).await;
    assert!(
        matches!(listed, Err(BackendError::Unavailable(_))),
        "{listed:?}"
    );
}

#[tokio::test]
async fn the_backend_lists_and_removes_on_the_window_s_own_sidecar() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    rig.mock
        .on("PolywrightInstalledAgents", page(None, json!([reviewer()])))
        .on(
            "PolywrightDeleteBlueprint",
            data(json!({ "deleteBlueprint": { "deletedId": "tidy-reviewer@d1" } })),
        );
    let config = LeviathConfig {
        workdir_root: PathBuf::from("/p"),
        lev: Some(PathBuf::from("/opt/lev")),
        window: "w1".into(),
    };
    let backend = LeviathBackend::with_parts(config, rig.parts(fast()));
    let listed = backend.installed_agents().await.expect("listed");
    assert_eq!(listed[0].name, "tidy-reviewer");
    assert_eq!(
        backend
            .remove_blueprint("tidy-reviewer".into(), "d1".into())
            .await,
        Ok(())
    );
    backend.shutdown().await;
}
