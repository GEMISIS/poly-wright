//! The provider commands from Settings: storing or forgetting a key,
//! signing in or out, choosing the provider the Project Agent runs on, and
//! letting specialists use a provider.
//!
//! Each runs on its own task, starts only from the user's gesture, and ends
//! with one setup report, after reading Leviath's side again when it was
//! changed. The rules and the words are
//! [`polywright_core::provider_commands`]'s, shared with the launcher: only
//! providers the catalog shows are taken, a hidden one is never named, and
//! a key goes to Leviath's own store when Leviath is ready, to PolyWright's
//! own item otherwise or when Leviath refuses it. Whatever PolyWright adds
//! to Leviath's provider preference is recorded in
//! [`UserSettings::preferred_by_polywright`](polywright_core::settings::UserSettings::preferred_by_polywright),
//! so a later change moves only those entries.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use polywright_core::Secret;
use polywright_core::capability::ConnectOutcome;
use polywright_core::provider_commands::{
    self as commands, KEY_NOT_SHARED, KeyStored, ProviderOps, SIGN_IN_INTERRUPTED,
    SIGN_IN_NEEDS_LEVIATH, SIGN_IN_UNFINISHED,
};
use polywright_core::providers::LEGACY_PROVIDER;
use polywright_core::setup::{BackendStatus, PreferenceChange};
use polywright_core::worker::{Event, NoticeLevel, Subject};

use crate::service::Service;

/// The service as the shared provider rules see it.
struct WorkerOps<'a>(&'a Service);

impl ProviderOps for WorkerOps<'_> {
    fn leviath_ready(&self) -> bool {
        self.0.leviath_ready()
    }

    fn share_key(&self, provider: &str, key: &Secret) -> Result<PreferenceChange, String> {
        let shared = self
            .0
            .runtime
            .block_on(self.0.backend.share_key(provider.to_string(), key.clone()));
        shared.map_err(|error| error.to_string())
    }

    fn store_own(&self, provider: &str, key: &Secret) -> Result<(), String> {
        let stored = self.0.credentials.store_for(provider, key);
        stored.map(drop).map_err(|error| error.to_string())
    }
}

impl Service {
    /// The value `checked` holds, or its refusal said and `None`.
    fn or_refuse<T>(&self, checked: Result<T, String>) -> Option<T> {
        checked
            .map_err(|message| self.refuse(Subject::Settings, message))
            .ok()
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
        if let (true, Some(text)) = (filled, commands::filled_notice(change)) {
            self.emit(Event::Notice {
                level: NoticeLevel::Info,
                text,
            });
        }
    }

    /// StoreApiKey with `share`, from before the provider catalog: give the
    /// key PolyWright just kept to Leviath as the legacy provider's (the UI
    /// that sends it collects that provider's key), saying so when Leviath
    /// refuses. Deprecated with the command.
    pub(crate) fn share_legacy_key(&self, key: &Secret) {
        match WorkerOps(self).share_key(LEGACY_PROVIDER, key) {
            Ok(change) => self.took(&change, true),
            Err(error) => {
                tracing::warn!(%error, "Leviath did not take the key");
                self.refuse_with(
                    NoticeLevel::Warning,
                    Subject::Settings,
                    KEY_NOT_SHARED.to_string(),
                );
            }
        }
    }

    /// StoreProviderKey: check the key, then store it where Leviath keeps
    /// keys when Leviath is ready, and in PolyWright's own item when it is
    /// not or refuses it; have the next turn read it, and report.
    pub(crate) fn store_provider_key(self: &Arc<Self>, provider: String, key: Secret) {
        self.spawn(Box::new(move |service| {
            let Some((entry, key)) = service.or_refuse(commands::key_command(&provider, &key))
            else {
                return;
            };
            let stored = commands::store_key(&WorkerOps(service), &provider, &key);
            for error in stored.errors() {
                tracing::warn!(%error, "a key did not go where it was meant to");
            }
            if let KeyStored::InLeviath(change) = &stored {
                service.took(change, true);
            }
            if let Some(message) = stored.problem(entry) {
                let level = match stored {
                    KeyStored::Lost { .. } => NoticeLevel::Error,
                    KeyStored::InLeviath(_) | KeyStored::Own { .. } => NoticeLevel::Warning,
                };
                service.refuse_with(level, Subject::Settings, message);
            }
            service.reasoner.forget_credentials();
            service.reread_and_report();
        }));
    }

