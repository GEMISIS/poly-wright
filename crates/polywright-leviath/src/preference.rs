//! Where a provider stands in Leviath's provider preference, and the two
//! changes PolyWright makes to it.
//!
//! A specialist's graph names bare models, and Leviath sends a bare model
//! name only to a provider in the preference: `provider_order`, the one
//! routing setting Leviath has (it retired `default_provider`, and folds a
//! config that still names one into the head of the order when it loads).
//! An empty order means no provider is set up. PolyWright only ever writes
//! `provider_order`, and never moves an entry in it.
//!
//! PolyWright runs whichever `lev` the user has (`POLYWRIGHT_LEV`, the
//! running daemon's own executable, the login shell's), never one it
//! installed at its own pinned Leviath. An older `lev` still has
//! `default_provider`, and there an order that names only the provider
//! PolyWright added would override a default that served, so it would stop
//! serving without a word. Every server PolyWright talks to is probed first,
//! and one whose routing still has `defaultProvider`
//! ([`crate::ops::RETIRED_FIELDS`]) is refused as outdated, saying to
//! update Leviath, before anything here reads or writes its order.
//!
//! - **Adding a provider** ([`append`]), right after it was connected
//!   (a key stored, a sign-in finished) or the user asked: one already
//!   anywhere in the order counts as set up, and nothing changes. Otherwise
//!   it goes at the end, so the providers the user already has come first
//!   ([`appended`]).
//! - **Taking a provider back out** ([`withdraw`]), after its key or
//!   sign-in was taken away, and only for one PolyWright added (the caller
//!   checks), and only when Leviath can no longer use it: it leaves the
//!   order. Nothing else moves ([`withdrawn`]).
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
/// already anywhere in the order, whatever its place. Otherwise it goes at
/// the end, and only this provider is PolyWright's.
pub fn appended(config: &ConfigShape, provider: &str) -> Option<Vec<String>> {
    let mut order = config.routing.provider_order.clone();
    if !set_up(config, provider) || order.iter().any(|name| name == provider) {
        return None;
    }
    order.push(provider.to_string());
    Some(order)
}

/// Whether Leviath can use `provider` in `config`: a provider turned on,
/// or a gateway, which Leviath lists only while it is configured. Adding
/// and taking out read the same answer, so a gateway PolyWright added is
/// never taken back out while it still serves.
fn set_up(config: &ConfigShape, provider: &str) -> bool {
    let enabled = config
        .providers
        .iter()
        .any(|row| row.is_enabled && row.id == provider);
    enabled
        || config
            .gateways
            .iter()
            .any(|gateway| gateway.name == provider)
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
/// `provider` itself. One already in the order, or not set up, is left as
/// it is.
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
/// leaves the order, which may then be empty. Every other entry stays as
/// it is.
pub fn withdrawn(config: &ConfigShape, provider: &str) -> (Option<serde_json::Value>, bool) {
    if set_up(config, provider) {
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

#[cfg(test)]
#[path = "preference_tests.rs"]
mod tests;
