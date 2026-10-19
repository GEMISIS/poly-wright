//! Tests for reading and changing the provider preference, against the mock
//! sidecar.

use serde_json::{Value, json};

use super::*;
use crate::catalog_ops::{GatewayRow, ProviderRow, Routing};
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

/// Every provider a fresh home lists, with those in `enabled` turned on.
fn rows(enabled: &[&str]) -> Vec<Value> {
    ["anthropic", "openai", "meta"]
        .iter()
        .map(|id| {
            json!({ "id": id, "name": id, "auth": "API_KEY", "isEnabled": enabled.contains(id) })
        })
        .collect()
}

fn config(order: &[&str], default: &str, enabled: &[&str], gateways: &[&str]) -> Reply {
    let gateways: Vec<Value> = gateways
        .iter()
        .map(|name| json!({ "name": name }))
        .collect();
    data(json!({ "config": {
        "routing": { "defaultProvider": default, "providerOrder": order },
        "providers": rows(enabled),
        "gateways": gateways,
    } }))
}

fn updated() -> Reply {
    data(json!({ "updateConfig": { "config": { "gateways": [] } } }))
}

fn writes(mock: &Mock) -> Vec<Value> {
    mock.requests("PolywrightUpdateConfig")
        .into_iter()
        .map(|request| request.variables["request"].clone())
        .collect()
}

fn preferred() -> ProviderPreference {
    ProviderPreference::Preferred {
        made_default: false,
    }
}

fn left_out(names: &[&str]) -> ProviderPreference {
    ProviderPreference::LeftOut {
        preference: names.iter().map(ToString::to_string).collect(),
    }
}

fn shape(order: &[&str], default: &str, enabled: &[&str], gateways: &[&str]) -> ConfigShape {
    let row = |id: &str| ProviderRow {
        id: id.into(),
        name: id.into(),
        auth: crate::catalog_ops::AuthKind::ApiKey,
        is_enabled: enabled.contains(&id),
    };
    ConfigShape {
        routing: Routing {
            default_provider: default.into(),
            provider_order: order.iter().map(ToString::to_string).collect(),
        },
        providers: ["anthropic", "openai", "meta"].map(row).to_vec(),
        gateways: gateways
            .iter()
            .map(|name| GatewayRow {
                name: (*name).into(),
            })
            .collect(),
    }
}

// ─── the rule ────────────────────────────────────────────────────────────────

#[test]
fn only_an_empty_preference_is_filled() {
    // A fresh home: Meta alone, the order empty, the default not set up.
    assert!(fills_default(
        &shape(&[], "anthropic", &["meta"], &[]),
        "meta"
    ));
    // Another provider is set up.
    assert!(!fills_default(
        &shape(&[], "anthropic", &["meta", "openai"], &[]),
        "meta"
    ));
    // A gateway is set up.
    assert!(!fills_default(
        &shape(&[], "anthropic", &["meta"], &["acme"]),
        "meta"
    ));
    // The user has an order.
    assert!(!fills_default(
        &shape(&["anthropic"], "anthropic", &["meta"], &[]),
        "meta"
    ));
    // The default provider is set up: here, Meta itself.
    assert!(!fills_default(&shape(&[], "meta", &["meta"], &[]), "meta"));
}

// ─── reading ─────────────────────────────────────────────────────────────────

#[tokio::test]
async fn where_a_provider_stands_is_read_from_the_config() {
    let (mock, client) = server().await;
    mock.on(
        "PolywrightConfig",
        config(&[], "anthropic", &["anthropic", "meta"], &[]),
    )
    .on("PolywrightConfig", gql_error("INTERNAL", "no config"));
    assert_eq!(read(&client, "meta", T).await, Ok(left_out(&["anthropic"])));
    assert_eq!(
        read(&client, "meta", T).await,
        Err(BackendError::Unavailable("no config (INTERNAL)".into()))
    );
}

// ─── sharing a key ───────────────────────────────────────────────────────────

#[tokio::test]
async fn a_fresh_home_gets_the_shared_provider_as_its_default() {
    let (mock, client) = server().await;
    mock.on("PolywrightConfig", config(&[], "anthropic", &["meta"], &[]))
        .on("PolywrightUpdateConfig", updated());
    let key = Secret::new("sk-secret-123".into());
    assert_eq!(
        share(&client, "meta", &key, T).await,
        Ok(ProviderPreference::Preferred { made_default: true })
    );
    assert_eq!(
        writes(&mock),
        vec![
            json!({ "providers": [{ "provider": "meta", "key": "sk-secret-123" }] }),
            json!({ "set": { "defaultProvider": "meta" } }),
        ]
    );
}

