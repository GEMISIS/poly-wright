//! How [`LeviathBackend`] connects providers and installs the web tools:
//! the writes go to a short-lived [`AdminSession`], and the catalog is
//! refreshed on the window's own sidecar, which never runs with
//! `--allow-admin`.
//!
//! A provider write never depends on the window's sidecar: a Leviath with
//! no provider yet cannot start one (its doctor fails), and giving it its
//! first provider is the point. The sidecar is tried before the write, and
//! again after it when it was not up; when it still cannot start, the write
//! stands and only the catalog refresh is skipped.

use std::sync::{Arc, PoisonError};

use leviath_core::mime::registry::MimeRow;
use polywright_backend::BackendError;
use polywright_core::Secret;
use polywright_core::capability::{ConnectHow, ConnectOutcome, ProviderState};
use polywright_core::setup::{PreferenceChange, Withdrawal};

use crate::admin::{AdminSession, Need};
use crate::catalog::{self, Written};
use crate::sidecar::Live;
use crate::{LeviathBackend, preference, sign_ins};

impl LeviathBackend {
    /// A settings server for one act.
    async fn admin(&self) -> Result<AdminSession, BackendError> {
        AdminSession::open(self.lev.as_deref(), &self.parts, &self.window).await
    }

    /// [`polywright_backend::Backend::connect`], before its key is masked
    /// out of any error.
    pub(crate) async fn connect_provider(
        &self,
        how: &ConnectHow,
        key: Option<&Secret>,
    ) -> Result<ConnectOutcome, BackendError> {
        catalog::check_key(how, key)?;
        let live = self.live().await.ok();
        let session = self.admin().await?;
        let timeout = self.parts.timings.request;
        let written = catalog::write_provider(session.client(), how, key, timeout).await;
        match written {
            Ok(Written::SignIn { provider, url }) => {
                self.await_sign_in(session, live, provider);
                Ok(ConnectOutcome::OpenInBrowser { url })
            }
            Ok(Written::Connected { provider }) => {
                session.close().await;
                self.refresh_after(live, &provider).await?;
                Ok(ConnectOutcome::Done)
            }
            Err(error) => {
                session.close().await;
                Err(error)
            }
        }
    }

    /// [`polywright_backend::Backend::share_key`], before its key is masked
    /// out of any error: the key is written and an empty preference filled
    /// in one settings session, then the catalog is refreshed.
    pub(crate) async fn share_provider_key(
        &self,
        provider: &str,
        key: &Secret,
    ) -> Result<PreferenceChange, BackendError> {
        let live = self.live().await.ok();
        let session = self.admin().await?;
        let timeout = self.parts.timings.request;
        let shared = preference::share(session.client(), provider, key, timeout).await;
        session.close().await;
        let standing = shared?;
        self.refresh_after(live, provider).await?;
        Ok(standing)
    }

    /// Refresh `provider`'s models on `live`, the window's sidecar as it
    /// was before a write, or, when it was not up, on one started now. One
    /// that still cannot start (Leviath has no provider it can run on)
    /// leaves the write standing, said in the log; a refresh that fails is
    /// the caller's error.
    async fn refresh_after(
        &self,
        live: Option<Arc<Live>>,
        provider: &str,
    ) -> Result<(), BackendError> {
        let live = match live {
            Some(live) => Ok(live),
            None => self.live().await,
        };
        match live {
            Ok(live) => catalog::refresh(&live.client, provider, self.parts.timings.request).await,
            Err(error) => {
                tracing::info!(%error, "the window's Leviath server is not up to list the models");
                Ok(())
            }
        }
    }

    /// [`polywright_backend::Backend::prefer_provider`].
    pub(crate) async fn prefer(
        &self,
        provider: &str,
        by_polywright: &[String],
    ) -> Result<PreferenceChange, BackendError> {
        let session = self.admin().await?;
        let timeout = self.parts.timings.request;
        let preferred =
            preference::prefer(session.client(), provider, by_polywright, timeout).await;
        session.close().await;
        preferred
    }

    /// [`polywright_backend::Backend::fill_default`].
    pub(crate) async fn fill(&self, provider: &str) -> Result<PreferenceChange, BackendError> {
        let session = self.admin().await?;
        let timeout = self.parts.timings.request;
        let filled = preference::fill_default(session.client(), provider, timeout).await;
        session.close().await;
        filled
    }

    /// [`polywright_backend::Backend::withdraw_provider`].
    pub(crate) async fn unprefer(
        &self,
        provider: &str,
        default_filled: bool,
    ) -> Result<Withdrawal, BackendError> {
        let session = self.admin().await?;
        let timeout = self.parts.timings.request;
        let withdrawn = preference::withdraw(session.client(), provider, default_filled, timeout);
        let withdrawn = withdrawn.await;
        session.close().await;
        withdrawn
    }

