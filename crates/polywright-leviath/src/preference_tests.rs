//! Tests for reading and changing the provider preference, against the mock
//! sidecar.

use serde_json::{Value, json};

use super::*;
use crate::catalog_ops::{GatewayRow, ProviderRow, Routing};
use crate::gql::Endpoint;
use crate::mock_tests::{Mock, Reply, data, gql_error};

const T: Duration = Duration::from_secs(5);

/// Every provider a fresh home lists in these tests.
const PROVIDERS: [&str; 5] = ["anthropic", "openai", "openrouter", "codex", "meta"];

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
    PROVIDERS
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
    ProviderPreference::Preferred
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(ToString::to_string).collect()
}

fn left_out(preference: &[&str]) -> ProviderPreference {
    ProviderPreference::LeftOut {
        preference: names(preference),
    }
}

fn unchanged(standing: ProviderPreference) -> PreferenceChange {
    PreferenceChange::unchanged(standing)
}

fn added(standing: ProviderPreference, added: &[&str]) -> PreferenceChange {
    PreferenceChange {
        standing,
        added: names(added),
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
            provider_order: names(order),
        },
        providers: PROVIDERS.map(row).to_vec(),
        gateways: gateways
            .iter()
            .map(|name| GatewayRow {
                name: (*name).into(),
            })
            .collect(),
    }
}

// ─── the rule ────────────────────────────────────────────────────────────────

fn after(order: &[&str], default: &str, enabled: &[&str], provider: &str) -> Option<Vec<String>> {
    appended(&shape(order, default, enabled, &[]), provider)
}

#[test]
fn a_provider_already_anywhere_in_the_order_is_set_up_and_nothing_changes() {
    let enabled = ["openai", "openrouter", "codex"];
    let order = ["openai", "openrouter", "codex"];
    assert_eq!(after(&order, "anthropic", &enabled, "openrouter"), None);
    assert_eq!(after(&order, "anthropic", &enabled, "codex"), None);
    assert_eq!(after(&order, "anthropic", &enabled, "openai"), None);
}

#[test]
fn a_provider_outside_the_order_goes_last_and_nothing_moves() {
    assert_eq!(
        after(
            &["openai", "codex"],
            "anthropic",
            &["openai", "codex", "openrouter"],
            "openrouter"
        ),
        Some(names(&["openai", "codex", "openrouter"]))
    );
    // A best-tier provider still goes last: PolyWright never reorders.
    assert_eq!(
        after(&["codex"], "codex", &["codex", "openrouter"], "openrouter"),
        Some(names(&["codex", "openrouter"]))
    );
}

#[test]
fn an_empty_order_keeps_a_default_that_is_set_up_first() {
    assert_eq!(
        after(&[], "anthropic", &["anthropic", "openrouter"], "openrouter"),
        Some(names(&["anthropic", "openrouter"]))
    );
    // A gateway the default names is set up too.
    assert_eq!(
        appended(
            &shape(&[], "acme", &["openrouter"], &["acme"]),
            "openrouter"
        ),
        Some(names(&["acme", "openrouter"]))
    );
}

#[test]
fn an_empty_order_without_a_usable_default_is_the_provider_alone() {
    // A fresh home names anthropic, with no key for it.
    assert_eq!(
        after(&[], "anthropic", &["openrouter"], "openrouter"),
        Some(names(&["openrouter"]))
    );
    // No default at all.
    assert_eq!(
        after(&[], "", &["openrouter"], "openrouter"),
        Some(names(&["openrouter"]))
    );
}

#[test]
fn an_empty_order_whose_default_is_this_provider_is_already_set_up() {
    // Leviath follows the default alone: nothing to write or record.
    assert_eq!(
        after(&[], "openrouter", &["openrouter"], "openrouter"),
        None
    );
    assert_eq!(
        after(&[], "openrouter", &["openrouter", "codex"], "openrouter"),
        None
    );
}

#[test]
fn a_provider_that_is_not_set_up_is_never_added() {
    assert_eq!(after(&[], "anthropic", &[], "openrouter"), None);
    assert_eq!(after(&["openai"], "anthropic", &["openai"], "codex"), None);
}

