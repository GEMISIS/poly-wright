//! Tests for the reads made once per agent: the work item a worker runs,
//! and the tool a run was in, against the mock sidecar.

use polywright_backend::TaskEvent;
use polywright_core::{Secret, TaskId};
use serde_json::{Value, json};

use super::*;
use crate::agents::{AgentBook, Fetched};
use crate::events::Tracker;
use crate::gql::Endpoint;
use crate::mock_tests::{Mock, data, gql_error};
use crate::ops::{Frame, RunStatus};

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

fn ids(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

/// A run whose last execution called `tool`, ended at `ended`.
fn journaled(id: &str, tool: &str, ended: Value) -> Value {
    json!({
        "id": id,
        "executions": { "results": [{ "call": { "toolName": tool }, "endedAt": ended }] },
    })
}

#[tokio::test]
async fn a_worker_s_work_item_is_read_by_its_id() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightPlacements",
        data(json!({ "runs": { "results": [
            { "id": "w1", "spec": { "placement": { "workItem": "build" } } },
            { "id": "w2", "spec": { "placement": { "workItem": null } } },
            { "id": "w3", "spec": { "placement": { "workItem": "" } } },
            { "id": "w4", "spec": null },
        ] } })),
    );
    let found = placements(&client, &ids(&["w1", "w2", "w3", "w4"]), T)
        .await
        .expect("placements");
    assert_eq!(
        found,
        [
            ("w1".to_string(), Some("build".to_string())),
            ("w2".to_string(), None),
            ("w3".to_string(), None),
            ("w4".to_string(), None),
        ]
    );
    let asked = &mock.requests("PolywrightPlacements")[0].variables;
    assert_eq!(
        asked,
        &json!({ "filter": { "id": { "in": ["w1", "w2", "w3", "w4"] } } })
    );
}

#[tokio::test]
async fn a_run_s_last_execution_says_its_tool_and_whether_it_runs_still() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightLastTools",
        data(json!({ "runs": { "results": [
            journaled("r1", "shell", Value::Null),
            journaled("r2", "read_file", json!(1_700_000_000u64)),
            { "id": "r3", "executions": { "results": [] } },
        ] } })),
    );
    let found = last_tools(&client, &ids(&["r1", "r2", "r3"]), T)
        .await
        .expect("tools");
    assert_eq!(
        found,
        [
            LastTool {
                run: "r1".into(),
                tool: "shell".into(),
                running: true,
            },
            LastTool {
                run: "r2".into(),
                tool: "read_file".into(),
                running: false,
            },
        ]
    );
}

#[tokio::test]
async fn one_read_names_at_most_a_page_of_runs_and_a_refusal_says_so() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightLastTools",
        data(json!({ "runs": { "results": [] } })),
    );
    let many: Vec<String> = (0..MAX_READS + 5).map(|n| format!("r{n}")).collect();
    assert_eq!(last_tools(&client, &many, T).await, Ok(Vec::new()));
    let asked = &mock.requests("PolywrightLastTools")[0].variables;
    let named = asked["filter"]["id"]["in"].as_array().expect("ids");
    assert_eq!(named.len(), MAX_READS);
    let (mock, client) = self::mock().await;
    mock.on("PolywrightPlacements", gql_error("INTERNAL", "down"));
    assert!(placements(&client, &ids(&["w1"]), T).await.is_err());
    // An answer of another shape is an error too.
    mock.on("PolywrightLastTools", data(json!({ "runs": null })));
    assert!(last_tools(&client, &ids(&["r1"]), T).await.is_err());
}

// ─── What the reads do to the tree ───────────────────────────────────────────

fn frame(value: Value) -> Frame {
    serde_json::from_value(value).expect("a frame")
}

/// A spawn frame for `run` below `r1`, carrying `spec` as its run's.
fn spawn(run: &str, spec: Value) -> Frame {
    frame(json!({
        "__typename": "RunSpawnedEvent", "runId": run, "parentId": "r1",
        "blueprintName": "build_panel", "run": { "spec": spec },
    }))
}

/// A run as the tree reads it, titled `title`, costing `cost`.
fn tree_run(id: &str, title: &str, cost: Value) -> Value {
    json!({
        "id": id, "parentId": "r1", "title": title, "blueprintName": "build_panel",
        "status": "RUNNING", "error": null, "currentStage": null, "waitReason": null,
        "startedAt": 100, "updatedAt": 160, "workingSecs": 0, "active": null,
        "usage": null, "cost": cost,
    })
}

fn fetched(below: Vec<Value>) -> Fetched {
    Fetched {
        root: None,
        below: below
            .into_iter()
            .map(|run| serde_json::from_value(run).expect("run"))
            .collect(),
        whole: true,
        read_at: 0,
    }
}

fn label(book: &mut AgentBook, run: &str) -> String {
    let tree = book.take();
    tree.get(run).expect("in the tree").label.clone()
}

