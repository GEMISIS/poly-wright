//! Tests for reading what a run and the runs below it handed back, against
//! the mock sidecar, and through [`LeviathBackend`].

use std::path::PathBuf;

use polywright_backend::{Backend, by_work_item};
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

/// A run that handed back `files`, each `(name, mime type)`, with an
/// answer from `hand_back` when it has any.
fn handed(id: &str, status: &str, files: &[(&str, &str)]) -> Value {
    let artifacts: Vec<Value> = files
        .iter()
        .map(|(name, mime)| {
            json!({ "name": name, "path": format!("out/{name}.png"), "mimeType": mime,
                    "sha256": "ab12", "size": 9 })
        })
        .collect();
    let names: Vec<&str> = files.iter().map(|(name, _)| *name).collect();
    let answer = match files.is_empty() {
        true => Value::Null,
        false => json!({ "content": "Drawn.", "stage": "hand_back", "format": "markdown",
                         "truncated": false }),
    };
    json!({
        "id": id, "status": status, "error": null,
        "finalOutput": answer,
        "artifacts": { "results": artifacts },
        "segments": [{ "index": 1, "current": true, "artifacts": names }],
    })
}

/// [`handed`], as a run below `parent` that ran the work item `item`.
fn child(id: &str, parent: &str, item: Option<&str>, status: &str, files: &[&str]) -> Value {
    let files: Vec<(&str, &str)> = files.iter().map(|name| (*name, "image/png")).collect();
    let mut run = handed(id, status, &files);
    run["parentId"] = json!(parent);
    run["blueprintName"] = json!("polywright-make-sprite");
    run["spec"] = json!({ "placement": { "workItem": item } });
    run
}

fn page(cursor: Option<&str>, rows: Value) -> Reply {
    data(json!({ "runs": { "cursor": cursor, "results": rows } }))
}

fn image(name: &str) -> RunArtifact {
    RunArtifact {
        name: name.into(),
        mime_type: "image/png".into(),
        path: format!("out/{name}.png"),
        sha256: Some("ab12".into()),
        size: Some(9),
    }
}

fn drawn() -> Option<RunAnswer> {
    Some(RunAnswer {
        content: "Drawn.".into(),
        stage: "hand_back".into(),
        format: Some("markdown".into()),
        truncated: false,
    })
}

#[tokio::test]
async fn a_run_s_answer_and_declared_files_are_read() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightRunOutputs",
        data(json!({ "run": handed("run_1", "COMPLETE", &[("image", "image/png")]) })),
    );
    let outputs = run_outputs(&client, "run_1", T).await.expect("outputs");
    assert_eq!(
        outputs,
        RunOutputs {
            run_id: "run_1".into(),
            standing: RunStanding::Done,
            answer: drawn(),
            artifacts: vec![image("image")],
            segment: 1,
            segment_artifacts: vec!["image".into()],
        }
    );
    assert_eq!(outputs.artifact("image"), Some(&image("image")));
    assert_eq!(outputs.artifact("video"), None);
    assert_eq!(
        mock.requests("PolywrightRunOutputs")[0].variables,
        json!({ "id": "run_1" })
    );
}

#[tokio::test]
async fn a_continued_run_says_which_files_its_new_segment_handed_back() {
    let (mock, client) = mock().await;
    let mut run = handed(
        "run_1",
        "COMPLETE_INTERACTIVE",
        &[("image", "image/png"), ("caption", "text/plain")],
    );
    run["segments"] = json!([
        { "index": 1, "current": false, "artifacts": ["image", "caption"] },
        { "index": 2, "current": true, "artifacts": ["image"] },
    ]);
    // An answer with no format, and one Leviath cut.
    run["finalOutput"] = json!({ "content": "Redrawn", "stage": "hand_back", "truncated": true });
    mock.on("PolywrightRunOutputs", data(json!({ "run": run })));
    let outputs = run_outputs(&client, "run_1", T).await.expect("outputs");
    assert_eq!(outputs.standing, RunStanding::Done);
    assert_eq!(outputs.artifacts.len(), 2);
    assert_eq!(
        (outputs.segment, outputs.segment_artifacts),
        (2, vec!["image".to_string()])
    );
    assert_eq!(
        outputs.answer,
        Some(RunAnswer {
            content: "Redrawn".into(),
            stage: "hand_back".into(),
            format: None,
            truncated: true,
        })
    );
}