#[test]
fn a_hidden_provider_is_never_named_in_a_refusal() {
    assert_eq!(named("meta"), "that provider");
    assert_eq!(named("openrouter"), "OpenRouter");
    assert_eq!(named("acme"), "acme");
}

// ─── reading ─────────────────────────────────────────────────────────────────

#[tokio::test]
async fn where_a_provider_stands_is_read_from_the_config() {
    let (mock, client) = server().await;
    mock.on(
        "PolywrightConfig",
        config(&[], "anthropic", &["anthropic", "openrouter"], &[]),
    )
    .on("PolywrightConfig", gql_error("INTERNAL", "no config"));
    assert_eq!(
        read(&client, "openrouter", T).await,
        Ok(left_out(&["anthropic"]))
    );
    assert_eq!(
        read(&client, "openrouter", T).await,
        Err(BackendError::Unavailable("no config (INTERNAL)".into()))
    );
}

// ─── sharing a key ───────────────────────────────────────────────────────────

#[tokio::test]
async fn a_fresh_home_gets_the_shared_provider_as_its_whole_order() {
    let (mock, client) = server().await;
    mock.on(
        "PolywrightConfig",
        config(&[], "anthropic", &["openrouter"], &[]),
    )
    .on("PolywrightUpdateConfig", updated());
    let key = Secret::new("sk-secret-123".into());
    assert_eq!(
        share(&client, "openrouter", &key, T).await,
        Ok(added(ProviderPreference::Preferred, &["openrouter"]))
    );
    assert_eq!(
        writes(&mock),
        vec![
            json!({ "providers": [{ "provider": "openrouter", "key": "sk-secret-123" }] }),
            json!({ "set": { "providerOrder": ["openrouter"] } }),
        ]
    );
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
    assert_eq!(share(&client, "openrouter", &key, T).await, refused);
    assert!(mock.requests("PolywrightConfig").is_empty(), "nothing read");

    let (mock, client) = server().await;
    mock.on("PolywrightUpdateConfig", updated())
        .on("PolywrightConfig", gql_error("INTERNAL", "no config"));
    assert_eq!(
        share(&client, "openrouter", &key, T).await,
        Err(BackendError::Unavailable("no config (INTERNAL)".into()))
    );

    let (mock, client) = server().await;
    mock.on(
        "PolywrightConfig",
        config(&[], "anthropic", &["openrouter"], &[]),
    )
    .on("PolywrightUpdateConfig", updated())
    .on("PolywrightUpdateConfig", gql_error("BAD_USER_INPUT", "no"));
    assert_eq!(
        share(&client, "openrouter", &key, T).await,
        Err(BackendError::Rejected("no (BAD_USER_INPUT)".into()))
    );
}

// ─── adding a provider ───────────────────────────────────────────────────────

#[tokio::test]
async fn a_provider_in_the_middle_of_the_order_writes_nothing() {
    let (mock, client) = server().await;
    mock.on(
        "PolywrightConfig",
        config(
            &["openai", "openrouter", "codex"],
            "anthropic",
            &["openai", "openrouter", "codex"],
            &[],
        ),
    );
    assert_eq!(
        append(&client, "openrouter", T).await,
        Ok(unchanged(preferred()))
    );
    assert!(writes(&mock).is_empty());
}

#[tokio::test]
async fn an_empty_order_whose_default_is_the_provider_writes_and_records_nothing() {
    let (mock, client) = server().await;
    mock.on(
        "PolywrightConfig",
        config(&[], "openrouter", &["anthropic", "openrouter"], &[]),
    );
    assert_eq!(
        append(&client, "openrouter", T).await,
        Ok(unchanged(preferred()))
    );
    assert!(writes(&mock).is_empty());
}

#[tokio::test]
async fn an_absent_provider_is_appended_last() {
    let (mock, client) = server().await;
    mock.on(
        "PolywrightConfig",
        config(&["openai"], "anthropic", &["openai", "openrouter"], &[]),
    )
    .on("PolywrightUpdateConfig", updated());
    assert_eq!(
        append(&client, "openrouter", T).await,
        Ok(added(preferred(), &["openrouter"]))
    );
    assert_eq!(
        writes(&mock),
        vec![json!({ "set": { "providerOrder": ["openai", "openrouter"] } })]
    );
}