fn tracker() -> Tracker {
    Tracker::new(TaskId("task_1".into()), "r1".into())
}

#[test]
fn a_worker_is_named_by_its_work_item_whatever_its_title_says() {
    let mut tracker = tracker();
    let mut out = Vec::new();
    let item = json!({ "placement": { "workItem": "build" } });
    tracker.frame(&spawn("w1", item), &mut out);
    // Its spec not read yet: named by its graph until it is.
    tracker.frame(&spawn("w2", Value::Null), &mut out);
    let book = tracker.agents();
    assert_eq!(label(book, "w1"), "build");
    assert_eq!(label(book, "w2"), "build_panel");
    assert_eq!(book.unplaced(), ["w2"], "w1's spec came with its spawn");
    // Neither a title from a frame nor one from the tree renames it.
    book.status("w1", RunStatus::Running, "", None, Some("Make it"));
    book.status("w2", RunStatus::Running, "", None, Some("Docs"));
    assert_eq!(label(book, "w1"), "build");
    assert_eq!(label(book, "w2"), "Docs");
    let null = json!({ "costUsd": null });
    let read = fetched(vec![
        tree_run("w1", "Make it", null.clone()),
        tree_run("w2", "Docs", null),
    ]);
    book.fetched(&read);
    assert_eq!(label(book, "w1"), "build");
    // Read once: an item of its own, and none for a worker without one.
    book.place("w2", Some(" docs "));
    book.place("w3", None);
    assert_eq!(label(book, "w2"), "docs");
    assert!(book.unplaced().is_empty());
    book.fetched(&read);
    assert_eq!(label(book, "w2"), "docs");
}

#[test]
fn a_lost_tool_is_taken_from_the_journal_and_the_task_s_own_reported() {
    let mut tracker = tracker();
    let mut out = Vec::new();
    for run in ["w1", "w2", "w3"] {
        tracker.frame(&spawn(run, Value::Null), &mut out);
    }
    let tool = json!({ "__typename": "ToolCallStartedEvent", "runId": "w2", "tool": "shell", "arguments": {} });
    tracker.frame(&frame(tool), &mut out);
    let done = json!({
        "__typename": "RunCompletedEvent", "runId": "w3", "status": "COMPLETE", "error": null,
    });
    tracker.frame(&frame(done), &mut out);
    assert_eq!(
        tracker.agents().toolless(),
        ["r1", "w1"],
        "w2 has one, w3 ended"
    );
    out.clear();
    let last = |run: &str, tool: &str, running: bool| LastTool {
        run: run.into(),
        tool: tool.into(),
        running,
    };
    tracker.last_tools(
        &[
            last("r1", "read_file", true),
            last("w1", "edit_file", false),
            // A frame named a tool since: it stands.
            last("w2", "read_file", true),
            last("w3", "shell", true),
        ],
        &mut out,
    );
    assert_eq!(
        out,
        [TaskEvent::Tool {
            task: TaskId("task_1".into()),
            tool: "read_file".into(),
        }],
        "the task's own run is in it still"
    );
    let tree = tracker.agents().take();
    let tool_of = |run: &str| tree.get(run).and_then(|node| node.tool.clone());
    assert_eq!(tool_of("r1").as_deref(), Some("read_file"));
    assert_eq!(tool_of("w1").as_deref(), Some("edit_file"));
    assert_eq!(tool_of("w2").as_deref(), Some("shell"));
    assert_eq!(tool_of("w3"), None);
    // The task's last tool, ended, is not what it is doing now.
    let mut tracker = self::tracker();
    out.clear();
    tracker.last_tools(&[last("r1", "read_file", false)], &mut out);
    assert!(out.is_empty());
}

#[test]
fn a_worker_s_cost_is_unknown_once_a_call_goes_unpriced() {
    let mut book = AgentBook::new("r1");
    let read = fetched(vec![
        tree_run(
            "w1",
            "a",
            json!({ "costUsd": "0.25", "costPricedUsd": "0.25", "unpricedCalls": 0 }),
        ),
        tree_run(
            "w2",
            "b",
            json!({ "costUsd": null, "costPricedUsd": "0.1", "unpricedCalls": 2 }),
        ),
        tree_run("w3", "c", Value::Null),
    ]);
    book.fetched(&read);
    let tree = book.take();
    let spend = |run: &str| tree.get(run).expect("node").spend();
    assert_eq!(spend("w1").micros(), Some(250_000));
    let unpriced = spend("w2");
    assert_eq!(
        (unpriced.micros(), unpriced.priced_micros, unpriced.unpriced),
        (None, 100_000, true)
    );
    assert!(!spend("w3").read, "no cost read yet");
    let total = tree.rollup("r1", 200).cost;
    assert_eq!((total.micros(), total.priced_micros), (None, 350_000));
}
