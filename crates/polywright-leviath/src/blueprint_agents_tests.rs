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

/// A sprite-sheet maker as Leviath answers it: an input of each type with
/// its detail, the places their values go, and the files it hands back.
fn frame_maker() -> Value {
    let text = json!({ "__typename": "TextInputTypeOutput" });
    let record = json!({ "__typename": "RecordInputTypeOutput", "fields": [
        { "name": "id", "required": true, "description": "The frame.", "type": text },
        { "name": "index", "required": false, "description": null,
          "type": { "__typename": "IntInputTypeOutput" } },
        { "name": "poses", "required": false, "description": null,
          "type": { "__typename": "ListInputTypeOutput", "item": text } },
    ] });
    json!({
        "name": "polywright-make-frames",
        "digest": "d3",
        "version": "1",
        "description": "Draws a sprite sheet's frames.",
        "entryStageName": null,
        "inputs": [
            { "name": "task", "required": true, "description": null, "type": text,
              "binds": [
                { "kind": "REGION", "region": "task", "template": null, "stage": null },
                { "kind": "REGION", "region": "brief", "template": "Draw: {task}",
                  "stage": null },
              ] },
            { "name": "style", "required": false, "description": null,
              "type": { "__typename": "ChoiceInputTypeOutput", "options": ["flat", "ink"] },
              "binds": [{ "kind": "OUTPUT_FORMAT", "region": null, "template": null,
                          "stage": null }] },
            { "name": "frames", "required": true, "description": "One per frame.",
              "type": { "__typename": "ListInputTypeOutput", "item": record },
              "binds": [] },
            { "name": "references", "required": false, "description": null,
              "type": { "__typename": "ListInputTypeOutput",
                        "item": { "__typename": "FileInputTypeOutput",
                                  "accepts": ["image/*"] } },
              "binds": [{ "kind": "REGION", "region": "references", "template": null,
                          "stage": null }] },
            { "name": "key_pose", "required": false, "description": null,
              "type": { "__typename": "PathInputTypeOutput", "names": "FILE",
                        "mustExist": true } },
            { "name": "model", "required": false, "description": null,
              "type": { "__typename": "ModelInputTypeOutput" },
              "binds": [{ "kind": "STAGE_MODEL", "region": null, "template": null,
                          "stage": "draw" }] },
        ],
        "output": { "artifacts": [
            { "name": "summary", "mimeType": "text/markdown", "required": false,
              "description": null },
        ] },
        "stages": [
            { "name": "draw", "mode": "FAN_OUT", "description": null,
              "availableTools": ["fan_out"], "maxIterations": null,
              "model": { "models": [], "effort": null }, "transitions": [],
              "output": { "artifacts": [] } },
            { "name": "report", "mode": "OUTPUT", "description": null,
              "availableTools": [], "maxIterations": null,
              "model": { "models": [], "effort": null }, "transitions": [],
              "output": { "artifacts": [
                  { "name": "sheet", "mimeType": "image/png", "required": true,
                    "description": "The whole sheet." },
              ] } },
        ],
    })
}

#[test]
fn a_blueprint_s_inputs_and_artifacts_read_back_in_full() {
    use polywright_core::graph_inputs::{DeclaredArtifact, InputType, artifacts, typed};

    let agent: Agent = serde_json::from_value(frame_maker()).unwrap();
    let graph = graph(&agent);
    // Written as a manifest writes them.
    assert_eq!(
        graph["inputs"],
        json!([
            { "name": "task", "required": true, "description": "",
              "type": { "kind": "text" },
              "binds": [{ "region": "task" },
                        { "region": "brief", "template": "Draw: {task}" }] },
            { "name": "style", "required": false, "description": "",
              "type": { "kind": "choice", "options": ["flat", "ink"] },
              "binds": ["output_format"] },
            { "name": "frames", "required": true, "description": "One per frame.",
              "type": { "kind": "list", "item": { "kind": "record", "fields": [
                  { "name": "id", "required": true, "description": "The frame.",
                    "type": { "kind": "text" } },
                  { "name": "index", "required": false, "description": "",
                    "type": { "kind": "int" } },
                  { "name": "poses", "required": false, "description": "",
                    "type": { "kind": "list", "item": { "kind": "text" } } },
              ] } } },
            { "name": "references", "required": false, "description": "",
              "type": { "kind": "list",
                        "item": { "kind": "file", "accepts": ["image/*"] } },
              "binds": [{ "region": "references" }] },
            { "name": "key_pose", "required": false, "description": "",
              "type": { "kind": "path", "names": "file", "must_exist": true } },
            { "name": "model", "required": false, "description": "",
              "type": { "kind": "model" },
              "binds": [{ "stage_model": "draw" }] },
        ])
    );
    assert_eq!(
        graph["output"],
        json!({ "artifacts": [
            { "name": "summary", "mime_type": "text/markdown", "required": false },
        ] })
    );
    // A stage that declares no file writes no output.
    assert_eq!(graph["stages"][0].get("output"), None);
    assert_eq!(
        graph["stages"][1]["output"],
        json!({ "artifacts": [
            { "name": "sheet", "mime_type": "image/png", "required": true,
              "description": "The whole sheet." },
        ] })
    );
    // And read back typed, as a hookup is checked against them.
    let inputs = typed(&graph);
    let kinds: Vec<(&str, &str, Option<&str>)> = inputs
        .iter()
        .map(|input| (input.name.as_str(), input.kind.word(), input.region()))
        .collect();
    assert_eq!(
        kinds,
        [
            ("task", "text", Some("task")),
            ("style", "choice", None),
            ("frames", "list", None),
            ("references", "list", Some("references")),
            ("key_pose", "path", None),
            ("model", "model", None),
        ]
    );
    assert!(inputs[3].kind.takes_files());
    assert_eq!(
        inputs[4].kind,
        InputType::Path {
            names: "file".to_string(),
            must_exist: true,
        }
    );
    let handed: Vec<(Option<String>, String, bool)> = artifacts(&graph)
        .into_iter()
        .map(
            |DeclaredArtifact {
                 stage,
                 name,
                 required,
                 ..
             }| (stage, name, required),
        )
        .collect();
    assert_eq!(
        handed,
        [
            (None, "summary".to_string(), false),
            (Some("report".to_string()), "sheet".to_string(), true),
        ]
    );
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
