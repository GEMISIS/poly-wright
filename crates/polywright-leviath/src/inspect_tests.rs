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
async fn a_run_s_files_are_fetched_from_its_byte_routes() {
    let (mock, client) = mock().await;
    mock.on_get("/api/runs/run_1/artifacts/hero%20frame", 200, b"\x89PNG")
        .on_get(
            &format!("/api/runs/run_1/blobs/{}", "ab".repeat(32)),
            200,
            b"RIFF",
        )
        .on_get("/api/runs/run_1/artifacts/broken", 500, b"the store failed");
    let artifact = RunFile::Artifact("hero frame".into());
    assert_eq!(
        run_file(&client, "run_1", &artifact, T).await,
        Ok(b"\x89PNG".to_vec())
    );
    let blob = RunFile::Blob("ab".repeat(32));
    assert_eq!(
        run_file(&client, "run_1", &blob, T).await,
        Ok(b"RIFF".to_vec())
    );
    let fetched = mock.requests("/api/runs/run_1/artifacts/hero%20frame");
    assert_eq!(fetched[0].auth.as_deref(), Some("Bearer token"));
    let missing = RunFile::Artifact("gone".into());
    assert_eq!(
        run_file(&client, "run_1", &missing, T).await,
        Err(BackendError::NotFound(
            "no file at /api/runs/run_1/artifacts/gone".into()
        ))
    );
    let broken = RunFile::Artifact("broken".into());
    assert_eq!(
        run_file(&client, "run_1", &broken, T).await,
        Err(BackendError::Unavailable(
            "HTTP 500: the store failed".into()
        ))
    );
    let nowhere = Client::new(Endpoint {
        url: "http://127.0.0.1:1".into(),
        token: Secret::new("token".into()),
        subscriptions: false,
    });
    let lost = run_file(&nowhere, "run_1", &artifact, T).await;
    assert!(matches!(lost, Err(BackendError::Transport(_))), "{lost:?}");
    assert_eq!(segment("a/b c~é"), "a%2Fb%20c~%C3%A9");
}

#[tokio::test]
async fn a_run_s_stored_parts_are_listed_from_its_blob_route() {
    let (mock, client) = mock().await;
    let listing = json!({ "items": [
        { "sha256": "ab".repeat(32), "mime_type": "audio/mpeg", "name": "take.mp3",
          "size": 9, "tokens": 1, "regions": ["made"], "stored": true },
        { "sha256": "cd".repeat(32), "mime_type": "audio/mpeg",
          "size": 9, "tokens": 1, "regions": ["made"] },
        { "sha256": "ef".repeat(32), "mime_type": "audio/mpeg", "name": "lost.mp3",
          "size": 9, "tokens": 1, "regions": ["made"], "stored": false }
    ] });
    mock.on_get("/api/runs/run_1/blobs", 200, listing.to_string().as_bytes())
        .on_get("/api/runs/run_2/blobs", 404, b"no run run_2")
        .on_get("/api/runs/run_3/blobs", 200, b"not json");
    let parts = run_parts(&client, "run_1", T).await.expect("parts");
    let held: Vec<(String, Option<String>)> =
        parts.into_iter().map(|p| (p.sha256, p.name)).collect();
    assert_eq!(
        held,
        [
            ("ab".repeat(32), Some("take.mp3".to_string())),
            ("cd".repeat(32), None)
        ]
    );
    assert_eq!(
        run_parts(&client, "run_2", T).await,
        Err(BackendError::NotFound("no run run_2".into()))
    );
    let bad = run_parts(&client, "run_3", T).await;
    assert!(matches!(bad, Err(BackendError::Unavailable(_))), "{bad:?}");
    let nowhere = Client::new(Endpoint {
        url: "http://127.0.0.1:1".into(),
        token: Secret::new("token".into()),
        subscriptions: false,
    });
    let lost = run_parts(&nowhere, "run_1", T).await;
    assert!(matches!(lost, Err(BackendError::Transport(_))), "{lost:?}");
}