#[tokio::test]
async fn a_preference_the_user_has_is_never_changed_by_sharing() {
    let (mock, client) = server().await;
    mock.on(
        "PolywrightConfig",
        config(&[], "anthropic", &["anthropic", "meta"], &[]),
    )
    .on(
        "PolywrightConfig",
        config(&["openai"], "anthropic", &["meta"], &[]),
    )
    .on(
        "PolywrightConfig",
        config(&["openai", "meta"], "anthropic", &["openai", "meta"], &[]),
    );
    // Another provider is set up.
    assert_eq!(
        fill_default(&client, "meta", T).await,
        Ok(left_out(&["anthropic"]))
    );
    // An order without Meta.
    assert_eq!(
        fill_default(&client, "meta", T).await,
        Ok(left_out(&["openai"]))
    );
    // Meta already preferred.
    assert_eq!(fill_default(&client, "meta", T).await, Ok(preferred()));
    assert!(writes(&mock).is_empty());
}

#[tokio::test]
async fn sharing_reports_what_leviath_refused() {
    let (mock, client) = server().await;
    let key = Secret::new("sk-secret-123".into());
    mock.on(
        "PolywrightUpdateConfig",
        gql_error("BAD_USER_INPUT", "not a key"),
    );
    let refused = Err(BackendError::Rejected("not a key (BAD_USER_INPUT)".into()));
    assert_eq!(share(&client, "meta", &key, T).await, refused);
    assert!(mock.requests("PolywrightConfig").is_empty(), "nothing read");

    let (mock, client) = server().await;
    mock.on("PolywrightUpdateConfig", updated())
        .on("PolywrightConfig", gql_error("INTERNAL", "no config"));
    assert_eq!(
        share(&client, "meta", &key, T).await,
        Err(BackendError::Unavailable("no config (INTERNAL)".into()))
    );

    let (mock, client) = server().await;
    mock.on("PolywrightConfig", config(&[], "anthropic", &["meta"], &[]))
        .on("PolywrightUpdateConfig", updated())
        .on("PolywrightUpdateConfig", gql_error("BAD_USER_INPUT", "no"));
    assert_eq!(
        share(&client, "meta", &key, T).await,
        Err(BackendError::Rejected("no (BAD_USER_INPUT)".into()))
    );
}

// ─── preferring a provider ───────────────────────────────────────────────────

#[tokio::test]
async fn a_provider_goes_after_the_default_or_at_the_end_of_the_order() {
    let (mock, client) = server().await;
    mock.on(
        "PolywrightConfig",
        config(&[], "anthropic", &["anthropic", "meta"], &[]),
    )
    .on(
        "PolywrightConfig",
        config(
            &["openai", "anthropic"],
            "anthropic",
            &["openai", "meta"],
            &[],
        ),
    )
    .on("PolywrightUpdateConfig", updated());
    assert_eq!(prefer(&client, "meta", T).await, Ok(preferred()));
    assert_eq!(prefer(&client, "meta", T).await, Ok(preferred()));
    assert_eq!(
        writes(&mock),
        vec![
            json!({ "set": { "providerOrder": ["anthropic", "meta"] } }),
            json!({ "set": { "providerOrder": ["openai", "anthropic", "meta"] } }),
        ]
    );
}

#[tokio::test]
async fn a_provider_already_preferred_is_left_where_it_is() {
    let (mock, client) = server().await;
    mock.on(
        "PolywrightConfig",
        config(&["meta", "openai"], "anthropic", &["meta", "openai"], &[]),
    );
    assert_eq!(prefer(&client, "meta", T).await, Ok(preferred()));
    assert!(writes(&mock).is_empty());
}

#[tokio::test]
async fn preferring_is_refused_without_a_key_or_when_leviath_refuses() {
    let (mock, client) = server().await;
    mock.on(
        "PolywrightConfig",
        config(&[], "anthropic", &["anthropic"], &[]),
    );
    assert_eq!(
        prefer(&client, "meta", T).await,
        Err(BackendError::Rejected(
            "Leviath has no key for meta yet, so specialists can't use it. Share your key with \
             specialists first."
                .into()
        ))
    );
    assert!(writes(&mock).is_empty());

    let (mock, client) = server().await;
    mock.on("PolywrightConfig", gql_error("INTERNAL", "no config"));
    assert_eq!(
        prefer(&client, "meta", T).await,
        Err(BackendError::Unavailable("no config (INTERNAL)".into()))
    );

    let (mock, client) = server().await;
    mock.on(
        "PolywrightConfig",
        config(&[], "anthropic", &["anthropic", "meta"], &[]),
    )
    .on(
        "PolywrightUpdateConfig",
        gql_error("BAD_USER_INPUT", "unknown provider"),
    );
    assert_eq!(
        prefer(&client, "meta", T).await,
        Err(BackendError::Rejected(
            "unknown provider (BAD_USER_INPUT)".into()
        ))
    );
}
