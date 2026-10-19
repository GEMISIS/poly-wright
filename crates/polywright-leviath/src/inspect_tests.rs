//! Tests for looking into a run, against the mock sidecar.

use polywright_core::Secret;
use serde_json::{Value, json};

use super::*;
use crate::gql::Endpoint;
use crate::mock_tests::{Mock, data, gql_error};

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

fn window(regions: Value) -> crate::mock_tests::Reply {
    data(json!({ "run": { "context": { "regions": regions } } }))
}

#[tokio::test]
async fn a_region_is_read_by_its_name() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightRegion",
        window(json!([
            { "name": "task", "content": "Scaffold it" },
            { "name": "plan", "content": "1. index.html\n2. app.js" },
            { "name": "notes", "content": "  \n" },
        ])),
    );
    let found = region(&client, "run_s", "plan", T).await;
    assert_eq!(found, Ok(Some("1. index.html\n2. app.js".to_string())));
    assert_eq!(
        mock.requests("PolywrightRegion")[0].variables,
        json!({ "id": "run_s" })
    );
    // Empty, missing, or no window yet: nothing.
    assert_eq!(region(&client, "run_s", "notes", T).await, Ok(None));
    assert_eq!(region(&client, "run_s", "survey", T).await, Ok(None));
    let (mock, client) = self::mock().await;
    mock.on(
        "PolywrightRegion",
        data(json!({ "run": { "context": null } })),
    );
    assert_eq!(region(&client, "run_s", "plan", T).await, Ok(None));
}

#[tokio::test]
async fn a_region_of_a_run_that_is_not_there_or_a_failed_read_says_so() {
    let (mock, client) = mock().await;
    mock.on("PolywrightRegion", data(json!({ "run": null })));
    assert_eq!(
        region(&client, "run_9", "plan", T).await,
        Err(BackendError::NotFound("no Leviath run run_9".into()))
    );
    let (mock, client) = self::mock().await;
    mock.on("PolywrightRegion", gql_error("BAD_USER_INPUT", "bad id"));
    assert_eq!(
        region(&client, "run_9", "plan", T).await,
        Err(BackendError::Rejected("bad id (BAD_USER_INPUT)".into()))
    );
}

fn times(cursor: Option<&str>, stages: Value, calls: Value) -> crate::mock_tests::Reply {
    data(json!({ "run": {
        "stages": { "results": stages },
        "inferences": { "cursor": cursor, "results": calls },
    } }))
}

fn call(stage: &str, ms: u64) -> Value {
    json!({ "stage": stage, "durationMs": ms })
}

#[tokio::test]
async fn each_stage_s_time_adds_up_its_model_calls_page_by_page() {
    let (mock, client) = mock().await;
    let stages = json!([
        { "name": "survey", "startedAt": 100, "endedAt": 126 },
        { "name": "plan", "startedAt": 126, "endedAt": null },
        { "name": "summary", "startedAt": null, "endedAt": null },
    ]);
    mock.on(
        "PolywrightStageTimes",
        times(
            Some("c1"),
            stages.clone(),
            json!([call("survey", 9_000), call("", 400), call("survey", 6_000)]),
        ),
    )
    .on(
        "PolywrightStageTimes",
        times(None, stages, json!([call("plan", 12_000)])),
    );
    let found = stage_times(&client, "run_p", T).await;
    assert_eq!(
        found,
        Ok(vec![
            StageTime {
                stage: "survey".into(),
                wall_ms: Some(26_000),
                model_ms: 15_000,
                calls: 2,
            },
            // Still in it.
            StageTime {
                stage: "plan".into(),
                wall_ms: None,
                model_ms: 12_000,
                calls: 1,
            },
        ])
    );
    let pages: Vec<Value> = mock
        .requests("PolywrightStageTimes")
        .into_iter()
        .map(|r| r.variables)
        .collect();
    assert_eq!(
        pages,
        [
            json!({ "id": "run_p", "after": null }),
            json!({ "id": "run_p", "after": "c1" })
        ]
    );
}

#[tokio::test]
async fn stage_times_stop_at_the_page_cap() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightStageTimes",
        times(
            Some("again"),
            json!([{ "name": "build", "startedAt": 1, "endedAt": 2 }]),
            json!([call("build", 10)]),
        ),
    );
    let found = stage_times(&client, "run_b", T).await.expect("times");
    assert_eq!(found[0].calls as usize, MAX_CALL_PAGES);
    assert_eq!(found[0].model_ms, 10 * MAX_CALL_PAGES as u64);
    assert_eq!(mock.requests("PolywrightStageTimes").len(), MAX_CALL_PAGES);
}

#[tokio::test]
async fn stage_times_of_a_run_that_is_not_there_or_a_failed_read_say_so() {
    let (mock, client) = mock().await;
    mock.on("PolywrightStageTimes", data(json!({ "run": null })));
    assert_eq!(
        stage_times(&client, "run_9", T).await,
        Err(BackendError::NotFound("no Leviath run run_9".into()))
    );
    let (mock, client) = self::mock().await;
    mock.on(
        "PolywrightStageTimes",
        gql_error("BAD_USER_INPUT", "bad cursor"),
    );
    assert_eq!(
        stage_times(&client, "run_9", T).await,
        Err(BackendError::Rejected("bad cursor (BAD_USER_INPUT)".into()))
    );
}
