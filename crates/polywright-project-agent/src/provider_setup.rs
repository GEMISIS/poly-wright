//! The provider commands from Settings: storing or forgetting a key,
//! signing in or out, choosing the provider the Project Agent runs on, and
//! letting specialists use a provider.
//!
//! Each runs on its own task, starts only from the user's gesture, and ends
//! with one setup report, after reading Leviath's side again when it was
//! changed. Only providers the catalog shows are taken; a hidden one is
//! never named in anything said back. A key goes to Leviath's own store
//! through [`Backend::share_key`](polywright_backend::Backend::share_key)
//! when Leviath is ready, and to PolyWright's own item otherwise. Whatever
//! PolyWright adds to Leviath's provider preference is recorded in
//! [`UserSettings::preferred_by_polywright`](polywright_core::settings::UserSettings::preferred_by_polywright),
//! so a later change moves only those entries.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use polywright_core::Secret;
use polywright_core::capability::{ConnectOutcome, ProviderAuth};
use polywright_core::provider_view;
use polywright_core::providers::{self, ProviderEntry};
use polywright_core::setup::{BackendStatus, PreferenceChange};
use polywright_core::worker::{Event, NoticeLevel, Subject};

use crate::capabilities::plain;
use crate::service::Service;

/// Why a provider command names a provider PolyWright does not offer.
pub(crate) const UNKNOWN_PROVIDER: &str =
    "PolyWright doesn't offer that provider. Choose one from Settings › Providers.";

/// Why a sign-in waits for Leviath.
pub(crate) const SIGN_IN_NEEDS_LEVIATH: &str =
    "Signing in goes through Leviath, which isn't ready yet. Check it in Settings, then try again.";

/// Why a sign-in came to nothing.
pub(crate) const SIGN_IN_UNFINISHED: &str =
    "The sign-in wasn't finished in the browser, so nothing changed. Try again when you're ready.";

