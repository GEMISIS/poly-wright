//! Tests for reading sign-in states, signing out and forgetting a key,
//! against the mock server.

use polywright_core::Secret;
use serde_json::{Value, json};

use super::*;
use crate::gql::Endpoint;
use crate::mock_tests::{Mock, Reply, data, gql_error};

const T: Duration = Duration::from_secs(5);

async fn server() -> (Mock, Client) {
    let mock = Mock::start().await;
    let client = Client::new(Endpoint {
        url: mock.url.clone(),
        token: Secret::new("token".into()),
        subscriptions: false,
    });
    (mock, client)
}

fn page(cursor: Option<&str>, rows: Vec<Value>) -> Reply {
    data(json!({ "providers": { "cursor": cursor, "results": rows } }))
}

fn codex(signed_in: bool) -> Value {
    json!({
        "name": "codex", "enabled": true, "signedIn": signed_in,
        "account": signed_in.then_some("me@example.com"), "plan": signed_in.then_some("plus"),
    })
}

#[tokio::test]
async fn states_are_read_page_by_page() {
    let (mock, client) = server().await;
    mock.on(
        "PolywrightProviderStates",
        page(Some("c1"), vec![codex(true)]),
    )
    .on(
        "PolywrightProviderStates",
        page(
            None,
            vec![json!({ "name": "gemini", "enabled": false, "signedIn": false })],
        ),
    );
    let states = states(&client, T).await.expect("states");
    assert_eq!(
        states,
        vec![
            ProviderState {
                provider: "codex".into(),
                enabled: true,
                signed_in: true,
                account: Some("me@example.com".into()),
                plan: Some("plus".into()),
            },
            ProviderState {
                provider: "gemini".into(),
                enabled: false,
                signed_in: false,
                account: None,
                plan: None,
            },
        ]
    );
    let asked: Vec<Value> = mock
        .requests("PolywrightProviderStates")
        .into_iter()
        .map(|request| request.variables["after"].clone())
        .collect();
    assert_eq!(asked, vec![Value::Null, json!("c1")]);
}

#[tokio::test]
async fn a_cursor_that_never_ends_stops_reading() {
    let (mock, client) = server().await;
    mock.on(
        "PolywrightProviderStates",
        page(Some("again"), vec![codex(false)]),
    );
    let states = states(&client, T).await.expect("states");
    assert_eq!(states.len(), MAX_PROVIDER_PAGES);
}

#[tokio::test]
async fn states_that_cannot_be_read_are_an_error() {
    let (mock, client) = server().await;
    mock.on(
        "PolywrightProviderStates",
        gql_error("INTERNAL", "no store"),
    );
    assert!(states(&client, T).await.is_err());
}

#[tokio::test]
async fn signing_out_names_the_provider() {
    let (mock, client) = server().await;
    mock.on(
        "PolywrightSignOut",
        data(json!({ "signOutProvider": { "provider": { "name": "codex", "signedIn": false } } })),
    );
    assert_eq!(sign_out(&client, "codex", T).await, Ok(()));
    let requests = mock.requests("PolywrightSignOut");
    assert_eq!(
        requests[0].variables,
        json!({ "request": { "provider": "codex" } })
    );
    let (mock, client) = server().await;
    mock.on("PolywrightSignOut", gql_error("FORBIDDEN", "not admin"));
    assert!(sign_out(&client, "codex", T).await.is_err());
}

#[tokio::test]
async fn forgetting_a_key_clears_it_in_the_config() {
    let (mock, client) = server().await;
    mock.on(
        "PolywrightUpdateConfig",
        data(json!({ "updateConfig": { "config": { "gateways": [] } } })),
    );
    assert_eq!(forget_key(&client, "openrouter", T).await, Ok(()));
    let requests = mock.requests("PolywrightUpdateConfig");
    assert_eq!(
        requests[0].variables,
        json!({ "request": { "providers": [{ "provider": "openrouter", "clearKey": true }] } })
    );
}
