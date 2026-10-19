//! A short-lived `lev serve --allow-admin`, for the writes that change the
//! machine rather than run an agent.
//!
//! Leviath keeps `updateConfig`, `upsertScript` and the provider sign-in
//! behind `--allow-admin`, because what they write is what every later run
//! executes. A window's own sidecar never carries the flag. An
//! [`AdminSession`] is started for one act instead: loopback only, on a port
//! the system picks, with a fresh token in its environment (never on argv)
//! and the environment PolyWright itself runs in, so the same
//! `LEVIATH_HOME`. It is closed as soon as the act is done, and it needs no
//! project, so it also serves settings made with no project open.
//!
//! Like a window's sidecar it is written down in PolyWright's sidecar registry
//! while it runs, so one a crash left behind is stopped by the next start.
//!
//! The same kind of server, without `--allow-admin`, reads the settings when
//! no project is open ([`AdminSession::open_reader`]). Reading starts
//! nothing the user did not already have running: with the daemon stopped,
//! it is refused rather than started.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use polywright_backend::BackendError;
use polywright_core::Secret;
use polywright_core::setup::BackendStatus;

use crate::LeviathParts;
use crate::gql::{Client, Endpoint};
use crate::host::new_token;
use crate::preflight::{self, attention, lev_command};
use crate::registry::{self, Entry};
use crate::resolve;
use crate::sidecar::{Tail, check, drain_stderr, drain_stdout, ready, serve_name};
use crate::spawn::{ChildProcess, ProcessSpec};

/// Why the settings are not read with the daemon stopped.
pub const DAEMON_STOPPED: &str =
    "the Leviath daemon is not running, so PolyWright did not start one just to read its settings";

/// A `lev serve --allow-admin` that is up, for one act, or a plain `lev
/// serve` that reads the settings.
///
/// Dropping it kills the server; [`AdminSession::close`] also waits for it
/// to exit and takes its registry entry away.
pub struct AdminSession {
    client: Client,
    process: Arc<dyn ChildProcess>,
    entry: Option<PathBuf>,
    grace: Duration,
}

impl AdminSession {
    /// Start one, with `lev` (or the `lev` found the way a window's sidecar
    /// finds it) on `parts`, named after `tag`. Preflight runs first, as it
    /// does for a window's sidecar but without `lev doctor`: a settings
    /// server is how a Leviath with no provider gets one. The daemon is
    /// started when it is not running; it is never stopped or replaced.
    pub async fn open(
        lev: Option<&Path>,
        parts: &LeviathParts,
        tag: &str,
    ) -> Result<Self, BackendError> {
        Self::open_as(lev, parts, tag, true).await
    }

    /// Start one without admin rights, only to read the settings, named
    /// `pw-read-<tag>`. Refused, with nothing started, when the daemon is
    /// not running.
    pub async fn open_reader(
        lev: Option<&Path>,
        parts: &LeviathParts,
        tag: &str,
    ) -> Result<Self, BackendError> {
        Self::open_as(lev, parts, tag, false).await
    }