impl Service {
    /// The shown provider `provider`, or a refusal when PolyWright does not
    /// offer it.
    fn offered(&self, provider: &str) -> Option<&'static ProviderEntry> {
        let entry = provider_view::offered(provider);
        if entry.is_none() {
            self.refuse(Subject::Settings, UNKNOWN_PROVIDER.to_string());
        }
        entry
    }

    /// Whether Leviath was ready at its last probe.
    fn leviath_ready(&self) -> bool {
        matches!(self.last_backend(), BackendStatus::Ready { .. })
    }

    /// Read Leviath's side again and report the setup.
    fn reread_and_report(&self) {
        self.read_leviath(&self.last_backend());
        self.report_setup();
    }

    /// Record what PolyWright put into Leviath's provider preference, and,
    /// when it `filled` an empty preference, tell the user which provider
    /// specialists will use.
    fn took(&self, change: &PreferenceChange, filled: bool) {
        let mut settings = self.user_settings();
        if settings.record_preferred(&change.added) {
            self.save_settings(&settings);
        }
        let named = change
            .added
            .iter()
            .find_map(|id| providers::display_name(id));
        if let (true, Some(name)) = (filled, named) {
            self.emit(Event::Notice {
                level: NoticeLevel::Info,
                text: format!(
                    "Specialists will use {name}, since nothing else was set up for them."
                ),
            });
        }
    }

    /// Give `key` to Leviath for specialists as `provider`'s, through the
    /// same passthrough a provider connected from a capability request
    /// takes. Whether Leviath took it; a refusal is said as a warning.
    pub(crate) fn share_key(&self, provider: &str, key: &Secret) -> bool {
        let shared = self
            .runtime
            .block_on(self.backend.share_key(provider.to_string(), key.clone()));
        match shared {
            Ok(change) => {
                self.took(&change, true);
                true
            }
            Err(error) => {
                let message = format!(
                    "Your key is saved for PolyWright, but Leviath didn't take it, so \
                     specialists can't use it yet: {error}"
                );
                self.refuse_with(NoticeLevel::Warning, Subject::Settings, message);
                false
            }
        }
    }

    /// StoreProviderKey: check the key, then store it where Leviath keeps
    /// keys when Leviath is ready (PolyWright's own item when it is not, or
    /// when Leviath refuses it), have the next turn read it, and report.
    pub(crate) fn store_provider_key(self: &Arc<Self>, provider: String, key: Secret) {
        self.spawn(Box::new(move |service| {
            let Some(entry) = service.offered(&provider) else {
                return;
            };
            if entry.auth != ProviderAuth::ApiKey {
                let message = format!("{} connects with a sign-in, not a key.", entry.name);
                return service.refuse(Subject::Settings, message);
            }
            let text = key.expose().trim();
            if let Some(problem) = providers::key_problem(text) {
                return service.refuse(Subject::Settings, problem.to_string());
            }
            let key = Secret::new(text.to_string());
            let shared = service.leviath_ready() && service.share_key(&provider, &key);
            if !shared && let Err(error) = service.credentials.store_for(&provider, &key) {
                let message = format!("Could not store the key for {}: {error}", entry.name);
                service.refuse_with(NoticeLevel::Error, Subject::Settings, message);
            }
            service.reasoner.forget_credentials();
            service.reread_and_report();
        }));
    }

    /// ForgetKey: forget PolyWright's copy of `provider`'s key or sign-in,
    /// and Leviath's when it is ready; when it is not, say that Leviath's
    /// copy is still there.
    pub(crate) fn forget_provider(self: &Arc<Self>, provider: String) {
        self.spawn(Box::new(move |service| {
            let Some(entry) = service.offered(&provider) else {
                return;
            };
            if let Err(error) = service.credentials.forget(&provider) {
                let message = format!("Could not forget the key for {}: {error}", entry.name);
                return service.refuse_with(NoticeLevel::Error, Subject::Settings, message);
            }
            if !service.leviath_ready() {
                let text = format!(
                    "PolyWright forgot its copy. Leviath isn't ready, so any key it holds for {} \
                     is still there; forget it again once Leviath is ready.",
                    entry.name
                );
                service.emit(Event::Notice {
                    level: NoticeLevel::Info,
                    text,
                });
            } else if let Err(error) = service
                .runtime
                .block_on(service.backend.forget_key(provider.clone()))
            {
                let message = format!(
                    "PolyWright forgot its copy, but Leviath still holds the key for {}: {}",
                    entry.name,
                    plain(&error)
                );
                service.refuse_with(NoticeLevel::Warning, Subject::Settings, message);
            }
            service.reasoner.forget_credentials();
            service.reread_and_report();
        }));
    }

    /// SignIn: start `provider`'s browser sign-in through Leviath, open its
    /// page, and watch for the grant.
    pub(crate) fn sign_in(self: &Arc<Self>, provider: String) {
        self.spawn(Box::new(move |service| {
            let Some(entry) = service.offered(&provider) else {
                return;
            };
            if entry.auth != ProviderAuth::SignIn {
                let message = format!("{} connects with a key, not a sign-in.", entry.name);
                return service.refuse(Subject::Settings, message);
            }
            if !service.leviath_ready() {
                return service.refuse(Subject::Settings, SIGN_IN_NEEDS_LEVIATH.to_string());
            }
            let started = service
                .runtime
                .block_on(service.backend.connect(entry.connect_how(), None));
            match started {
                Err(error) => {
                    let message = format!(
                        "Couldn't start signing in to {}: {}",
                        entry.account_name,
                        plain(&error)
                    );
                    service.refuse(Subject::Settings, message);
                }
                Ok(ConnectOutcome::Done) => service.signed_in(&provider),
                Ok(ConnectOutcome::OpenInBrowser { url }) => {
                    service.emit(Event::OpenInBrowser { url });
                    service.watch_provider_sign_in(provider);
                }
            }
        }));
    }

    /// Check for `provider`'s grant every so often, as long as a sign-in is
    /// worth waiting for; say so when it never lands.
    fn watch_provider_sign_in(self: &Arc<Self>, provider: String) {
        let service = Arc::clone(self);
        self.runtime.spawn(async move {
            let tries = service.sign_in_tries.load(Ordering::SeqCst);
            for _ in 0..tries {
                let every = service.sign_in_every_ms.load(Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(every)).await;
                let (checker, provider) = (Arc::clone(&service), provider.clone());
                let landed =
                    tokio::task::spawn_blocking(move || checker.grant_landed(&provider)).await;
                if landed.unwrap_or(true) {
                    return;
                }
            }
            service.refuse(Subject::Settings, SIGN_IN_UNFINISHED.to_string());
        });
    }

    /// Whether `provider`'s grant is in; when it is, finish signing in.
    fn grant_landed(&self, provider: &str) -> bool {
        let states = self.runtime.block_on(self.backend.provider_states());
        let landed = states
            .unwrap_or_default()
            .iter()
            .any(|state| state.provider == provider && state.signed_in);
        if landed {
            self.signed_in(provider);
        }
        landed
    }

    /// `provider`'s grant is in: fill an empty preference with it, have the
    /// next turn read it, and report.
    fn signed_in(&self, provider: &str) {
        match self
            .runtime
            .block_on(self.backend.fill_default(provider.to_string()))
        {
            Ok(change) => self.took(&change, true),
            Err(error) => tracing::warn!(%error, "signed in, but the preference was not filled"),
        }
        self.reasoner.forget_credentials();
        self.reread_and_report();
    }

    /// SignOut: forget `provider`'s sign-in in Leviath, and report.
    pub(crate) fn sign_out(self: &Arc<Self>, provider: String) {
        self.spawn(Box::new(move |service| {
            let Some(entry) = service.offered(&provider) else {
                return;
            };
            if !service.leviath_ready() {
                return service.refuse(Subject::Settings, SIGN_IN_NEEDS_LEVIATH.to_string());
            }
            if let Err(error) = service
                .runtime
                .block_on(service.backend.sign_out(provider.clone()))
            {
                let message = format!(
                    "Couldn't sign out of {}: {}",
                    entry.account_name,
                    plain(&error)
                );
                service.refuse(Subject::Settings, message);
            }
            service.reasoner.forget_credentials();
            service.reread_and_report();
        }));
    }

    /// SetDefaultProvider: run the Project Agent on `provider` from now on,
    /// and, when Leviath is ready, fill an empty preference.
    pub(crate) fn set_default_provider(self: &Arc<Self>, provider: String) {
        self.spawn(Box::new(move |service| {
            if service.offered(&provider).is_none() {
                return;
            }
            let mut settings = service.user_settings();
            settings.default_provider = provider.clone();
            if !service.save_settings(&settings) {
                return service.report_setup();
            }
            service.reasoner.forget_credentials();
            if service.leviath_ready() {
                match service
                    .runtime
                    .block_on(service.backend.fill_default(provider))
                {
                    Ok(change) => service.took(&change, true),
                    Err(error) => tracing::warn!(%error, "the preference was not filled"),
                }
            }
            service.reread_and_report();
        }));
    }

    /// LetSpecialistsUse: the user confirmed adding `provider` to Leviath's
    /// provider preference (a one-way door that changes their Leviath
    /// setup): after every entry PolyWright did not add, with PolyWright's
    /// own best first. Reports the setup afterwards either way.
    pub(crate) fn let_specialists_use(self: &Arc<Self>, provider: String) {
        self.spawn(Box::new(move |service| {
            let Some(entry) = service.offered(&provider) else {
                return;
            };
            let ours = service.user_settings().preferred_by_polywright;
            let preferred = service
                .runtime
                .block_on(service.backend.prefer_provider(provider, ours));
            match preferred {
                Ok(change) => service.took(&change, false),
                Err(error) => {
                    let message = format!(
                        "Leviath didn't take the change, so specialists still can't use {}: {}",
                        entry.name,
                        plain(&error)
                    );
                    service.refuse_with(NoticeLevel::Warning, Subject::Settings, message);
                }
            }
            service.reread_and_report();
        }));
    }

    /// LetSpecialistsUseMeta, from before the provider catalog: let
    /// specialists use the default provider.
    pub(crate) fn let_specialists_use_default(self: &Arc<Self>) {
        let provider = self.user_settings().default_provider;
        self.let_specialists_use(provider);
    }
}
