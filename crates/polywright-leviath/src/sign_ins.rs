//! Where Leviath's browser sign-in providers stand, signing out of one, and
//! taking a provider's key back out of Leviath's settings.
//!
//! `providers` lists the sign-in providers only (an API-key provider is
//! never signed in to), each with whether a sign-in is stored and for which
//! account; it needs no admin rights. `signOutProvider` forgets a stored
//! sign-in and leaves the config alone, and `updateConfig` with `clearKey`
//! takes a key away; both need `--allow-admin`, so they go to an
//! [`crate::admin::AdminSession`].

use std::time::Duration;

use polywright_backend::BackendError;
use polywright_core::capability::ProviderState;
use serde::Deserialize;
use serde_json::json;

use crate::catalog::{ask, update_config};
use crate::gql::Client;

/// Every browser sign-in provider, signed in or not.
pub const PROVIDERS: &str = "query PolywrightProviderStates($after: Cursor) {
  providers(first: 50, after: $after) {
    cursor
    results { name enabled signedIn account plan }
  }
}";

/// Forget a provider's stored sign-in.
pub const SIGN_OUT: &str = "mutation PolywrightSignOut($request: SignOutProviderRequest!) {
  signOutProvider(request: $request) { provider { name signedIn } }
}";

/// The most pages of providers read: past it, a server whose cursor never
/// ends cannot keep PolyWright reading.
pub const MAX_PROVIDER_PAGES: usize = 10;

/// One provider from [`PROVIDERS`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProviderRow {
    name: String,
    enabled: bool,
    signed_in: bool,
    account: Option<String>,
    plan: Option<String>,
}

/// One page of [`PROVIDERS`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct ProviderPage {
    cursor: Option<String>,
    results: Vec<ProviderRow>,
}

/// `{ providers }` from [`PROVIDERS`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct ProvidersData {
    providers: ProviderPage,
}

/// Every browser sign-in provider behind `client`, signed in or not.
pub async fn states(
    client: &Client,
    timeout: Duration,
) -> Result<Vec<ProviderState>, BackendError> {
    let mut states = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..MAX_PROVIDER_PAGES {
        let page: ProvidersData =
            ask(client, PROVIDERS, json!({ "after": after }), timeout).await?;
        states.extend(page.providers.results.into_iter().map(|row| ProviderState {
            provider: row.name,
            enabled: row.enabled,
            signed_in: row.signed_in,
            account: row.account,
            plan: row.plan,
        }));
        match page.providers.cursor {
            Some(cursor) => after = Some(cursor),
            None => break,
        }
    }
    Ok(states)
}

/// Forget `provider`'s stored sign-in through `admin`, a `--allow-admin`
/// server.
pub async fn sign_out(
    admin: &Client,
    provider: &str,
    timeout: Duration,
) -> Result<(), BackendError> {
    let request = json!({ "request": { "provider": provider } });
    let answer: serde_json::Value = ask(admin, SIGN_OUT, request, timeout).await?;
    drop(answer);
    Ok(())
}

/// Take `provider`'s key out of Leviath's settings through `admin`, a
/// `--allow-admin` server.
pub async fn forget_key(
    admin: &Client,
    provider: &str,
    timeout: Duration,
) -> Result<(), BackendError> {
    let write = json!({ "provider": provider, "clearKey": true });
    update_config(admin, json!({ "providers": [write] }), timeout).await
}

#[cfg(test)]
#[path = "sign_ins_tests.rs"]
mod tests;