#[tokio::test]
async fn a_segment_outside_the_made_region_is_fetched_by_its_hash_and_never_an_output() {
    // A join stage's segments sit in a region of their own: the run's
    // stored parts serve any part its context holds by its hash, whatever
    // its region, while a finished run's outputs are read from the `made`
    // region alone, so a segment is fetched for the join and never lands.
    let (mock, client) = mock().await;
    let segment = "cd".repeat(32);
    mock.on_get(&format!("/api/runs/run_1/blobs/{segment}"), 200, b"RIFF");
    let fetched = run_file(&client, "run_1", &RunFile::Blob(segment.clone()), T).await;
    assert_eq!(fetched, Ok(b"RIFF".to_vec()));
    assert_eq!(
        mock.requests(&format!("/api/runs/run_1/blobs/{segment}"))
            .len(),
        1
    );
    let made_only = crate::ops::RESULT
        .lines()
        .filter(|line| line.contains("blobs("))
        .collect::<Vec<_>>();
    assert_eq!(
        made_only,
        ["    made: blobs(filter: { regions: { has: \"made\" } }, first: 100) {"]
    );
}

fn answered(cursor: Option<&str>, models: &[&str]) -> crate::mock_tests::Reply {
    let results: Vec<Value> = models.iter().map(|m| json!({ "model": m })).collect();
    data(json!({ "run": { "inferences": { "cursor": cursor, "results": results } } }))
}

#[tokio::test]
async fn only_the_stage_s_answered_tries_are_asked_for_and_only_their_models_read() {
    let (mock, client) = mock().await;
    mock.on("PolywrightAnsweredBy", answered(None, &["long-form"]));
    let found = answered_models(&client, "run_m", "compose", T).await;
    assert_eq!(found, Ok(Some(vec!["long-form".to_string()])));
    assert_eq!(
        mock.requests("PolywrightAnsweredBy")[0].variables,
        json!({ "id": "run_m", "stage": "compose", "after": null })
    );
    // Leviath matches the stage and keeps the answered tries: a failed try
    // on another model is never in the answer, so it never counts.
    assert!(
        ANSWERED_BY
            .contains("filter: { stage: { eq: $stage }, outcome: { kind: { eq: SUCCEEDED } } }")
    );
    assert!(ANSWERED_BY.contains("{ cursor results { model } }"));
}

#[tokio::test]
async fn one_model_across_several_answered_tries_is_named_once() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightAnsweredBy",
        answered(
            None,
            &["acme/long-form", "acme/long-form", "acme/long-form"],
        ),
    );
    let found = answered_models(&client, "run_m", "compose", T).await;
    assert_eq!(found, Ok(Some(vec!["acme/long-form".to_string()])));
}

#[tokio::test]
async fn two_models_among_the_answered_tries_are_both_named_in_either_order() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightAnsweredBy",
        answered(None, &["short-clip", "long-form", "short-clip"]),
    );
    let found = answered_models(&client, "run_m", "compose", T).await;
    assert_eq!(
        found,
        Ok(Some(vec![
            "short-clip".to_string(),
            "long-form".to_string()
        ]))
    );
    let (mock, client) = self::mock().await;
    mock.on(
        "PolywrightAnsweredBy",
        answered(None, &["long-form", "short-clip"]),
    );
    let found = answered_models(&client, "run_m", "compose", T).await;
    assert_eq!(
        found,
        Ok(Some(vec![
            "long-form".to_string(),
            "short-clip".to_string()
        ]))
    );
}

