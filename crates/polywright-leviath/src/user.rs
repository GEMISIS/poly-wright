//! What the user sets up in Leviath with no project open: giving a provider
//! its key, signing in to one, signing out or forgetting a key, letting
//! specialists use a provider, and stopping the sandbox's daemon.
//!
//! Giving a key is the same passthrough a connected provider gets
//! ([`crate::catalog::write_provider`] with an API key): an
//! [`AdminSession`] writes `updateConfig.providers[{provider, key}]`, so it
//! works whichever credential store Leviath keeps its keys in. The key only
//! travels as a [`Secret`], and is masked out of any error. In the same
//! session an empty provider preference is filled (see
//! [`crate::preference`]). Every change answers a [`PreferenceChange`] whose
//! `added` the caller records, so a later change moves only what PolyWright
//! added.
//!
//! Each `*_now` function runs its async twin on a runtime of its own, for a
//! caller that is not async. They wait for `lev`, so call them off the UI
//! thread.

use std::path::Path;

use polywright_backend::{BackendError, Providers};
use polywright_core::Secret;
use polywright_core::capability::{ConnectHow, ProviderState};
use polywright_core::provider_commands::SIGN_IN_UNFINISHED;
use polywright_core::setup::{PreferenceChange, ProviderPreference, Withdrawal};

use crate::admin::{AdminSession, Need};
use crate::catalog::Written;
use crate::preflight::{lev_command, tail};
use crate::{LeviathParts, catalog, preference, resolve, sign_ins};

/// Give Leviath `key` for `provider` through a settings server, with `lev`
/// (or the one found the way a window finds it) on `parts`, then fill an
/// empty preference in the same session.
pub async fn share_key(
    lev: Option<&Path>,
    parts: &LeviathParts,
    provider: &str,
    key: &Secret,
) -> Result<PreferenceChange, BackendError> {
    let timeout = parts.timings.request;
    let shared = async {
        let session = AdminSession::open(lev, parts, "key").await?;
        let written = preference::share(session.client(), provider, key, timeout).await;
        session.close().await;
        written
    };
    shared
        .await
        .map_err(|error| catalog::mask(error, Some(key)))
}

/// [`share_key`], blocking.
pub fn share_key_now(
    parts: &LeviathParts,
    provider: &str,
    key: &Secret,
) -> Result<PreferenceChange, BackendError> {
    runtime().block_on(share_key(None, parts, provider, key))
}

/// Add `provider` to Leviath's provider preference through a settings
/// server (a one-way door the user confirmed), after every entry
/// PolyWright did not add; `by_polywright` is what it added before.
pub async fn prefer_provider(
    lev: Option<&Path>,
    parts: &LeviathParts,
    provider: &str,
    by_polywright: &[String],
) -> Result<PreferenceChange, BackendError> {
    let session = AdminSession::open(lev, parts, "prefer").await?;
    let timeout = parts.timings.request;
    let preferred = preference::prefer(session.client(), provider, by_polywright, timeout).await;
    session.close().await;
    preferred
}

/// [`prefer_provider`], blocking.
pub fn prefer_now(
    parts: &LeviathParts,
    provider: &str,
    by_polywright: &[String],
) -> Result<PreferenceChange, BackendError> {
    runtime().block_on(prefer_provider(None, parts, provider, by_polywright))
}

/// Take `provider` out of Leviath's provider preference through a settings
/// server, after its key or sign-in was taken away: out of the order, the
/// default moving to the best of the providers PolyWright added that are
/// left when it was the default and PolyWright filled it (`own_default`
/// holds what it added); with none it stays. Only for a provider PolyWright
/// added, which the caller checks.
pub async fn withdraw_provider(
    lev: Option<&Path>,
    parts: &LeviathParts,
    provider: &str,
    own_default: Option<&[String]>,
) -> Result<Withdrawal, BackendError> {
    let session = AdminSession::open(lev, parts, "withdraw").await?;
    let timeout = parts.timings.request;
    let withdrawn = preference::withdraw(session.client(), provider, own_default, timeout).await;
    session.close().await;
    withdrawn
}

