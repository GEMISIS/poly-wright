//! Tests for reading a fan-out's workers, against the mock sidecar.

use polywright_core::Secret;
use serde_json::{Value, json};

use super::*;
use crate::gql::Endpoint;
use crate::mock_tests::{Mock, Reply, data, gql_error};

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

fn page(cursor: Option<&str>, rows: Value) -> Reply {
    data(json!({ "run": { "children": { "cursor": cursor, "results": rows } } }))
}

fn answer(id: &str, status: &str, stage: &str, content: &str) -> Value {
    json!({ "id": id, "status": status, "finalOutput": { "content": content, "stage": stage } })
}

#[tokio::test]
async fn every_worker_s_answer_is_read_page_by_page() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightWorkers",
        page(
            Some("c1"),
            json!([
                answer("run_a", "COMPLETE", "build_panel", "{\"id\": \"architecture\"}"),
                { "id": "run_b", "status": "RUNNING", "finalOutput": null },
            ]),
        ),
    )
    .on(
        "PolywrightWorkers",
        page(
            None,
            json!([answer("run_c", "RUNNING", "build_panel", "{}")]),
        ),
    );
    let found = worker_outputs(&client, "run_1", T).await.expect("outputs");
    assert_eq!(
        found,
        [
            WorkerOutput {
                run_id: "run_a".into(),
                stage: "build_panel".into(),
                content: "{\"id\": \"architecture\"}".into(),
                running: false,
            },
            WorkerOutput {
                run_id: "run_c".into(),
                stage: "build_panel".into(),
                content: "{}".into(),
                // Its answer is in, and it keeps going.
                running: true,
            },
        ]
    );
    let pages: Vec<Value> = mock
        .requests("PolywrightWorkers")
        .into_iter()
        .map(|r| r.variables)
        .collect();
    assert_eq!(
        pages,
        [
            json!({ "id": "run_1", "after": null }),
            json!({ "id": "run_1", "after": "c1" })
        ]
    );
}

#[tokio::test]
async fn workers_stop_at_the_page_cap() {
    let (mock, client) = mock().await;
    mock.on("PolywrightWorkers", page(Some("again"), json!([])));
    assert_eq!(worker_outputs(&client, "run_1", T).await, Ok(Vec::new()));
    assert_eq!(mock.requests("PolywrightWorkers").len(), MAX_WORKER_PAGES);
}

#[tokio::test]
async fn a_run_that_is_not_there_or_a_failed_read_says_so() {
    let (mock, client) = mock().await;
    mock.on("PolywrightWorkers", data(json!({ "run": null })));
    assert_eq!(
        worker_outputs(&client, "run_9", T).await,
        Err(BackendError::NotFound("no Leviath run run_9".into()))
    );
    let (mock, client) = self::mock().await;
    mock.on(
        "PolywrightWorkers",
        gql_error("BAD_USER_INPUT", "bad cursor"),
    );
    assert_eq!(
        worker_outputs(&client, "run_1", T).await,
        Err(BackendError::Rejected("bad cursor (BAD_USER_INPUT)".into()))
    );
}