    /// ForgetKey: forget PolyWright's copy of `provider`'s key or sign-in,
    /// and Leviath's when it is ready; say when Leviath may still hold one.
    pub(crate) fn forget_provider(self: &Arc<Self>, provider: String) {
        self.spawn(Box::new(move |service| {
            let Some(entry) = service.or_refuse(commands::offered(&provider)) else {
                return;
            };
            if let Err(error) = service.credentials.forget(&provider) {
                tracing::warn!(%error, "a key could not be forgotten");
                let message = commands::key_not_forgotten(entry);
                return service.refuse_with(NoticeLevel::Error, Subject::Settings, message);
            }
            let kept = match service.leviath_ready() {
                true => service
                    .runtime
                    .block_on(service.backend.forget_key(provider.clone()))
                    .err()
                    .map(|error| error.to_string()),
                false => Some("Leviath is not ready".to_string()),
            };
            if let Some(error) = kept {
                tracing::info!(%error, "Leviath kept its copy of a key");
                let message = commands::leviath_keeps_key(entry);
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
            let Some(entry) = service.or_refuse(commands::sign_in_command(&provider)) else {
                return;
            };
            if !service.leviath_ready() {
                return service.refuse(Subject::Settings, SIGN_IN_NEEDS_LEVIATH.to_string());
            }
            let started = service
                .runtime
                .block_on(service.backend.connect(entry.connect_how(), None));
            match started {
                Err(error) => {
                    tracing::warn!(%error, "the sign-in did not start");
                    service.refuse(Subject::Settings, commands::sign_in_failed(entry));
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
    /// worth waiting for; say so when it never lands, or when a check could
    /// not finish.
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
                match landed {
                    Ok(true) => return,
                    Ok(false) => {}
                    Err(error) => {
                        tracing::error!(%error, "a check for a sign-in did not finish");
                        let message = SIGN_IN_INTERRUPTED.to_string();
                        return service.refuse(Subject::Settings, message);
                    }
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
        self.fill(provider);
        self.reasoner.forget_credentials();
        self.reread_and_report();
    }

    /// Fill an empty preference with `provider`; a preference Leviath will
    /// not fill is only logged.
    fn fill(&self, provider: &str) {
        match self
            .runtime
            .block_on(self.backend.fill_default(provider.to_string()))
        {
            Ok(change) => self.took(&change, true),
            Err(error) => tracing::warn!(%error, "the preference was not filled"),
        }
    }

    /// SignOut: forget `provider`'s sign-in in Leviath, and report.
    pub(crate) fn sign_out(self: &Arc<Self>, provider: String) {
        self.spawn(Box::new(move |service| {
            let Some(entry) = service.or_refuse(commands::offered(&provider)) else {
                return;
            };
            if !service.leviath_ready() {
                return service.refuse(Subject::Settings, SIGN_IN_NEEDS_LEVIATH.to_string());
            }
            if let Err(error) = service
                .runtime
                .block_on(service.backend.sign_out(provider.clone()))
            {
                tracing::warn!(%error, "the sign-out did not go through");
                service.refuse(Subject::Settings, commands::sign_out_failed(entry));
            }
            service.reasoner.forget_credentials();
            service.reread_and_report();
        }));
    }

    /// SetDefaultProvider: run the Project Agent on `provider` from now on,
    /// and, when Leviath is ready, fill an empty preference with it.
    pub(crate) fn set_default_provider(self: &Arc<Self>, provider: String) {
        self.spawn(Box::new(move |service| {
            if service.or_refuse(commands::offered(&provider)).is_none() {
                return;
            }
            let mut settings = service.user_settings();
            settings.default_provider = provider.clone();
            if !service.save_settings(&settings) {
                return service.report_setup();
            }
            service.reasoner.forget_credentials();
            if service.leviath_ready() {
                service.fill(&provider);
            }
            service.reread_and_report();
        }));
    }

    /// LetSpecialistsUse: the user confirmed adding `provider` to Leviath's
    /// provider preference (a one-way door that changes their Leviath
    /// setup): after every entry PolyWright did not add, with PolyWright's
    /// own best first.
    pub(crate) fn let_specialists_use(self: &Arc<Self>, provider: String) {
        self.spawn(Box::new(move |service| {
            if service.or_refuse(commands::offered(&provider)).is_none() {
                return;
            }
            service.prefer(&provider);
        }));
    }

    /// LetSpecialistsUseMeta, from before the provider catalog: let
    /// specialists use the legacy provider, which the UI that sends it asks
    /// about by name. Deprecated with the command.
    pub(crate) fn let_specialists_use_legacy(self: &Arc<Self>) {
        self.spawn(Box::new(|service| service.prefer(LEGACY_PROVIDER)));
    }

    /// Add `provider` to Leviath's provider preference, and report either
    /// way.
    fn prefer(&self, provider: &str) {
        let ours = self.user_settings().preferred_by_polywright;
        let preferred = self
            .runtime
            .block_on(self.backend.prefer_provider(provider.to_string(), ours));
        match preferred {
            Ok(change) => self.took(&change, false),
            Err(error) => {
                tracing::warn!(%error, "Leviath did not take the change");
                let message = commands::not_preferred(provider);
                self.refuse_with(NoticeLevel::Warning, Subject::Settings, message);
            }
        }
        self.reread_and_report();
    }
}
