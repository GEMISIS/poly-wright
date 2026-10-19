//! What the user sets up in Leviath with no project open: sharing the model
//! key with specialists, letting specialists use it, and stopping a sandbox
//! profile's daemon.
//!
//! Sharing a key is the same passthrough a connected provider gets
//! ([`crate::catalog::write_provider`] with an API key): an
//! [`AdminSession`] writes `updateConfig.providers[{provider, key}]`, so it
//! works whichever credential store Leviath keeps its keys in. The key only
//! travels as a [`Secret`], and is masked out of any error. In the same
//! session an empty provider preference is filled with the provider (see
//! [`crate::preference`]).

use std::path::Path;

use polywright_backend::BackendError;
use polywright_core::Secret;
use polywright_core::setup::ProviderPreference;

use crate::admin::AdminSession;
use crate::preflight::{lev_command, tail};
use crate::{LeviathParts, catalog, preference, resolve};

/// The provider PolyWright's own key is for.
pub const META_PROVIDER: &str = "meta";

/// Give Leviath `key` for `provider` through a settings server, with `lev`
/// (or the one found the way a window finds it) on `parts`, then fill an
/// empty preference with `provider` in the same session. Where `provider`
/// stands afterwards.
pub async fn share_key(
    lev: Option<&Path>,
    parts: &LeviathParts,
    provider: &str,
    key: &Secret,
) -> Result<ProviderPreference, BackendError> {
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

/// [`share_key`] for Meta's key, on a runtime of its own, for a caller that
/// is not async. It waits for `lev`, so call it off the UI thread.
pub fn share_key_now(
    parts: &LeviathParts,
    key: &Secret,
) -> Result<ProviderPreference, BackendError> {
    runtime().block_on(share_key(None, parts, META_PROVIDER, key))
}

/// Put `provider` at the end of Leviath's provider preference through a
/// settings server (a one-way door the user confirmed), and say where it
/// stands afterwards.
pub async fn prefer_provider(
    lev: Option<&Path>,
    parts: &LeviathParts,
    provider: &str,
) -> Result<ProviderPreference, BackendError> {
    let session = AdminSession::open(lev, parts, "prefer").await?;
    let preferred = preference::prefer(session.client(), provider, parts.timings.request).await;
    session.close().await;
    preferred
}

/// [`prefer_provider`] for Meta, on a runtime of its own, for a caller that
/// is not async. It waits for `lev`, so call it off the UI thread.
pub fn prefer_meta_now(parts: &LeviathParts) -> Result<ProviderPreference, BackendError> {
    runtime().block_on(prefer_provider(None, parts, META_PROVIDER))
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

/// [`read_preference`] for Meta, on a runtime of its own, for a caller that
/// is not async. It waits for `lev`, so call it off the UI thread.
pub fn meta_preference_now(parts: &LeviathParts) -> ProviderPreference {
    runtime().block_on(read_preference(None, parts, META_PROVIDER))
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
