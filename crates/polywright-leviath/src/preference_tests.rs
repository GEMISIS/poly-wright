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
    ProviderPreference::Preferred {
        made_default: false,
    }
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

#[test]
fn only_an_empty_preference_is_filled_with_the_best_shown_provider() {
    let best = |order: &[&str], default: &str, enabled: &[&str], gateways: &[&str]| {
        fills_default(&shape(order, default, enabled, gateways), None)
    };
    // A fresh home: one of PolyWright's providers alone.
    assert_eq!(
        best(&[], "anthropic", &["openrouter"], &[]),
        Some("openrouter".into())
    );
    // Several of PolyWright's: the best tier wins, a hidden one never.
    assert_eq!(
        best(&[], "anthropic", &["meta", "codex", "openrouter"], &[]),
        Some("openrouter".into())
    );
    assert_eq!(
        best(&[], "anthropic", &["meta", "codex"], &[]),
        Some("codex".into())
    );
    assert_eq!(
        best(&[], "anthropic", &["meta"], &[]),
        None,
        "never a hidden one"
    );
    // Nothing turned on.
    assert_eq!(best(&[], "anthropic", &[], &[]), None);
    // A provider of the user's own is set up.
    assert_eq!(best(&[], "anthropic", &["openrouter", "openai"], &[]), None);
    // A gateway is set up.
    assert_eq!(best(&[], "anthropic", &["openrouter"], &["acme"]), None);
    // The user has an order.
    assert_eq!(best(&["codex"], "anthropic", &["openrouter"], &[]), None);
    // The default provider is set up.
    assert_eq!(best(&[], "openrouter", &["openrouter"], &[]), None);
}

#[test]
fn a_provider_named_is_chosen_when_it_is_turned_on() {
    let named = |enabled: &[&str], name: &str| {
        fills_default(&shape(&[], "anthropic", enabled, &[]), Some(name))
    };
    // The one just connected wins over a better tier.
    assert_eq!(
        named(&["openrouter", "codex"], "codex"),
        Some("codex".into())
    );
    // Named, even a hidden one: the user's own gesture asked for it.
    assert_eq!(named(&["meta"], "meta"), Some("meta".into()));
    // Named but not turned on: nothing, never another one.
    assert_eq!(named(&["openrouter"], "codex"), None);
    // The guard still holds.
    assert_eq!(named(&["codex", "openai"], "codex"), None);
}

