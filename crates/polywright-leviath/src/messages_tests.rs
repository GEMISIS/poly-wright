//! Tests for messaging a run and reading what it wrote, against the mock
//! sidecar.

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

fn sent() -> Reply {
    data(json!({ "sendMessage": { "run": { "id": "run_1", "status": "RUNNING" } } }))
}

fn status(status: &str) -> Reply {
    data(json!({ "run": { "status": status } }))
}

fn refused() -> Reply {
    gql_error("CONFLICT", "the run does not take messages")
}

#[tokio::test]
async fn a_message_is_delivered_with_the_run_and_the_words() {
    let (mock, client) = mock().await;
    mock.on("PolywrightMessage", sent());
    assert_eq!(
        send(&client, "run_1", "use port 3000 instead", T).await,
        Ok(MessageDelivery::Delivered)
    );
    let variables: Vec<Value> = mock
        .requests("PolywrightMessage")
        .into_iter()
        .map(|request| request.variables)
        .collect();
    assert_eq!(
        variables,
        [json!({ "request": { "runId": "run_1", "text": "use port 3000 instead" } })]
    );
    assert!(mock.requests("PolywrightRunStatus").is_empty());
}

#[tokio::test]
async fn a_refusal_says_whether_the_stage_or_the_end_of_the_run_refused() {
    let (mock, client) = mock().await;
    mock.on("PolywrightMessage", refused())
        .on("PolywrightRunStatus", status("RUNNING"))
        .on("PolywrightRunStatus", status("COMPLETE"))
        .on("PolywrightRunStatus", data(json!({ "run": null })));
    let told = || send(&client, "run_1", "hello", T);
    assert_eq!(told().await, Ok(MessageDelivery::NotTaking));
    assert_eq!(told().await, Ok(MessageDelivery::Finished));
    assert_eq!(told().await, Ok(MessageDelivery::Finished), "gone");
    assert_eq!(
        mock.requests("PolywrightRunStatus")[0].variables,
        json!({ "id": "run_1" })
    );
}

#[tokio::test]
async fn other_failures_are_errors() {
    let (mock, client) = mock().await;
    mock.on("PolywrightMessage", gql_error("NOT_FOUND", "no run run_1"));
    assert_eq!(
        send(&client, "run_1", "hello", T).await,
        Err(BackendError::NotFound("no run run_1 (NOT_FOUND)".into()))
    );
    let (mock, client) = self::mock().await;
    mock.on("PolywrightMessage", refused())
        .on("PolywrightRunStatus", gql_error("INTERNAL", "boom"));
    assert_eq!(
        send(&client, "run_1", "hello", T).await,
        Err(BackendError::Unavailable("boom (INTERNAL)".into()))
    );
}

#[tokio::test]
async fn progress_is_the_end_of_the_stage_s_output() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightProgress",
        data(json!({ "run": { "logs": "\nWrote preview.html.\nChecking it renders.\n" } })),
    )
    .on("PolywrightProgress", data(json!({ "run": null })))
    .on("PolywrightProgress", gql_error("INTERNAL", "boom"));
    assert_eq!(
        progress(&client, "run_1", T).await,
        Ok("Wrote preview.html.\nChecking it renders.".to_string())
    );
    assert_eq!(
        mock.requests("PolywrightProgress")[0].variables,
        json!({ "id": "run_1", "tail": PROGRESS_BYTES })
    );
    assert_eq!(
        progress(&client, "run_9", T).await,
        Err(BackendError::NotFound("no Leviath run run_9".into()))
    );
    assert_eq!(
        progress(&client, "run_1", T).await,
        Err(BackendError::Unavailable("boom (INTERNAL)".into()))
    );
}
