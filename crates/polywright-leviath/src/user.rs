//! What the user sets up in Leviath with no project open: sharing the model
//! key with specialists, and stopping a sandbox profile's daemon.
//!
//! Sharing a key is the same passthrough a connected provider gets
//! ([`crate::catalog::write_provider`] with [`ConnectHow::ApiKey`]): an
//! [`AdminSession`] writes `updateConfig.providers[{provider, key}]`, so it
//! works whichever credential store Leviath keeps its keys in. The key only
//! travels as a [`Secret`], and is masked out of any error.

use std::path::Path;

use polywright_backend::BackendError;
use polywright_core::Secret;
use polywright_core::capability::ConnectHow;

use crate::admin::AdminSession;
use crate::preflight::{lev_command, tail};
use crate::{LeviathParts, catalog, resolve};

/// The provider PolyWright's own key is for.
pub const META_PROVIDER: &str = "meta";

/// Give Leviath `key` for `provider` through a settings server, with `lev`
/// (or the one found the way a window finds it) on `parts`.
pub async fn share_key(
    lev: Option<&Path>,
    parts: &LeviathParts,
    provider: &str,
    key: &Secret,
) -> Result<(), BackendError> {
    let how = ConnectHow::ApiKey {
        provider: provider.to_string(),
        get_key_url: None,
    };
    let shared = async {
        let session = AdminSession::open(lev, parts, "key").await?;
        let written =
            catalog::write_provider(session.client(), &how, Some(key), parts.timings.request).await;
        session.close().await;
        written.map(drop)
    };
    shared
        .await
        .map_err(|error| catalog::mask(error, Some(key)))
}

/// [`share_key`] for Meta's key, on a runtime of its own, for a caller that
/// is not async. It waits for `lev`, so call it off the UI thread.
pub fn share_key_now(parts: &LeviathParts, key: &Secret) -> Result<(), BackendError> {
    runtime().block_on(share_key(None, parts, META_PROVIDER, key))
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
