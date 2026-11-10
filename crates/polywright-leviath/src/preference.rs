//! Where a provider stands in Leviath's provider preference, and the two
//! changes PolyWright makes to it.
//!
//! A specialist's graph names bare models, and Leviath sends a bare model
//! name only to a provider in the preference: `provider_order`, or
//! `default_provider` alone when that order is empty. PolyWright only ever
//! writes `provider_order`, and never moves an entry in it.
//!
//! - **Adding a provider** ([`append`]), right after it was connected
//!   (a key stored, a sign-in finished) or the user asked: one already
//!   anywhere in the order counts as set up, and nothing changes. Otherwise
//!   it goes at the end, so the providers the user already has come first.
//!   When the order is empty and the default provider is another one that
//!   is set up, the new order is that default, then this provider, so the
//!   user's routing is kept ([`appended`]).
//! - **Taking a provider back out** ([`withdraw`]), after its key or
//!   sign-in was taken away, and only for one PolyWright added (the caller
//!   checks), and only when Leviath can no longer use it: it leaves the
//!   order. Nothing else moves, and the default provider is never touched
//!   ([`withdrawn`]).
//!
//! A browser sign-in provider that is signed out counts as not set up
//! throughout, though Leviath keeps its config.
//!
//! An addition answers a [`PreferenceChange`] whose `added` the caller
//! records in `preferred_by_polywright`, so a later forget knows which
//! entries are PolyWright's to take out. Reading where a provider stands
//! ([`read`]) is the `config` query, which needs no admin rights.

use std::time::Duration;

use polywright_backend::BackendError;
use polywright_core::Secret;
use polywright_core::capability::ConnectHow;
use polywright_core::providers::{self, Visibility};
use polywright_core::setup::{PreferenceChange, ProviderPreference};
use serde_json::json;

use crate::catalog::{self, split};
use crate::catalog_ops::{AuthKind, ConfigShape};
use crate::gql::Client;
use crate::sign_ins;

/// Where `provider` stands in the preference, read through `client`.
pub async fn read(
    client: &Client,
    provider: &str,
    timeout: Duration,
) -> Result<ProviderPreference, BackendError> {
    let config = catalog::config(client, timeout).await?;
    Ok(standing(config, provider))
}

/// The config, read through `client`, with each browser sign-in provider
/// that is signed out taken as not turned on: Leviath keeps its config
/// after a sign-out, but it serves nothing. When the sign-ins cannot be
/// read, the config stands as it is.
async fn usable(client: &Client, timeout: Duration) -> Result<ConfigShape, BackendError> {
    let mut config = catalog::config(client, timeout).await?;
    let out: Vec<String> = match sign_ins::states(client, timeout).await {
        Ok(states) => states
            .into_iter()
            .filter(|state| !state.signed_in)
            .map(|state| state.provider)
            .collect(),
        Err(error) => {
            tracing::debug!(%error, "the sign-ins were not read");
            Vec::new()
        }
    };
    for row in &mut config.providers {
        if row.auth == AuthKind::SignIn && out.contains(&row.id) {
            row.is_enabled = false;
        }
    }
    Ok(config)
}

/// Where `provider` stands in `config`'s preference.
fn standing(config: ConfigShape, provider: &str) -> ProviderPreference {
    let (providers, order) = split(config);
    ProviderPreference::of(provider, &providers, &order)
}

/// The provider order once `provider` is added, or `None` when nothing
/// changes: it is not set up (nothing for specialists to use), or it is
/// already in the preference Leviath follows: anywhere in the order,
/// whatever its place, or, with the order empty, the default provider.
/// Otherwise it goes at the end. When the order is empty and the default
/// provider is another one that is set up, that default comes first: the
/// order is the only way to say "the user's default, then this one", and
/// only this provider is PolyWright's.
pub fn appended(config: &ConfigShape, provider: &str) -> Option<Vec<String>> {
    let set_up = |id: &str| {
        let enabled = config
            .providers
            .iter()
            .any(|row| row.is_enabled && row.id == id);
        enabled || config.gateways.iter().any(|gateway| gateway.name == id)
    };
    let routing = &config.routing;
    let mut order = routing.provider_order.clone();
    let default = routing.default_provider.as_str();
    let preferred = match order.is_empty() {
        true => default == provider,
        false => order.iter().any(|name| name == provider),
    };
    if !set_up(provider) || preferred {
        return None;
    }
    if order.is_empty() && set_up(default) {
        order.push(default.to_string());
    }
    order.push(provider.to_string());
    Some(order)
}

/// Write `key` for `provider` through `admin`, a `--allow-admin` server,
/// then [`append`] it in the same session.
pub async fn share(
    admin: &Client,
    provider: &str,
    key: &Secret,
    timeout: Duration,
) -> Result<PreferenceChange, BackendError> {
    let how = ConnectHow::ApiKey {
        provider: provider.to_string(),
        get_key_url: None,
        steps: Vec::new(),
    };
    catalog::write_provider(admin, &how, Some(key), timeout).await?;
    append(admin, provider, timeout).await
}

/// Add `provider` to the end of the provider order through `admin`, as
/// [`appended`] says, and say where it stands and what was added: only
/// `provider` itself, never a default the user had. One already in the
/// order, or not set up, is left as it is.
pub async fn append(
    admin: &Client,
    provider: &str,
    timeout: Duration,
) -> Result<PreferenceChange, BackendError> {
    let config = usable(admin, timeout).await?;
    let Some(order) = appended(&config, provider) else {
        return Ok(PreferenceChange::unchanged(standing(config, provider)));
    };
    let set = json!({ "set": { "providerOrder": order } });
    catalog::update_config(admin, set, timeout).await?;
    Ok(PreferenceChange {
        standing: ProviderPreference::Preferred,
        added: vec![provider.to_string()],
    })
}

/// What taking `provider` out of `config`'s provider order comes to,
/// decided from Leviath's state after its key or sign-in was taken away:
/// the write, `None` when nothing would change, and whether it is gone.
/// When it is still turned on (a key an environment variable gives, a copy
/// Leviath kept), nothing changes and it is not gone. When it is gone, it
/// leaves the order, which may then be empty. The default provider and
/// every other entry stay as they are.
pub fn withdrawn(config: &ConfigShape, provider: &str) -> (Option<serde_json::Value>, bool) {
    let enabled = config
        .providers
        .iter()
        .any(|row| row.is_enabled && row.id == provider);
    if enabled {
        return (None, false);
    }
    let current = &config.routing.provider_order;
    let order: Vec<&String> = current.iter().filter(|name| *name != provider).collect();
    let write =
        (order.len() != current.len()).then(|| json!({ "set": { "providerOrder": order } }));
    (write, true)
}

/// Take `provider` out of the provider order through `admin`, as
/// [`withdrawn`] says from Leviath's state now; nothing is written when
/// nothing would change. Whether it is gone from Leviath.
pub async fn withdraw(
    admin: &Client,
    provider: &str,
    timeout: Duration,
) -> Result<bool, BackendError> {
    let config = usable(admin, timeout).await?;
    let (write, gone) = withdrawn(&config, provider);
    if let Some(set) = write {
        catalog::update_config(admin, set, timeout).await?;
    }
    Ok(gone)
}

/// What to call `provider` in a sentence: its shown name, or "that
/// provider" for a hidden one.
pub(crate) fn named(provider: &str) -> &str {
    match providers::entry(provider) {
        Some(entry) if entry.visibility == Visibility::Hidden => "that provider",
        Some(entry) => entry.name,
        None => provider,
    }
}

#[cfg(test)]
#[path = "preference_tests.rs"]
mod tests;