#[tokio::test]
async fn the_answered_tries_are_read_to_the_end_of_their_pages() {
    // More than a page, one model: named, and every page read.
    let (mock, client) = mock().await;
    mock.on("PolywrightAnsweredBy", answered(Some("c1"), &["long-form"]))
        .on("PolywrightAnsweredBy", answered(None, &["long-form"]));
    let found = answered_models(&client, "run_m", "compose", T).await;
    assert_eq!(found, Ok(Some(vec!["long-form".to_string()])));
    let pages: Vec<Value> = mock
        .requests("PolywrightAnsweredBy")
        .into_iter()
        .map(|r| r.variables["after"].clone())
        .collect();
    assert_eq!(pages, [Value::Null, json!("c1")]);
    // A second model on a later page is still seen.
    let (mock, client) = self::mock().await;
    mock.on("PolywrightAnsweredBy", answered(Some("c1"), &["long-form"]))
        .on("PolywrightAnsweredBy", answered(None, &["short-clip"]));
    let found = answered_models(&client, "run_m", "compose", T).await;
    assert_eq!(
        found,
        Ok(Some(vec![
            "long-form".to_string(),
            "short-clip".to_string()
        ]))
    );
    // Past the cap before the list ends: the record can't say.
    let (mock, client) = self::mock().await;
    mock.on(
        "PolywrightAnsweredBy",
        answered(Some("again"), &["long-form"]),
    );
    assert_eq!(
        answered_models(&client, "run_m", "compose", T).await,
        Ok(None)
    );
    assert_eq!(mock.requests("PolywrightAnsweredBy").len(), MAX_CALL_PAGES);
}

#[tokio::test]
async fn a_stage_no_try_of_which_answered_names_no_model() {
    let (mock, client) = mock().await;
    mock.on("PolywrightAnsweredBy", answered(None, &[]));
    assert_eq!(
        answered_models(&client, "run_m", "compose", T).await,
        Ok(Some(Vec::new()))
    );
}

#[tokio::test]
async fn the_models_that_answered_a_run_that_is_not_there_or_a_failed_read_say_so() {
    let (mock, client) = mock().await;
    mock.on("PolywrightAnsweredBy", data(json!({ "run": null })));
    assert_eq!(
        answered_models(&client, "run_9", "compose", T).await,
        Err(BackendError::NotFound("no Leviath run run_9".into()))
    );
    // An older Leviath that has no such field refuses the query.
    let (mock, client) = self::mock().await;
    mock.on(
        "PolywrightAnsweredBy",
        gql_error("GRAPHQL_VALIDATION_FAILED", "unknown field"),
    );
    assert!(matches!(
        answered_models(&client, "run_9", "compose", T).await,
        Err(BackendError::Rejected(_))
    ));
}

fn last(tried: Option<(&str, &str)>) -> crate::mock_tests::Reply {
    let results: Vec<Value> = tried
        .into_iter()
        .map(|(model, kind)| json!({ "model": model, "outcome": { "kind": kind } }))
        .collect();
    data(json!({ "run": { "inferences": { "results": results } } }))
}

#[tokio::test]
async fn the_model_a_stage_failed_on_is_its_newest_try_when_that_failed() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightLastTry",
        last(Some(("acme/long-form", "FAILED"))),
    );
    let found = failed_on(&client, "run_m", "compose", T).await;
    assert_eq!(found, Ok(Some("acme/long-form".to_string())));
    assert_eq!(
        mock.requests("PolywrightLastTry")[0].variables,
        json!({ "id": "run_m", "stage": "compose" })
    );
    assert!(LAST_TRY.contains("orderBy: [{ field: SEQUENCE, direction: DESC }]"));
    assert!(LAST_TRY.contains("first: 1"));
    // The newest try answered, or there is none: it can't say.
    let (mock, client) = self::mock().await;
    mock.on("PolywrightLastTry", last(Some(("long-form", "SUCCEEDED"))));
    assert_eq!(failed_on(&client, "run_m", "compose", T).await, Ok(None));
    let (mock, client) = self::mock().await;
    mock.on("PolywrightLastTry", last(None));
    assert_eq!(failed_on(&client, "run_m", "compose", T).await, Ok(None));
    // No run, or a read refused.
    let (mock, client) = self::mock().await;
    mock.on("PolywrightLastTry", data(json!({ "run": null })));
    assert_eq!(
        failed_on(&client, "run_9", "compose", T).await,
        Err(BackendError::NotFound("no Leviath run run_9".into()))
    );
    let (mock, client) = self::mock().await;
    mock.on("PolywrightLastTry", gql_error("BAD_USER_INPUT", "bad id"));
    assert!(matches!(
        failed_on(&client, "run_9", "compose", T).await,
        Err(BackendError::Rejected(_))
    ));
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
