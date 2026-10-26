//! Where a provider stands in Leviath's provider preference, and the two
//! changes PolyWright makes to it.
//!
//! A specialist's graph names bare models, and Leviath sends a bare model
//! name only to a provider in the preference: `provider_order`, or
//! `default_provider` alone when that order is empty. A fresh Leviath home
//! names `anthropic` as its default, so a user whose only key is Meta's has
//! specialists that find no usable provider.
//!
//! - **Filling an empty preference** ([`fill_default`]), right after a key is
//!   shared, in the same settings session: only when that provider is the
//!   only one set up, the order is empty, and the default provider is not set
//!   up, does it become the default. There is no preference to override
//!   then.
//! - **Adding to a preference the user has** ([`prefer`]), only once the
//!   user confirmed it: the provider goes at the end, so their own order
//!   still wins wherever their providers serve a model.
//!
//! Reading where a provider stands ([`read`]) is the `config` query, which
//! needs no admin rights.

use std::time::Duration;

use polywright_backend::BackendError;
use polywright_core::Secret;
use polywright_core::capability::ConnectHow;
use polywright_core::setup::ProviderPreference;
use serde_json::json;

use crate::catalog::{self, split};
use crate::catalog_ops::ConfigShape;
use crate::gql::Client;

/// Where `provider` stands in the preference, read through `client`.
pub async fn read(
    client: &Client,
    provider: &str,
    timeout: Duration,
) -> Result<ProviderPreference, BackendError> {
    let config = catalog::config(client, timeout).await?;
    Ok(standing(config, provider))
}

/// Where `provider` stands in `config`'s preference.
fn standing(config: ConfigShape, provider: &str) -> ProviderPreference {
    let (providers, order) = split(config);
    ProviderPreference::of(provider, &providers, &order)
}

/// Whether `provider`, just shared, should become the default provider:
/// nothing else is set up (no other provider turned on, no gateway), the
/// provider order is empty, and the default provider is not one that is set
/// up. Then the preference is empty, and filling it overrides nothing.
pub fn fills_default(config: &ConfigShape, provider: &str) -> bool {
    let others = config
        .providers
        .iter()
        .any(|row| row.is_enabled && row.id != provider);
    let gateways = !config.gateways.is_empty();
    let default = &config.routing.default_provider;
    let default_set_up = config
        .providers
        .iter()
        .any(|row| row.is_enabled && row.id == *default);
    !others && !gateways && config.routing.provider_order.is_empty() && !default_set_up
}

/// Write `key` for `provider` through `admin`, a `--allow-admin` server,
/// then [`fill_default`] in the same session.
pub async fn share(
    admin: &Client,
    provider: &str,
    key: &Secret,
    timeout: Duration,
) -> Result<ProviderPreference, BackendError> {
    let how = ConnectHow::ApiKey {
        provider: provider.to_string(),
        get_key_url: None,
        steps: Vec::new(),
    };
    catalog::write_provider(admin, &how, Some(key), timeout).await?;
    fill_default(admin, provider, timeout).await
}

/// After `provider`'s key was written through `admin`: make it the default
/// when [`fills_default`] says the preference is empty, and say where it
/// stands.
pub async fn fill_default(
    admin: &Client,
    provider: &str,
    timeout: Duration,
) -> Result<ProviderPreference, BackendError> {
    let config = catalog::config(admin, timeout).await?;
    if !fills_default(&config, provider) {
        return Ok(standing(config, provider));
    }
    let set = json!({ "set": { "defaultProvider": provider } });
    catalog::update_config(admin, set, timeout).await?;
    Ok(ProviderPreference::Preferred { made_default: true })
}

/// Put `provider` at the end of the preference through `admin`: after the
/// order, or after the default provider when the order is empty. One that
/// is already preferred is left where it is, and one that is not set up is
/// refused, since a preference naming it would serve nothing.
pub async fn prefer(
    admin: &Client,
    provider: &str,
    timeout: Duration,
) -> Result<ProviderPreference, BackendError> {
    let config = catalog::config(admin, timeout).await?;
    match standing(config, provider) {
        ProviderPreference::NotSetUp => Err(BackendError::Rejected(format!(
            "Leviath has no key for {provider} yet, so specialists can't use it. Share your key \
             with specialists first."
        ))),
        ProviderPreference::LeftOut { mut preference } => {
            preference.push(provider.to_string());
            let set = json!({ "set": { "providerOrder": preference } });
            catalog::update_config(admin, set, timeout).await?;
            Ok(ProviderPreference::Preferred {
                made_default: false,
            })
        }
        preferred => Ok(preferred),
    }
}

#[cfg(test)]
#[path = "preference_tests.rs"]
mod tests;