#[tokio::test]
async fn an_empty_order_with_a_connected_default_writes_both_and_records_only_ours() {
    let (mock, client) = server().await;
    mock.on(
        "PolywrightConfig",
        config(&[], "anthropic", &["anthropic", "codex"], &[]),
    )
    .on("PolywrightUpdateConfig", updated());
    assert_eq!(
        append(&client, "codex", T).await,
        Ok(added(preferred(), &["codex"])),
        "the user's default is never recorded as PolyWright's"
    );
    assert_eq!(
        writes(&mock),
        vec![json!({ "set": { "providerOrder": ["anthropic", "codex"] } })],
        "the default provider itself is never written"
    );
}

#[tokio::test]
async fn adding_a_provider_that_is_not_set_up_or_refused_changes_nothing() {
    let (mock, client) = server().await;
    mock.on(
        "PolywrightConfig",
        config(&["openai"], "anthropic", &["openai"], &[]),
    );
    assert_eq!(
        append(&client, "openrouter", T).await,
        Ok(unchanged(ProviderPreference::NotSetUp))
    );
    assert!(writes(&mock).is_empty());

    let (mock, client) = server().await;
    mock.on("PolywrightConfig", gql_error("INTERNAL", "down"));
    assert_eq!(
        append(&client, "openrouter", T).await,
        Err(BackendError::Unavailable("down (INTERNAL)".into()))
    );

    let (mock, client) = server().await;
    mock.on(
        "PolywrightConfig",
        config(&["openai"], "anthropic", &["openai", "openrouter"], &[]),
    )
    .on(
        "PolywrightUpdateConfig",
        gql_error("FORBIDDEN", "admin only"),
    );
    assert_eq!(
        append(&client, "openrouter", T).await,
        Err(BackendError::Rejected("admin only (FORBIDDEN)".into()))
    );
}

// ─── whole sequences, as the user meets them ─────────────────────────────────

/// A first provider connected to a fresh home, then a second: each write.
async fn sequence(first: &str, second: &str) -> Vec<Value> {
    let (mock, client) = server().await;
    mock.on("PolywrightConfig", config(&[], "anthropic", &[first], &[]))
        .on(
            "PolywrightConfig",
            config(&[first], "anthropic", &[first, second], &[]),
        )
        .on("PolywrightUpdateConfig", updated());
    let one = append(&client, first, T).await.expect("first");
    assert_eq!(one, added(preferred(), &[first]));
    let two = append(&client, second, T).await.expect("second");
    assert_eq!(two, added(preferred(), &[second]));
    writes(&mock)
}

#[tokio::test]
async fn a_key_then_a_sign_in_keeps_the_order_they_were_connected_in() {
    assert_eq!(
        sequence("openrouter", "codex").await,
        vec![
            json!({ "set": { "providerOrder": ["openrouter"] } }),
            json!({ "set": { "providerOrder": ["openrouter", "codex"] } }),
        ]
    );
    assert_eq!(
        sequence("codex", "openrouter").await,
        vec![
            json!({ "set": { "providerOrder": ["codex"] } }),
            json!({ "set": { "providerOrder": ["codex", "openrouter"] } }),
        ],
        "never sorted"
    );
}

// ─── taking a provider back out ──────────────────────────────────────────────

#[test]
fn a_provider_taken_away_leaves_the_order_and_the_default_stays() {
    let theirs = shape(&["openai", "codex"], "codex", &["openai"], &[]);
    assert_eq!(
        withdrawn(&theirs, "codex"),
        (
            Some(json!({ "set": { "providerOrder": ["openai"] } })),
            true
        ),
        "the default provider is never written"
    );
    // The last entry: the order is left empty.
    let alone = shape(&["codex"], "anthropic", &[], &[]);
    assert_eq!(
        withdrawn(&alone, "codex"),
        (Some(json!({ "set": { "providerOrder": [] } })), true)
    );
    // Not in the order (the user took it out): gone, nothing to write.
    let outside = shape(&["openai"], "codex", &["openai"], &[]);
    assert_eq!(withdrawn(&outside, "codex"), (None, true));
}