    /// [`AdminSession::open`], or with `admin` unset
    /// [`AdminSession::open_reader`].
    async fn open_as(
        lev: Option<&Path>,
        parts: &LeviathParts,
        tag: &str,
        admin: bool,
    ) -> Result<Self, BackendError> {
        let host = parts.host.as_ref();
        let spawner = parts.spawner.as_ref();
        let timings = &parts.timings;
        let registry = registry::dir(host);
        if let Some(dir) = &registry {
            registry::sweep(dir, host, spawner, timings.command).await;
        }
        let lev = resolve::lev_path(lev, host, spawner, timings.shell).await;
        let found = preflight::serve_checks(&lev, host, spawner, timings.command)
            .await
            .map_err(unready)?;
        match (found.daemon_running, admin) {
            (true, _) => {}
            (false, true) => preflight::start_daemon(&lev, host, spawner, timings.ready)
                .await
                .map_err(unready)?,
            (false, false) => return Err(BackendError::Unavailable(DAEMON_STOPPED.to_string())),
        }
        let token = new_token(host).map_err(|error| {
            unready(attention(
                format!("PolyWright could not make a token for Leviath: {error}"),
                "Try again; if it keeps failing, restart PolyWright.",
            ))
        })?;
        let spawned = spawner
            .spawn(&serve_spec(&lev, host, tag, &token, admin))
            .map_err(|error| {
                unready(attention(
                    format!("PolyWright could not start `lev serve`: {error}"),
                    "Check that `lev serve --help` works in a terminal.",
                ))
            })?;
        let mut session = Self {
            client: Client::new(Endpoint {
                url: String::new(),
                token: Secret::new(token.clone()),
                subscriptions: false,
            }),
            process: spawned.child,
            entry: None,
            grace: timings.grace,
        };
        let tail = Tail::default();
        let stderr = tokio::spawn(drain_stderr(spawned.stderr, tail.clone()));
        let url = match tokio::time::timeout(timings.ready, ready(spawned.stdout)).await {
            Ok(Ok((url, rest))) => {
                tokio::spawn(drain_stdout(rest));
                url
            }
            Ok(Err(())) | Err(_) => {
                session.close().await;
                // What it said before it gave up, for the message.
                let _ = tokio::time::timeout(timings.grace, stderr).await;
                let command = match admin {
                    true => "lev serve --allow-admin",
                    false => "lev serve",
                };
                return Err(BackendError::Unavailable(format!(
                    "Leviath's API server for settings ({command}) did not start: {}",
                    tail.text()
                )));
            }
        };
        session.entry = registry
            .zip(session.process.id())
            .and_then(|(dir, serve_pid)| {
                let entry = Entry {
                    owner_pid: host.pid(),
                    serve_pid,
                    port: registry::port_of(&url),
                    started_at: registry::now(),
                };
                registry::save(&dir, &entry).ok()
            });
        session.client = Client::new(Endpoint {
            url,
            token: Secret::new(token),
            subscriptions: false,
        });
        if let Err(status) = check(&session.client, timings.request).await {
            session.close().await;
            return Err(unready(status));
        }
        Ok(session)
    }

    /// Its GraphQL client.
    pub(crate) fn client(&self) -> &Client {
        &self.client
    }

    /// Stop it, wait at most the grace period for it to exit, and take its
    /// registry entry away once it has.
    pub async fn close(self) {
        self.process.kill();
        let exited = tokio::time::timeout(self.grace, self.process.wait()).await;
        match (exited, &self.entry) {
            (Ok(_), Some(path)) => registry::remove(path),
            (Err(_), _) => {
                tracing::warn!(
                    "the settings lev serve did not stop in time; the next start stops it"
                );
            }
            (Ok(_), None) => {}
        }
    }
}

impl Drop for AdminSession {
    fn drop(&mut self) {
        self.process.kill();
    }
}

/// The `lev serve` command for a settings server, named `pw-admin-<tag>`
/// with `--allow-admin` when `admin` is set and `pw-read-<tag>` without it,
/// with `token` in its environment only.
pub fn serve_spec(
    lev: &Path,
    host: &dyn crate::host::Host,
    tag: &str,
    token: &str,
    admin: bool,
) -> ProcessSpec {
    let (kind, flag) = match admin {
        true => ("admin", Some("--allow-admin")),
        false => ("read", None),
    };
    let name = serve_name(&format!("{kind}-{tag}"));
    let mut args = vec![
        "serve",
        "--host",
        "127.0.0.1",
        "--port",
        "0",
        "--name",
        &name,
    ];
    args.extend(flag);
    let mut spec = lev_command(lev, host, &args);
    spec.env.push(("LEVIATH_API_TOKEN".into(), token.into()));
    spec
}

/// The error for a Leviath that is not ready.
fn unready(status: BackendStatus) -> BackendError {
    BackendError::Unavailable(preflight::describe(&status))
}

#[cfg(test)]
#[path = "admin_tests.rs"]
mod tests;