#[test]
fn polywright_never_moves_an_entry_it_did_not_add() {
    // The user's own order stays first, as it was; PolyWright's follow.
    assert_eq!(
        ordered(
            &names(&["codex", "anthropic"]),
            &names(&["openrouter"]),
            &names(&["codex", "anthropic", "openrouter"])
        ),
        names(&["codex", "anthropic", "openrouter"]),
        "a user-managed order, even with codex first, never moves"
    );
    // PolyWright's own are sorted best first.
    assert_eq!(
        ordered(
            &names(&["anthropic", "codex"]),
            &names(&["codex", "openrouter"]),
            &names(&["anthropic", "codex", "openrouter"])
        ),
        names(&["anthropic", "openrouter", "codex"])
    );
    // One of PolyWright's that is no longer set up is dropped, and one
    // named twice is kept once.
    assert_eq!(
        ordered(
            &names(&["anthropic", "codex"]),
            &names(&["codex", "openrouter", "openrouter"]),
            &names(&["anthropic", "openrouter"])
        ),
        names(&["anthropic", "openrouter"])
    );
    // An entry outside the catalog that PolyWright added sorts last.
    assert_eq!(
        ordered(
            &[],
            &names(&["acme", "openrouter"]),
            &names(&["acme", "openrouter"])
        ),
        names(&["openrouter", "acme"])
    );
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
async fn a_fresh_home_gets_the_shared_provider_as_its_default() {
    let (mock, client) = server().await;
    mock.on(
        "PolywrightConfig",
        config(&[], "anthropic", &["openrouter"], &[]),
    )
    .on("PolywrightUpdateConfig", updated());
    let key = Secret::new("sk-secret-123".into());
    assert_eq!(
        share(&client, "openrouter", &key, T).await,
        Ok(added(
            ProviderPreference::Preferred { made_default: true },
            &["openrouter"]
        ))
    );
    assert_eq!(
        writes(&mock),
        vec![
            json!({ "providers": [{ "provider": "openrouter", "key": "sk-secret-123" }] }),
            json!({ "set": { "defaultProvider": "openrouter" } }),
        ]
    );
}

#[tokio::test]
async fn filling_makes_the_provider_asked_about_the_default() {
    let (mock, client) = server().await;
    mock.on(
        "PolywrightConfig",
        config(&[], "anthropic", &["openrouter", "codex"], &[]),
    )
    .on("PolywrightUpdateConfig", updated());
    assert_eq!(
        fill_default(&client, "codex", T).await,
        Ok(added(
            ProviderPreference::Preferred { made_default: true },
            &["codex"]
        ))
    );
    assert_eq!(
        writes(&mock),
        vec![json!({ "set": { "defaultProvider": "codex" } })]
    );
}

#[tokio::test]
async fn a_preference_the_user_has_is_never_changed_by_sharing() {
    let (mock, client) = server().await;
    mock.on(
        "PolywrightConfig",
        config(&[], "anthropic", &["anthropic", "openrouter"], &[]),
    )
    .on(
        "PolywrightConfig",
        config(&["openai"], "anthropic", &["openrouter"], &[]),
    )
    .on(
        "PolywrightConfig",
        config(
            &["openai", "openrouter"],
            "anthropic",
            &["openai", "openrouter"],
            &[],
        ),
    );
    // Another provider of the user's is set up.
    assert_eq!(
        fill_default(&client, "openrouter", T).await,
        Ok(unchanged(left_out(&["anthropic"])))
    );
    // An order without it.
    assert_eq!(
        fill_default(&client, "openrouter", T).await,
        Ok(unchanged(left_out(&["openai"])))
    );
    // Already preferred.
    assert_eq!(
        fill_default(&client, "openrouter", T).await,
        Ok(unchanged(preferred()))
    );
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

// ─── preferring a provider ───────────────────────────────────────────────────

#[tokio::test]
async fn a_provider_goes_after_the_user_s_own_entries() {
    let (mock, client) = server().await;
    mock.on(
        "PolywrightConfig",
        config(&[], "anthropic", &["anthropic", "openrouter"], &[]),
    )
    .on(
        "PolywrightConfig",
        config(
            &["openai", "anthropic"],
            "anthropic",
            &["openai", "openrouter"],
            &[],
        ),
    )
    .on("PolywrightUpdateConfig", updated());
    let done = Ok(added(preferred(), &["openrouter"]));
    assert_eq!(prefer(&client, "openrouter", &[], T).await, done);
    assert_eq!(prefer(&client, "openrouter", &[], T).await, done);
    assert_eq!(
        writes(&mock),
        vec![
            json!({ "set": { "providerOrder": ["anthropic", "openrouter"] } }),
            json!({ "set": { "providerOrder": ["openai", "anthropic", "openrouter"] } }),
        ]
    );
}

#[tokio::test]
async fn polywright_s_own_entries_are_sorted_best_first_and_the_user_s_stay_put() {
    let (mock, client) = server().await;
    // The user put openai first; PolyWright added codex before; now
    // openrouter joins and goes ahead of codex, behind openai.
    mock.on(
        "PolywrightConfig",
        config(
            &["openai", "codex"],
            "anthropic",
            &["openai", "codex", "openrouter"],
            &[],
        ),
    )
    .on("PolywrightUpdateConfig", updated());
    assert_eq!(
        prefer(&client, "openrouter", &names(&["codex"]), T).await,
        Ok(added(preferred(), &["openrouter"]))
    );
    assert_eq!(
        writes(&mock),
        vec![json!({ "set": { "providerOrder": ["openai", "openrouter", "codex"] } })]
    );
}

#[tokio::test]
async fn a_default_polywright_filled_is_sorted_with_its_own() {
    let (mock, client) = server().await;
    // PolyWright made codex the default; openrouter joins ahead of it.
    mock.on(
        "PolywrightConfig",
        config(&[], "codex", &["codex", "openrouter"], &[]),
    )
    .on("PolywrightUpdateConfig", updated());
    assert_eq!(
        prefer(&client, "openrouter", &names(&["codex"]), T).await,
        Ok(added(preferred(), &["openrouter"]))
    );
    assert_eq!(
        writes(&mock),
        vec![json!({ "set": { "providerOrder": ["openrouter", "codex"] } })]
    );
}

#[tokio::test]
async fn a_provider_already_preferred_is_left_where_it_is() {
    let (mock, client) = server().await;
    mock.on(
        "PolywrightConfig",
        config(
            &["openrouter", "openai"],
            "anthropic",
            &["openrouter", "openai"],
            &[],
        ),
    );
    assert_eq!(
        prefer(&client, "openrouter", &[], T).await,
        Ok(unchanged(preferred()))
    );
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
        prefer(&client, "openrouter", &[], T).await,
        Err(BackendError::Rejected(
            "Leviath has nothing set up for OpenRouter yet, so specialists can't use it. \
             Connect it first."
                .into()
        ))
    );
    assert!(writes(&mock).is_empty());

    let (mock, client) = server().await;
    mock.on("PolywrightConfig", gql_error("INTERNAL", "no config"));
    assert_eq!(
        prefer(&client, "openrouter", &[], T).await,
        Err(BackendError::Unavailable("no config (INTERNAL)".into()))
    );

    let (mock, client) = server().await;
    mock.on(
        "PolywrightConfig",
        config(&[], "anthropic", &["anthropic", "openrouter"], &[]),
    )
    .on(
        "PolywrightUpdateConfig",
        gql_error("BAD_USER_INPUT", "unknown provider"),
    );
    assert_eq!(
        prefer(&client, "openrouter", &[], T).await,
        Err(BackendError::Rejected(
            "unknown provider (BAD_USER_INPUT)".into()
        ))
    );
}

// ─── whole sequences, as the user meets them ─────────────────────────────────

/// The first fill, then a second provider connected and added: what each
/// write was, the second answer's change, and the final order.
async fn sequence(first: &str, second: &str, ours: &[&str]) -> (Vec<Value>, PreferenceChange) {
    let (mock, client) = server().await;
    mock.on("PolywrightConfig", config(&[], "anthropic", &[first], &[]))
        .on(
            "PolywrightConfig",
            config(&[], first, &[first, second], &[]),
        )
        .on("PolywrightUpdateConfig", updated());
    let filled = fill_default(&client, first, T).await.expect("filled");
    assert_eq!(filled.added, names(&[first]));
    let left = fill_default(&client, second, T).await.expect("read");
    assert_eq!(left, unchanged(left_out(&[first])), "never a second fill");
    let added = prefer(&client, second, &names(ours), T)
        .await
        .expect("added");
    (writes(&mock), added)
}

#[tokio::test]
async fn a_key_then_a_sign_in_prefers_both_best_first() {
    let (writes, added) = sequence("openrouter", "codex", &["openrouter"]).await;
    assert_eq!(added, added_(&["codex"]));
    assert_eq!(
        writes,
        vec![
            json!({ "set": { "defaultProvider": "openrouter" } }),
            json!({ "set": { "providerOrder": ["openrouter", "codex"] } }),
        ]
    );
}

#[tokio::test]
async fn a_sign_in_then_a_key_still_puts_openrouter_first() {
    let (writes, added) = sequence("codex", "openrouter", &["codex"]).await;
    assert_eq!(added, added_(&["openrouter"]));
    assert_eq!(
        writes,
        vec![
            json!({ "set": { "defaultProvider": "codex" } }),
            json!({ "set": { "providerOrder": ["openrouter", "codex"] } }),
        ]
    );
}

fn added_(names_: &[&str]) -> PreferenceChange {
    added(preferred(), names_)
}

#[tokio::test]
async fn a_user_managed_order_keeps_its_entries_first() {
    let (mock, client) = server().await;
    let theirs = || config(&["openai"], "anthropic", &["openai", "openrouter"], &[]);
    mock.on("PolywrightConfig", theirs())
        .on("PolywrightConfig", theirs())
        .on(
            "PolywrightConfig",
            config(
                &["openai", "openrouter"],
                "anthropic",
                &["openai", "openrouter", "codex"],
                &[],
            ),
        )
        .on("PolywrightUpdateConfig", updated());
    let kept = fill_default(&client, "openrouter", T).await.expect("read");
    assert!(kept.added.is_empty(), "the user's order is never filled");
    prefer(&client, "openrouter", &[], T).await.expect("added");
    prefer(&client, "codex", &names(&["openrouter"]), T)
        .await
        .expect("added");
    assert_eq!(
        writes(&mock),
        vec![
            json!({ "set": { "providerOrder": ["openai", "openrouter"] } }),
            json!({ "set": { "providerOrder": ["openai", "openrouter", "codex"] } }),
        ]
    );
}

fn gone(promoted: Option<&str>) -> Withdrawal {
    Withdrawal {
        removed: true,
        promoted: promoted.map(str::to_string),
    }
}

/// What PolyWright added, as `withdrawn` is told when it filled the default.
fn mine(ids: &[&str]) -> Option<Vec<String>> {
    Some(names(ids))
}

#[test]
fn a_provider_taken_away_leaves_the_order_and_the_default_moves_to_the_best_of_ours() {
    // Out of the order; the default moves to the set-up one of PolyWright's
    // that is left, which is promoted.
    let both = shape(&["openrouter", "codex"], "openrouter", &["codex"], &[]);
    assert_eq!(
        withdrawn(
            &both,
            "openrouter",
            mine(&["openrouter", "codex"]).as_deref()
        ),
        (
            Some(json!({ "set": { "providerOrder": ["codex"], "defaultProvider": "codex" } })),
            gone(Some("codex"))
        )
    );
    // Not the default: only the order changes, the user's entries stay.
    let theirs = shape(
        &["openai", "openrouter", "codex"],
        "openai",
        &["openai"],
        &[],
    );
    assert_eq!(
        withdrawn(&theirs, "codex", mine(&["codex"]).as_deref()),
        (
            Some(json!({ "set": { "providerOrder": ["openai", "openrouter"] } })),
            gone(None)
        )
    );
    // An empty order: the default moves to the best set-up one of ours.
    let alone = shape(&[], "codex", &["openrouter", "meta"], &[]);
    assert_eq!(
        withdrawn(&alone, "codex", mine(&["codex", "openrouter"]).as_deref()),
        (
            Some(json!({ "set": { "defaultProvider": "openrouter" } })),
            gone(Some("openrouter"))
        )
    );
    // Not the default at all: nothing to change.
    assert_eq!(
        withdrawn(
            &shape(&[], "openai", &[], &[]),
            "codex",
            mine(&["codex"]).as_deref()
        ),
        (None, gone(None))
    );
}

#[test]
fn nothing_of_ours_left_leaves_the_default_where_it_is() {
    // Nothing else is set up: Leviath cannot leave the default unset, so
    // it stays, and nothing is promoted.
    let alone = shape(&[], "codex", &[], &[]);
    assert_eq!(
        withdrawn(&alone, "codex", mine(&["codex"]).as_deref()),
        (None, gone(None))
    );
    // A provider the user set up is never promoted, nor recorded as ours:
    // it stays in the order and the default stays.
    let theirs = shape(&["openai", "codex"], "codex", &["openai"], &[]);
    assert_eq!(
        withdrawn(&theirs, "codex", mine(&["codex"]).as_deref()),
        (
            Some(json!({ "set": { "providerOrder": ["openai"] } })),
            gone(None)
        )
    );
}

#[test]
fn a_default_the_user_or_leviath_set_stays_when_its_provider_is_taken_away() {
    // The default is codex but PolyWright did not fill it: it only leaves
    // the order, whatever is left.
    let theirs = shape(&["openrouter", "codex"], "codex", &["openrouter"], &[]);
    assert_eq!(
        withdrawn(&theirs, "codex", None),
        (
            Some(json!({ "set": { "providerOrder": ["openrouter"] } })),
            gone(None)
        )
    );
    let alone = shape(&[], "codex", &["openrouter"], &[]);
    assert_eq!(withdrawn(&alone, "codex", None), (None, gone(None)));
}

#[test]
fn a_provider_leviath_can_still_use_stays_where_it_is() {
    // Its key still comes from an environment variable, or Leviath kept
    // its copy: Leviath says it is turned on, so nothing moves.
    let kept = shape(
        &["openrouter", "codex"],
        "openrouter",
        &["openrouter", "codex"],
        &[],
    );
    assert_eq!(
        withdrawn(&kept, "openrouter", mine(&["openrouter"]).as_deref()),
        (None, Withdrawal::default())
    );
}

#[tokio::test]
async fn withdrawing_writes_only_a_change() {
    let (mock, client) = server().await;
    mock.on(
        "PolywrightConfig",
        config(&["openrouter", "codex"], "openrouter", &["openrouter"], &[]),
    )
    .on("PolywrightUpdateConfig", updated());
    assert_eq!(
        withdraw(&client, "codex", mine(&["codex"]).as_deref(), T).await,
        Ok(gone(None))
    );
    assert_eq!(
        withdraw(&client, "openrouter", mine(&["openrouter"]).as_deref(), T).await,
        Ok(Withdrawal::default())
    );
    assert_eq!(
        writes(&mock),
        vec![json!({ "set": { "providerOrder": ["openrouter"] } })]
    );
    // A config that cannot be read changes nothing.
    let (mock, client) = server().await;
    mock.on("PolywrightConfig", gql_error("INTERNAL", "down"));
    assert!(
        withdraw(&client, "codex", mine(&["codex"]).as_deref(), T)
            .await
            .is_err()
    );
    assert!(writes(&mock).is_empty());
    // Nor does a write Leviath refuses go unsaid.
    let (mock, client) = server().await;
    mock.on("PolywrightConfig", config(&["codex"], "codex", &[], &[]))
        .on("PolywrightUpdateConfig", gql_error("INTERNAL", "down"));
    assert!(
        withdraw(&client, "codex", mine(&["codex"]).as_deref(), T)
            .await
            .is_err()
    );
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
    // OpenRouter was the default with ChatGPT beside it; OpenRouter's key
    // was forgotten and ChatGPT took its place. Signing out of ChatGPT
    // leaves nothing dangling in the order; the default stays, as
    // nothing is left to promote.
    let (mock, client) = server().await;
    signing_in(&mock, &["codex"], "codex", &["codex"], false);
    let result = withdraw(&client, "codex", mine(&["codex"]).as_deref(), T).await;
    assert_eq!(result, Ok(gone(None)));
    assert_eq!(
        writes(&mock),
        vec![json!({ "set": { "providerOrder": [] } })]
    );
    // A new OpenRouter key then fills the preference without asking: the
    // signed-out default serves nothing.
    let (mock, client) = server().await;
    signing_in(&mock, &[], "codex", &["openrouter", "codex"], false);
    let filled = fill_default(&client, "openrouter", T).await.unwrap();
    assert_eq!(filled.added, names(&["openrouter"]));
    // Signed in, it is still there: nothing moves.
    let (mock, client) = server().await;
    signing_in(&mock, &["codex"], "codex", &["codex"], true);
    assert_eq!(
        withdraw(&client, "codex", mine(&["codex"]).as_deref(), T).await,
        Ok(Withdrawal::default())
    );
    assert!(writes(&mock).is_empty());
}