#[test]
fn a_provider_leviath_can_still_use_stays_where_it_is() {
    let kept = shape(&["openrouter"], "openrouter", &["openrouter"], &[]);
    assert_eq!(withdrawn(&kept, "openrouter"), (None, false));
}

#[tokio::test]
async fn withdrawing_writes_only_a_change() {
    let (mock, client) = server().await;
    mock.on(
        "PolywrightConfig",
        config(&["openrouter", "codex"], "openrouter", &["openrouter"], &[]),
    )
    .on("PolywrightUpdateConfig", updated());
    assert_eq!(withdraw(&client, "codex", T).await, Ok(true));
    assert_eq!(withdraw(&client, "openrouter", T).await, Ok(false));
    assert_eq!(
        writes(&mock),
        vec![json!({ "set": { "providerOrder": ["openrouter"] } })]
    );
    // A config that cannot be read changes nothing.
    let (mock, client) = server().await;
    mock.on("PolywrightConfig", gql_error("INTERNAL", "down"));
    assert!(withdraw(&client, "codex", T).await.is_err());
    assert!(writes(&mock).is_empty());
    // Nor does a write Leviath refuses go unsaid.
    let (mock, client) = server().await;
    mock.on("PolywrightConfig", config(&["codex"], "codex", &[], &[]))
        .on("PolywrightUpdateConfig", gql_error("INTERNAL", "down"));
    assert!(withdraw(&client, "codex", T).await.is_err());
}

/// A config where codex signs in, with `enabled` turned on, and Leviath's
/// sign-ins saying whether codex is signed in.
fn signing_in(mock: &Mock, order: &[&str], default: &str, enabled: &[&str], signed_in: bool) {
    let rows: Vec<Value> = ["openrouter", "codex"]
        .iter()
        .map(|id| {
            let auth = if *id == "codex" { "SIGN_IN" } else { "API_KEY" };
            json!({ "id": id, "name": id, "auth": auth, "isEnabled": enabled.contains(id) })
        })
        .collect();
    mock.on(
        "PolywrightConfig",
        data(json!({ "config": {
            "routing": { "defaultProvider": default, "providerOrder": order },
            "providers": rows,
            "gateways": [],
        } })),
    )
    .on(
        "PolywrightProviderStates",
        data(json!({ "providers": { "cursor": null, "results": [
            { "name": "codex", "enabled": true, "signedIn": signed_in },
            { "name": "openrouter", "enabled": true, "signedIn": false },
        ] } })),
    )
    .on("PolywrightUpdateConfig", updated());
}

#[tokio::test]
async fn a_signed_out_sign_in_is_gone_though_leviath_keeps_its_config() {
    // Signing out of ChatGPT, the only entry, leaves the order empty.
    let (mock, client) = server().await;
    signing_in(&mock, &["codex"], "codex", &["codex"], false);
    assert_eq!(withdraw(&client, "codex", T).await, Ok(true));
    assert_eq!(
        writes(&mock),
        vec![json!({ "set": { "providerOrder": [] } })]
    );
    // A new OpenRouter key then stands alone: the signed-out default
    // serves nothing, so it is not kept first.
    let (mock, client) = server().await;
    signing_in(&mock, &[], "codex", &["openrouter", "codex"], false);
    let appended = append(&client, "openrouter", T).await.unwrap();
    assert_eq!(appended.added, names(&["openrouter"]));
    assert_eq!(
        writes(&mock),
        vec![json!({ "set": { "providerOrder": ["openrouter"] } })]
    );
    // Signed in, it is still there: nothing moves.
    let (mock, client) = server().await;
    signing_in(&mock, &["codex"], "codex", &["codex"], true);
    assert_eq!(withdraw(&client, "codex", T).await, Ok(false));
    assert!(writes(&mock).is_empty());
    // The sign-ins cannot be read: the config stands as it is.
    let (mock, client) = server().await;
    mock.on(
        "PolywrightConfig",
        config(&["codex"], "codex", &["codex"], &[]),
    )
    .on("PolywrightProviderStates", gql_error("INTERNAL", "down"));
    assert_eq!(withdraw(&client, "codex", T).await, Ok(false));
}