/// [`withdraw_provider`], blocking.
pub fn withdraw_now(
    parts: &LeviathParts,
    provider: &str,
    own_default: Option<&[String]>,
) -> Result<Withdrawal, BackendError> {
    runtime().block_on(withdraw_provider(None, parts, provider, own_default))
}

/// Fill an empty provider preference through a settings server: when
/// nothing but PolyWright's own providers is set up, the order is empty and
/// the default provider is not set up, the best connected shown provider
/// becomes the default. Says where `provider` stands, and what was added.
pub async fn fill_default(
    lev: Option<&Path>,
    parts: &LeviathParts,
    provider: &str,
) -> Result<PreferenceChange, BackendError> {
    let session = AdminSession::open(lev, parts, "default").await?;
    let filled = preference::fill_default(session.client(), provider, parts.timings.request).await;
    session.close().await;
    filled
}

/// [`fill_default`], blocking.
pub fn fill_default_now(
    parts: &LeviathParts,
    provider: &str,
) -> Result<PreferenceChange, BackendError> {
    runtime().block_on(fill_default(None, parts, provider))
}

/// Where `provider` stands in Leviath's provider preference, read with the
/// `config` query on a settings server without admin rights. Reading starts
/// no daemon, so with the daemon stopped, or anything else in the way, it
/// is [`ProviderPreference::Unknown`].
pub async fn read_preference(
    lev: Option<&Path>,
    parts: &LeviathParts,
    provider: &str,
) -> ProviderPreference {
    let read = async {
        let session = AdminSession::open_reader(lev, parts, "read").await?;
        let found = preference::read(session.client(), provider, parts.timings.request).await;
        session.close().await;
        found
    };
    read.await.unwrap_or_else(|error| {
        tracing::info!(%error, "Leviath's provider preference was not read");
        ProviderPreference::Unknown
    })
}

/// [`read_preference`], blocking.
pub fn read_preference_now(parts: &LeviathParts, provider: &str) -> ProviderPreference {
    runtime().block_on(read_preference(None, parts, provider))
}

/// Every provider Leviath knows and its preference, best first, and each
/// browser sign-in provider's state, read in one settings server without
/// admin rights. Reading starts no daemon.
pub async fn read_providers(
    lev: Option<&Path>,
    parts: &LeviathParts,
) -> Result<(Providers, Vec<ProviderState>), BackendError> {
    let session = AdminSession::open_reader(lev, parts, "providers").await?;
    let timeout = parts.timings.request;
    let (providers, states) = tokio::join!(
        catalog::providers(session.client(), timeout),
        sign_ins::states(session.client(), timeout)
    );
    session.close().await;
    Ok((providers?, states?))
}

/// [`read_providers`], blocking.
pub fn read_providers_now(
    parts: &LeviathParts,
) -> Result<(Providers, Vec<ProviderState>), BackendError> {
    runtime().block_on(read_providers(None, parts))
}

/// Each browser sign-in provider's state, read on a settings server
/// without admin rights. Reading starts no daemon.
pub async fn provider_states(
    lev: Option<&Path>,
    parts: &LeviathParts,
) -> Result<Vec<ProviderState>, BackendError> {
    let session = AdminSession::open_reader(lev, parts, "states").await?;
    let states = sign_ins::states(session.client(), parts.timings.request).await;
    session.close().await;
    states
}

/// [`provider_states`], blocking.
pub fn provider_states_now(parts: &LeviathParts) -> Result<Vec<ProviderState>, BackendError> {
    runtime().block_on(provider_states(None, parts))
}

/// Connect a provider as `how` says, with `key` when it takes one, then
/// fill an empty preference with it, all in one settings server. A browser
/// sign-in hands its address to `open` as soon as there is one, then keeps
/// the server up (the sign-in listens inside it) until the grant lands, or
/// refuses with [`SIGN_IN_UNFINISHED`] when it never does. Answers where
/// the provider stands and what was added to the preference.
pub async fn connect(
    lev: Option<&Path>,
    parts: &LeviathParts,
    how: &ConnectHow,
    key: Option<&Secret>,
    open: &dyn Fn(String),
) -> Result<PreferenceChange, BackendError> {
    let connected = async {
        catalog::check_key(how, key)?;
        let session = AdminSession::open(lev, parts, "connect").await?;
        let done = connect_in(session.client(), parts, how, key, open).await;
        session.close().await;
        done
    };
    connected.await.map_err(|error| catalog::mask(error, key))
}

