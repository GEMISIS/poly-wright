//! Checking Leviath without a project: whether it is installed and ready,
//! for the start-up check and first-run setup.
//!
//! It runs the same `lev` lookup and preflight a project window runs before
//! starting its sidecar, and stops there: it starts no daemon and no
//! sidecar, so checking is safe at any time and changes nothing.

use std::path::Path;

use polywright_backend::BackendStatus;

use crate::{LeviathParts, preflight, resolve};

/// Whether Leviath is installed and ready to run specialists, checking with
/// `lev` itself (or the one at `lev`, when given) on `parts`.
pub async fn check(lev: Option<&Path>, parts: &LeviathParts) -> BackendStatus {
    let host = parts.host.as_ref();
    let spawner = parts.spawner.as_ref();
    let lev = resolve::lev_path(lev, host, spawner, parts.timings.shell).await;
    match preflight::run(&lev, host, spawner, parts.timings.command).await {
        Ok(found) => BackendStatus::Ready {
            version: found.version,
        },
        Err(status) => status,
    }
}

/// [`check`], on a runtime of its own, for a caller that is not async. It
/// waits for the `lev` commands, so call it off the UI thread.
pub fn check_now(parts: &LeviathParts) -> BackendStatus {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the OS refused PolyWright a runtime to check Leviath on")
        .block_on(check(None, parts))
}

#[cfg(test)]
#[path = "check_tests.rs"]
mod tests;