#[tokio::test]
async fn a_run_reads_as_it_stands_whether_going_failed_or_stopped() {
    let (mock, client) = mock().await;
    let mut failed = handed("run_2", "ERROR", &[]);
    failed["error"] = json!("the model refused");
    // An answer from before segments were served.
    let mut going = handed("run_1", "RUNNING", &[]);
    going.as_object_mut().expect("a run").remove("segments");
    mock.on("PolywrightRunOutputs", data(json!({ "run": going })))
        .on("PolywrightRunOutputs", data(json!({ "run": failed })))
        .on(
            "PolywrightRunOutputs",
            data(json!({ "run": handed("run_3", "CANCELLED", &[]) })),
        )
        .on(
            "PolywrightRunOutputs",
            data(json!({ "run": handed("run_4", "SOMETHING_NEW", &[]) })),
        );
    let mut read = Vec::new();
    for run in ["run_1", "run_2", "run_3", "run_4"] {
        let outputs = run_outputs(&client, run, T).await.expect("outputs");
        assert_eq!((outputs.answer, outputs.artifacts), (None, Vec::new()));
        assert_eq!(
            (outputs.segment, outputs.segment_artifacts),
            (1, Vec::new())
        );
        read.push(outputs.standing);
    }
    assert_eq!(
        read,
        [
            RunStanding::Running,
            RunStanding::Failed(Some("the model refused".into())),
            RunStanding::Cancelled,
            RunStanding::Running,
        ]
    );
}

