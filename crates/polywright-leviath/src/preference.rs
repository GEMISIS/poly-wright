//! Where a provider stands in Leviath's provider preference, and the two
//! changes PolyWright makes to it.
//!
//! A specialist's graph names bare models, and Leviath sends a bare model
//! name only to a provider in the preference: `provider_order`, or
//! `default_provider` alone when that order is empty. A fresh Leviath home
//! names `anthropic` as its default, so a user whose only provider is one
//! PolyWright connected has specialists that find no usable provider.
//!
//! - **Filling an empty preference** ([`fill_default`]), right after a
//!   provider is connected or chosen, in the same settings session: only
//!   when nothing but PolyWright's own providers is set up, the order is
//!   empty, and the default provider is not set up, does that provider
//!   become the default; the order stays empty, so Leviath follows the
//!   default alone and a default the user later changes in Leviath still
//!   leads. There is no preference to override then.
//! - **Adding to a preference the user has** ([`prefer`]), only once the
//!   user confirmed it. PolyWright never moves an entry it did not add: the
//!   new order is every entry not in `preferred_by_polywright`, in its
//!   existing order, then PolyWright's own entries that are set up, best
//!   first ([`ordered`]).
//!
//! - **Taking a provider back out** ([`withdraw`]), after its key or
//!   sign-in was taken away, and only for one PolyWright added (the caller
//!   checks), and only when Leviath can no longer use it: it leaves the
//!   order. When it was the default and PolyWright filled that default
//!   (the caller records it, see [`fill_default`]), the default moves to
//!   the best provider left, which the caller records, or, with none left,
//!   goes back to Leviath's own built-in default ([`withdrawn`]). A default
//!   the user or Leviath set is never touched.
//!
//! A browser sign-in provider that is signed out counts as not set up
//! throughout, though Leviath keeps its config.
//!
//! The first two answer a [`PreferenceChange`] whose `added` the caller
//! records in `preferred_by_polywright`, so the next change knows which
//! entries are PolyWright's to move. Reading where a provider stands ([`read`]) is the
//! `config` query, which needs no admin rights.

use std::time::Duration;

use polywright_backend::BackendError;
use polywright_core::Secret;
use polywright_core::capability::ConnectHow;
use polywright_core::providers::{self, Visibility};
use polywright_core::setup::{PreferenceChange, ProviderPreference, Withdrawal};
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

/// The provider to make the default when the preference is empty: nothing
/// but providers from PolyWright's catalog is turned on, there is no
/// gateway, the provider order is empty, and the default provider is not
/// one that is set up. Then filling it overrides nothing. The provider
/// `named` (just connected, or chosen by the user) is chosen when it is
/// turned on; with none named, the best (lowest tier) shown provider that
/// is turned on is, and a hidden one never is. `None` when the preference
/// is not empty, or nothing fits.
pub fn fills_default(config: &ConfigShape, named: Option<&str>) -> Option<String> {
    let enabled: Vec<&str> = config
        .providers
        .iter()
        .filter(|row| row.is_enabled)
        .map(|row| row.id.as_str())
        .collect();
    let foreign = enabled.iter().any(|id| providers::entry(id).is_none());
    let default = config.routing.default_provider.as_str();
    let empty = config.gateways.is_empty()
        && config.routing.provider_order.is_empty()
        && !enabled.contains(&default);
    if foreign || !empty {
        return None;
    }
    let chosen = match named {
        Some(named) => enabled.into_iter().find(|id| *id == named),
        None => enabled
            .into_iter()
            .filter(|id| providers::is_shown(id))
            .min_by_key(|id| providers::tier(id)),
    };
    chosen.map(str::to_string)
}

/// The provider order once PolyWright has added to it: every entry of
/// `current` not in `by_polywright`, in its existing order, then every
/// entry of `by_polywright` that is `configured`, best first by
/// [`providers::tier`] (ties keep `by_polywright`'s order). PolyWright
/// never moves an entry it did not add.
pub fn ordered(current: &[String], by_polywright: &[String], configured: &[String]) -> Vec<String> {
    let mut order: Vec<String> = current
        .iter()
        .filter(|name| !by_polywright.contains(name))
        .cloned()
        .collect();
    let mut ours: Vec<&String> = Vec::new();
    for name in by_polywright {
        if configured.contains(name) && !ours.contains(&name) {
            ours.push(name);
        }
    }
    ours.sort_by_key(|name| providers::tier(name));
    order.extend(ours.into_iter().cloned());
    order
}

/// Write `key` for `provider` through `admin`, a `--allow-admin` server,
/// then [`fill_default`] in the same session.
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
    fill_default(admin, provider, timeout).await
}