/// [`connect`]'s work, in the settings server `admin`.
async fn connect_in(
    admin: &crate::gql::Client,
    parts: &LeviathParts,
    how: &ConnectHow,
    key: Option<&Secret>,
    open: &dyn Fn(String),
) -> Result<PreferenceChange, BackendError> {
    let timings = &parts.timings;
    let provider = match catalog::write_provider(admin, how, key, timings.request).await? {
        Written::SignIn { provider, url } => {
            open(url);
            let (poll, within) = (timings.sign_in_poll, timings.sign_in);
            if !catalog::wait_for_sign_in(admin, &provider, poll, within, timings.request).await {
                return Err(BackendError::Unavailable(SIGN_IN_UNFINISHED.to_string()));
            }
            provider
        }
        Written::Connected { provider } => provider,
    };
    preference::fill_default(admin, &provider, timings.request).await
}

/// [`connect`], blocking.
pub fn connect_now(
    parts: &LeviathParts,
    how: &ConnectHow,
    key: Option<&Secret>,
    open: &dyn Fn(String),
) -> Result<PreferenceChange, BackendError> {
    runtime().block_on(connect(None, parts, how, key, open))
}

/// Forget `provider`'s stored sign-in through a settings server, leaving
/// its config alone.
pub async fn sign_out(
    lev: Option<&Path>,
    parts: &LeviathParts,
    provider: &str,
) -> Result<(), BackendError> {
    let session = AdminSession::open(lev, parts, "sign-out").await?;
    let done = match session.require(Need::SignOut).await {
        Ok(()) => sign_ins::sign_out(session.client(), provider, parts.timings.request).await,
        Err(error) => Err(error),
    };
    session.close().await;
    done
}

/// [`sign_out`], blocking.
pub fn sign_out_now(parts: &LeviathParts, provider: &str) -> Result<(), BackendError> {
    runtime().block_on(sign_out(None, parts, provider))
}

/// Take `provider`'s key out of Leviath's settings through a settings
/// server.
pub async fn forget_key(
    lev: Option<&Path>,
    parts: &LeviathParts,
    provider: &str,
) -> Result<(), BackendError> {
    let session = AdminSession::open(lev, parts, "forget").await?;
    let done = match session.require(Need::ClearKey).await {
        Ok(()) => sign_ins::forget_key(session.client(), provider, parts.timings.request).await,
        Err(error) => Err(error),
    };
    session.close().await;
    done
}

/// [`forget_key`], blocking.
pub fn forget_key_now(parts: &LeviathParts, provider: &str) -> Result<(), BackendError> {
    runtime().block_on(forget_key(None, parts, provider))
}

/// Stop the daemon of the Leviath home `parts` run in, with `lev daemon
/// stop`, and say what `lev` answered. Only a sandbox calls this: PolyWright
/// never stops the user's own daemon.
pub async fn stop_daemon(lev: Option<&Path>, parts: &LeviathParts) -> Result<String, String> {
    let host = parts.host.as_ref();
    let spawner = parts.spawner.as_ref();
    let lev = resolve::lev_path(lev, host, spawner, parts.timings.shell).await;
    let spec = lev_command(&lev, host, &["daemon", "stop"]);
    let output = spawner
        .output(&spec, parts.timings.command)
        .await
        .map_err(|error| format!("could not run `lev daemon stop`: {error}"))?;
    // Its answer is on stdout; stderr carries its log lines, wanted only
    // when it failed.
    match output.success {
        true => Ok(tail(&output.stdout)),
        false => Err(format!(
            "`lev daemon stop` failed: {}",
            tail(&format!("{}\n{}", output.stdout, output.stderr))
        )),
    }
}

/// [`stop_daemon`] on a runtime of its own, for a caller that is not async.
pub fn stop_daemon_now(parts: &LeviathParts) -> Result<String, String> {
    runtime().block_on(stop_daemon(None, parts))
}

/// A runtime for one blocking call.
fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the OS refused PolyWright a runtime to reach Leviath on")
}

#[cfg(test)]
#[path = "user_tests.rs"]
mod tests;