#[tokio::test]
async fn every_run_below_is_read_with_its_parent_and_work_item() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightChildOutputs",
        page(
            Some("c1"),
            json!([
                child("run_a", "run_1", Some("walk_1"), "COMPLETE", &["image"]),
                child("run_b", "run_1", Some("walk_2"), "ERROR", &[]),
                // A helper a worker started itself, one level further down.
                child("run_c", "run_a", None, "COMPLETE", &["image"]),
            ]),
        ),
    )
    .on(
        "PolywrightChildOutputs",
        page(
            None,
            json!([
                // The failed item, tried again.
                child("run_d", "run_1", Some("walk_2"), "COMPLETE", &["image"]),
                // A worker with no work item says so with an empty one.
                child("run_e", "run_1", Some(""), "RUNNING", &[]),
            ]),
        ),
    );
    let found = child_outputs(&client, "run_1", T).await.expect("children");
    let rows: Vec<(&str, &str, Option<&str>, &RunStanding, usize)> = found
        .iter()
        .map(|child| {
            (
                child.outputs.run_id.as_str(),
                child.parent_id.as_str(),
                child.work_item.as_deref(),
                &child.outputs.standing,
                child.outputs.artifacts.len(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("run_a", "run_1", Some("walk_1"), &RunStanding::Done, 1),
            (
                "run_b",
                "run_1",
                Some("walk_2"),
                &RunStanding::Failed(None),
                0
            ),
            ("run_c", "run_a", None, &RunStanding::Done, 1),
            ("run_d", "run_1", Some("walk_2"), &RunStanding::Done, 1),
            ("run_e", "run_1", None, &RunStanding::Running, 0),
        ]
    );
    assert_eq!(found[0].blueprint, "polywright-make-sprite");
    assert_eq!(found[0].outputs.answer, drawn());
    assert_eq!(found[0].outputs.artifact("image"), Some(&image("image")));
    // By work item, the fan-out's own workers alone, a retried item by its
    // last run.
    let items: Vec<(&str, &str)> = by_work_item(&found, "run_1")
        .into_iter()
        .map(|(item, child)| (item, child.outputs.run_id.as_str()))
        .collect();
    assert_eq!(items, [("walk_1", "run_a"), ("walk_2", "run_d")]);
    assert!(by_work_item(&found, "run_a").is_empty());
    let below = json!({ "ancestorIds": { "has": "run_1" } });
    let pages: Vec<Value> = mock
        .requests("PolywrightChildOutputs")
        .into_iter()
        .map(|request| request.variables)
        .collect();
    assert_eq!(
        pages,
        [
            json!({ "below": below, "after": null }),
            json!({ "below": below, "after": "c1" }),
        ]
    );
}

#[tokio::test]
async fn a_run_below_that_names_no_parent_is_the_run_s_own() {
    let (mock, client) = mock().await;
    let mut orphan = child("run_a", "run_1", None, "COMPLETE", &[]);
    orphan["parentId"] = Value::Null;
    orphan
        .as_object_mut()
        .expect("a run")
        .remove("blueprintName");
    orphan["spec"] = Value::Null;
    mock.on("PolywrightChildOutputs", page(None, json!([orphan])));
    let found = child_outputs(&client, "run_1", T).await.expect("children");
    assert_eq!(found[0].parent_id, "run_1");
    assert_eq!(
        (found[0].blueprint.as_str(), &found[0].work_item),
        ("", &None)
    );
}

#[tokio::test]
async fn the_runs_below_stop_at_the_page_cap() {
    let (mock, client) = mock().await;
    mock.on("PolywrightChildOutputs", page(Some("again"), json!([])));
    assert_eq!(child_outputs(&client, "run_1", T).await, Ok(Vec::new()));
    assert_eq!(
        mock.requests("PolywrightChildOutputs").len(),
        MAX_CHILD_PAGES
    );
}

#[tokio::test]
async fn a_run_that_is_not_there_or_a_failed_read_says_so() {
    let (mock, client) = mock().await;
    mock.on("PolywrightRunOutputs", data(json!({ "run": null })));
    assert_eq!(
        run_outputs(&client, "run_9", T).await,
        Err(BackendError::NotFound("no Leviath run run_9".into()))
    );
    let (mock, client) = self::mock().await;
    mock.on(
        "PolywrightRunOutputs",
        gql_error("BAD_USER_INPUT", "bad id"),
    )
    .on(
        "PolywrightChildOutputs",
        gql_error("BAD_USER_INPUT", "bad cursor"),
    );
    assert_eq!(
        run_outputs(&client, "run_1", T).await,
        Err(BackendError::Rejected("bad id (BAD_USER_INPUT)".into()))
    );
    assert_eq!(
        child_outputs(&client, "run_1", T).await,
        Err(BackendError::Rejected("bad cursor (BAD_USER_INPUT)".into()))
    );
}

#[tokio::test]
async fn the_backend_reads_outputs_on_the_window_s_own_sidecar() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    rig.mock
        .on(
            "PolywrightRunOutputs",
            data(json!({ "run": handed("run_1", "COMPLETE", &[("image", "image/png")]) })),
        )
        .on(
            "PolywrightChildOutputs",
            page(
                None,
                json!([child(
                    "run_a",
                    "run_1",
                    Some("walk_1"),
                    "COMPLETE",
                    &["image"]
                )]),
            ),
        );
    let config = LeviathConfig {
        workdir_root: PathBuf::from("/p"),
        lev: Some(PathBuf::from("/opt/lev")),
        window: "w1".into(),
    };
    let backend = LeviathBackend::with_parts(config, rig.parts(fast()));
    let outputs = backend.run_outputs("run_1".into()).await.expect("outputs");
    assert_eq!(outputs.artifacts, [image("image")]);
    let children = backend
        .child_outputs("run_1".into())
        .await
        .expect("children");
    assert_eq!(children[0].work_item.as_deref(), Some("walk_1"));
    backend.shutdown().await;
}