/// After `provider` was connected or chosen through `admin`: make it the
/// default when [`fills_default`] says the preference is empty and it is
/// turned on, leaving the order empty, and say where it stands and what
/// was added.
pub async fn fill_default(
    admin: &Client,
    provider: &str,
    timeout: Duration,
) -> Result<PreferenceChange, BackendError> {
    let config = usable(admin, timeout).await?;
    if fills_default(&config, Some(provider)).is_none() {
        return Ok(PreferenceChange::unchanged(standing(config, provider)));
    }
    let set = json!({ "set": { "defaultProvider": provider } });
    catalog::update_config(admin, set, timeout).await?;
    Ok(PreferenceChange {
        standing: ProviderPreference::Preferred { made_default: true },
        added: vec![provider.to_string()],
    })
}

/// Add `provider` to the preference through `admin`, as [`ordered`] places
/// it with what PolyWright added before (`by_polywright`). One that is
/// already preferred is left where it is, and one that is not set up is
/// refused, since a preference naming it would serve nothing.
pub async fn prefer(
    admin: &Client,
    provider: &str,
    by_polywright: &[String],
    timeout: Duration,
) -> Result<PreferenceChange, BackendError> {
    let config = usable(admin, timeout).await?;
    let (known, current) = split(config);
    match ProviderPreference::of(provider, &known, &current) {
        ProviderPreference::NotSetUp => Err(BackendError::Rejected(format!(
            "Leviath has nothing set up for {} yet, so specialists can't use it. Connect it \
             first.",
            named(provider)
        ))),
        ProviderPreference::LeftOut { .. } => {
            let mut ours = by_polywright.to_vec();
            ours.push(provider.to_string());
            let configured: Vec<String> = known
                .iter()
                .filter(|info| info.configured)
                .map(|info| info.id.clone())
                .collect();
            let order = ordered(&current, &ours, &configured);
            let set = json!({ "set": { "providerOrder": order } });
            catalog::update_config(admin, set, timeout).await?;
            Ok(PreferenceChange {
                standing: ProviderPreference::Preferred {
                    made_default: false,
                },
                added: vec![provider.to_string()],
            })
        }
        preferred => Ok(PreferenceChange::unchanged(preferred)),
    }
}

/// The provider a fresh Leviath home names as its default. Leviath has no
/// way to leave `defaultProvider` unset, so clearing a default PolyWright
/// filled puts this back.
const LEVIATH_DEFAULT: &str = "anthropic";

/// What taking `provider` out of `config`'s preference comes to, decided
/// from Leviath's state after its key or sign-in was taken away: when it
/// is still turned on (a key an environment variable gives, a copy Leviath
/// kept), nothing changes. When it is gone, it leaves the order, and, when
/// it was the default and PolyWright filled it (`default_filled`), the
/// default moves to the first turned-on provider left in the order, else
/// to the best (lowest tier) shown provider still turned on, which is the
/// one promoted, else (nothing is left) is cleared back to Leviath's own
/// default. A default PolyWright did not fill stays. The write, `None`
/// when nothing would change. Nothing else moves.
pub fn withdrawn(
    config: &ConfigShape,
    provider: &str,
    default_filled: bool,
) -> (Option<serde_json::Value>, Withdrawal) {
    let enabled = |id: &str| {
        config
            .providers
            .iter()
            .any(|row| row.is_enabled && row.id == id)
    };
    if enabled(provider) {
        return (None, Withdrawal::default());
    }
    let routing = &config.routing;
    let order: Vec<&String> = routing
        .provider_order
        .iter()
        .filter(|name| *name != provider)
        .collect();
    let mut set = serde_json::Map::new();
    if order.len() != routing.provider_order.len() {
        set.insert("providerOrder".into(), json!(order));
    }
    let mut promoted = None;
    let mut cleared = false;
    if routing.default_provider == provider && default_filled {
        let next = order
            .iter()
            .map(|name| name.as_str())
            .find(|id| enabled(id));
        let best = || {
            providers::shown()
                .map(|entry| entry.id)
                .filter(|id| enabled(id))
                .min_by_key(|id| providers::tier(id))
        };
        promoted = next.or_else(best).map(str::to_string);
        cleared = promoted.is_none();
        let default = promoted.as_deref().unwrap_or(LEVIATH_DEFAULT);
        set.insert("defaultProvider".into(), json!(default));
    }
    let write = (!set.is_empty()).then(|| json!({ "set": set }));
    let withdrawal = Withdrawal {
        removed: true,
        promoted,
        cleared,
    };
    (write, withdrawal)
}

/// Take `provider` out of the preference through `admin`, as [`withdrawn`]
/// says from Leviath's state now (`default_filled`: whether PolyWright
/// filled the default); nothing is written when nothing would change.
pub async fn withdraw(
    admin: &Client,
    provider: &str,
    default_filled: bool,
    timeout: Duration,
) -> Result<Withdrawal, BackendError> {
    let config = usable(admin, timeout).await?;
    let (write, withdrawal) = withdrawn(&config, provider, default_filled);
    if let Some(set) = write {
        catalog::update_config(admin, set, timeout).await?;
    }
    Ok(withdrawal)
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
