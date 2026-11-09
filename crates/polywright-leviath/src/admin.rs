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
//! Like a window's sidecar it attaches to the running daemon and stops when
//! PolyWright's end of its stdin closes, so a crash leaves none behind.
//!
//! The same kind of server, without `--allow-admin`, reads the settings when
//! no project is open ([`AdminSession::open_reader`]). Reading starts
//! nothing the user did not already have running: with the daemon stopped,
//! it is refused rather than started.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::OnceCell;

use polywright_backend::BackendError;
use polywright_core::Secret;
use polywright_core::setup::BackendStatus;

use crate::LeviathParts;
use crate::gql::{Client, Endpoint, backend_error, decode};
use crate::host::new_token;
use crate::ops::TypeShape;
use crate::preflight::{self, attention, lev_command};
use crate::resolve;
use crate::sidecar::{SERVE_ARGS, Tail, check, drain_stderr, drain_stdout, ready, serve_name};
use crate::spawn::{ChildProcess, ProcessSpec};

/// Why the settings are not read with the daemon stopped.
pub const DAEMON_STOPPED: &str =
    "the Leviath daemon is not running, so PolyWright did not start one just to read its settings";

/// A `lev serve --allow-admin` that is up, for one act, or a plain `lev
/// serve` that reads the settings.
///
/// Dropping it kills the server; [`AdminSession::close`] also waits for it
/// to exit.
pub struct AdminSession {
    client: Client,
    process: Arc<dyn ChildProcess>,
    grace: Duration,
    /// How long one request may take.
    request: Duration,
    /// [`ADMIN_PROBE`]'s answer, once an operation needed it: at most one
    /// round trip per session. A probe that failed is not kept.
    schema: OnceCell<AdminTypes>,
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
            grace: timings.grace,
            request: timings.request,
            schema: OnceCell::new(),
        };
        let tail = Tail::default();
        let stderr = tokio::spawn(drain_stderr(spawned.stderr, tail.clone()));
        let url = match tokio::time::timeout(timings.ready, ready(spawned.stdout)).await {
            Ok(Ok((url, rest))) => {
                tokio::spawn(drain_stdout(rest));
                url
            }
            not_ready => {
                session.close().await;
                // Why it said it gave up, or else what it said on stderr
                // before it did.
                let said = not_ready.ok().and_then(Result::err).unwrap_or_default();
                let _ = tokio::time::timeout(timings.grace, stderr).await;
                let why = match said.is_empty() {
                    true => tail.text(),
                    false => said,
                };
                let command = match admin {
                    true => "lev serve --allow-admin",
                    false => "lev serve",
                };
                return Err(BackendError::Unavailable(format!(
                    "Leviath's API server for settings ({command}) did not start: {why}"
                )));
            }
        };
        session.client = Client::new(Endpoint {
            url,
            token: Secret::new(token),
            subscriptions: false,
        });
        if let Err(status) = check(&session.client, timings).await {
            session.close().await;
            return Err(unready(status));
        }
        Ok(session)
    }

    /// Its GraphQL client.
    pub(crate) fn client(&self) -> &Client {
        &self.client
    }

    /// Whether this server's `lev` has what `need` names, asking
    /// [`ADMIN_PROBE`] the first time an operation needs it. Only a definite
    /// answer that it is absent is [`BackendError::Outdated`]; a probe that
    /// could not be sent or read is an ordinary failure, worth trying again.
    pub async fn require(&self, need: Need) -> Result<(), BackendError> {
        let types = self
            .schema
            .get_or_try_init(|| async {
                let answer = self
                    .client
                    .request(ADMIN_PROBE, serde_json::json!({}), self.request)
                    .await
                    .map_err(backend_error)?;
                decode::<AdminTypes>(answer).map_err(backend_error)
            })
            .await?;
        has(types, need)
    }

    /// Stop it, and wait at most the grace period for it to exit.
    pub async fn close(self) {
        self.process.kill();
        let exited = tokio::time::timeout(self.grace, self.process.wait()).await;
        if exited.is_err() {
            tracing::warn!("the settings lev serve did not stop in time");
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
    args.extend(SERVE_ARGS);
    args.extend(flag);
    let mut spec = lev_command(lev, host, &args);
    spec.env.push(("LEVIATH_API_TOKEN".into(), token.into()));
    spec
}

/// What a settings server with admin rights is asked when an operation
/// needs a request a `lev` may be too old for. Leviath shows its admin
/// requests only to an `--allow-admin` server, so a window's own sidecar
/// cannot ask, and the first such operation is where an outdated `lev`
/// shows.
pub const ADMIN_PROBE: &str = "query PolywrightAdminProbe {
  SignOutProviderRequest: __type(name: \"SignOutProviderRequest\") { inputFields { name } }
  ProviderConfigWrite: __type(name: \"ProviderConfigWrite\") { inputFields { name } }
}";

/// An admin request an operation sends that an older `lev` lacks. Other
/// operations (giving a key, signing in, filling or changing the
/// preference) need none of these, and are never probed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// Signing out of a provider: `signOutProvider`.
    SignOut,
    /// Taking a key out of the config: `updateConfig` with `clearKey`.
    ClearKey,
}

impl Need {
    /// The input type and field [`ADMIN_PROBE`] finds it by.
    pub fn field(self) -> (&'static str, &'static str) {
        match self {
            Self::SignOut => ("SignOutProviderRequest", "provider"),
            Self::ClearKey => ("ProviderConfigWrite", "clearKey"),
        }
    }

    /// What a `lev` without it is too old to do.
    pub fn needs(self) -> &'static str {
        match self {
            Self::SignOut => "sign out of a provider",
            Self::ClearKey => "forget a provider's key",
        }
    }
}

/// The types [`ADMIN_PROBE`] asked about, by name; `None` for one the
/// schema does not have.
pub type AdminTypes = BTreeMap<String, Option<TypeShape>>;

/// Whether `types`, a definite answer to [`ADMIN_PROBE`], has what `need`
/// names: `Err` with [`BackendError::Outdated`] when it says the type or
/// field is absent, or [`BackendError::Unavailable`] when it says nothing
/// about the type at all.
pub fn has(types: &AdminTypes, need: Need) -> Result<(), BackendError> {
    let (ty, field) = need.field();
    match types.get(ty) {
        None => Err(BackendError::Unavailable(format!(
            "Leviath's settings server said nothing about {ty}"
        ))),
        Some(Some(shape)) if shape.has(field) => Ok(()),
        Some(_) => Err(BackendError::Outdated {
            needs: need.needs().to_string(),
        }),
    }
}

/// The error for a Leviath that is not ready.
fn unready(status: BackendStatus) -> BackendError {
    BackendError::Unavailable(preflight::describe(&status))
}

#[cfg(test)]
#[path = "admin_tests.rs"]
mod tests;