    /// [`polywright_backend::Backend::forget_key`].
    /// The key is taken out in one settings session, then the catalog is
    /// refreshed on the window's own sidecar, as after sharing one, so the
    /// provider's models stop being offered.
    pub(crate) async fn forget(&self, provider: &str) -> Result<(), BackendError> {
        let live = self.live().await.ok();
        let session = self.admin().await?;
        let timeout = self.parts.timings.request;
        let forgotten = match session.require(Need::ClearKey).await {
            Ok(()) => sign_ins::forget_key(session.client(), provider, timeout).await,
            Err(error) => Err(error),
        };
        session.close().await;
        forgotten?;
        self.refresh_after(live, provider).await.map_err(|_| {
            BackendError::Unavailable(format!(
                "the key for {} is gone, but Leviath could not list the models again yet",
                preference::named(provider)
            ))
        })
    }

    /// [`polywright_backend::Backend::sign_out`].
    pub(crate) async fn signed_out(&self, provider: &str) -> Result<(), BackendError> {
        let session = self.admin().await?;
        let timeout = self.parts.timings.request;
        let done = match session.require(Need::SignOut).await {
            Ok(()) => sign_ins::sign_out(session.client(), provider, timeout).await,
            Err(error) => Err(error),
        };
        session.close().await;
        done
    }

    /// [`polywright_backend::Backend::provider_states`], read on the
    /// window's own sidecar.
    pub(crate) async fn states(&self) -> Result<Vec<ProviderState>, BackendError> {
        let live = self.live().await?;
        sign_ins::states(&live.client, self.parts.timings.request).await
    }

    /// [`polywright_backend::Backend::upsert_mime_row`]: written in one
    /// settings session.
    pub(crate) async fn write_mime_row(
        &self,
        mime_type: &str,
        row: &MimeRow,
    ) -> Result<MimeRow, BackendError> {
        let session = self.admin().await?;
        let timeout = self.parts.timings.request;
        let written = catalog::upsert_mime_row(session.client(), mime_type, row, timeout).await;
        session.close().await;
        written
    }

    /// Keep `session` up while the user signs in to `provider` in their
    /// browser (the sign-in listens inside it), then close it and refresh
    /// the catalog on the window's sidecar, starting it if need be.
    fn await_sign_in(&self, session: AdminSession, live: Option<Arc<Live>>, provider: String) {
        let timings = self.parts.timings.clone();
        let sidecar = Arc::clone(&self.sidecar);
        let waiting = tokio::spawn(async move {
            let signed_in = catalog::wait_for_sign_in(
                session.client(),
                &provider,
                timings.sign_in_poll,
                timings.sign_in,
                timings.request,
            )
            .await;
            session.close().await;
            if !signed_in {
                return;
            }
            let live = match live {
                Some(live) => Ok(live),
                None => sidecar.ensure().await,
            };
            let refreshed = match live {
                Ok(live) => catalog::refresh(&live.client, &provider, timings.request).await,
                Err(status) => Err(BackendError::Unavailable(crate::preflight::describe(
                    &status,
                ))),
            };
            if let Err(error) = refreshed {
                tracing::warn!(%error, "signed in, but the model list was not refreshed");
            }
        });
        let mut sign_ins = self.sign_ins.lock().unwrap_or_else(PoisonError::into_inner);
        sign_ins.retain(|task| !task.is_finished());
        sign_ins.push(waiting);
    }

    /// Stop waiting for every sign-in, which closes their settings servers.
    pub(crate) fn forget_sign_ins(&self) {
        let sign_ins: Vec<_> = self
            .sign_ins
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain(..)
            .collect();
        for task in sign_ins {
            task.abort();
        }
    }

    /// Install the web tools for every agent, and store `brave_key` for
    /// `web_search` when one is given: nothing to do when the tools are
    /// already there as this Leviath ships them and there is no key.
    pub(crate) async fn web_tools(&self, brave_key: Option<&Secret>) -> Result<(), BackendError> {
        let live = self.live().await?;
        let timeout = self.parts.timings.request;
        let plan = catalog::plan_web_tools(&live.client, timeout).await?;
        if plan.is_empty() && brave_key.is_none() {
            return Ok(());
        }
        let session = self.admin().await?;
        let mut written = catalog::install_tools(session.client(), &plan, timeout).await;
        if let (Ok(()), Some(key)) = (&written, brave_key) {
            written = catalog::store_brave_key(session.client(), key, timeout).await;
        }
        session.close().await;
        written
    }
}

#[cfg(test)]
#[path = "capability_tests.rs"]
mod tests;
