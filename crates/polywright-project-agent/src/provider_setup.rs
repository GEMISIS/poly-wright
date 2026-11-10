//! The provider commands from Settings: storing or forgetting a key,
//! signing in or out, choosing the provider the Project Agent runs on, and
//! letting specialists use a provider.
//!
//! Each runs on its own task, starts only from the user's gesture, and ends
//! with exactly one of two answers about its provider: a refusal about
//! [`Subject::Provider`] when nothing changed, or [`Event::ProviderDone`]
//! after the setup report that shows what changed, read again from Leviath
//! when it was changed. A bug in a command ends it with a refusal too, so
//! the provider's row never waits forever. The rules and the words are
//! [`polywright_core::provider_commands`]'s, shared with the launcher: only
//! providers the catalog shows are taken, a hidden one is never named, and
//! a key goes to Leviath's own store when Leviath can serve (ready, or
//! only short of a provider, as a fresh Leviath is), to PolyWright's own
//! item otherwise or when Leviath refuses it. A key that only PolyWright's
//! own item keeps is offered to Leviath on the user's next provider command
//! or Check again, and once Leviath took a key Leviath is checked again, so
//! it reads ready without a restart; after a key or sign-in is taken away it
//! is checked again too, so one left without a provider reads so. A Leviath
//! too old for a change ([`BackendError::Outdated`]) is a setup item until
//! it is checked again, and the command says how to update it. Whatever
//! PolyWright adds
//! to Leviath's provider preference is recorded in
//! [`UserSettings::preferred_by_polywright`](polywright_core::settings::UserSettings::preferred_by_polywright),
//! so a later change moves only those entries.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use polywright_backend::BackendError;
use polywright_core::capability::ConnectOutcome;
use polywright_core::provider_commands::{
    self as commands, KeyStored, LeviathError, ProviderOps, SIGN_IN_INTERRUPTED,
    SIGN_IN_NEEDS_LEVIATH, SIGN_IN_UNFINISHED,
};
use polywright_core::provider_view;
use polywright_core::setup::{BackendStatus, PreferenceChange, Withdrawal};
use polywright_core::worker::{Event, NoticeLevel, Subject};
use polywright_core::{Secret, contain};

use crate::service::Service;

/// The service as the shared provider rules see it.
struct WorkerOps<'a>(&'a Service);

impl ProviderOps for WorkerOps<'_> {
    fn leviath_can_serve(&self) -> bool {
        self.0.leviath_can_serve()
    }

    fn own_only_key(&self, provider: &str) -> Option<Secret> {
        polywright_backend::own_only_key(self.0.credentials.as_ref(), provider)
    }

    fn share_key(&self, provider: &str, key: &Secret) -> Result<PreferenceChange, LeviathError> {
        let shared = self
            .0
            .runtime
            .block_on(self.0.backend.share_key(provider.to_string(), key.clone()));
        shared.map_err(LeviathError::from)
    }

    fn store_own(&self, provider: &str, key: &Secret) -> Result<(), String> {
        let stored = self.0.credentials.store_for(provider, key);
        stored.map(drop).map_err(|error| error.to_string())
    }

    fn took(&self, change: &PreferenceChange) {
        self.0.took(change, true);
    }

    fn by_polywright(&self) -> Vec<String> {
        self.0.user_settings().preferred_by_polywright
    }

    fn prefer(
        &self,
        provider: &str,
        by_polywright: &[String],
    ) -> Result<PreferenceChange, LeviathError> {
        let (provider, ours) = (provider.to_string(), by_polywright.to_vec());
        let preferred = self
            .0
            .runtime
            .block_on(self.0.backend.prefer_provider(provider, ours));
        preferred.map_err(LeviathError::from)
    }

    fn default_filled(&self) -> bool {
        self.0.user_settings().default_filled_by_polywright
    }

    fn withdraw(&self, provider: &str, default_filled: bool) -> Result<Withdrawal, LeviathError> {
        let withdrawn = self.0.runtime.block_on(
            self.0
                .backend
                .withdraw_provider(provider.to_string(), default_filled),
        );
        withdrawn.map_err(LeviathError::from)
    }

    fn default_cleared(&self) {
        let what = "that it cleared the default provider it had filled";
        self.0.record_in_settings(what, &mut |settings| {
            settings.drop_default_filled();
        });
    }

    fn dropped(&self, provider: &str) {
        let what = "a provider it took out of Leviath's preference";
        self.0.record_in_settings(what, &mut |settings| {
            settings.drop_preferred(provider);
        });
    }

    fn remember(&self, status: BackendStatus) {
        *self
            .0
            .backend_status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = status;
    }

    fn recheck(&self) {
        self.0.probe_backend();
    }
}

/// How a provider command ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Ended {
    /// Nothing changed, for this reason, said in a notice at the level
    /// given too.
    Refused(Option<NoticeLevel>, String),
    /// The change took, after its report, with what the user should know
    /// about it.
    Done(Option<String>),
    /// A sign-in waits on the browser; its watcher ends it.
    Waiting,
}

/// A provider command's job: the provider's id in, how it ended out.
type ProviderJob = Box<dyn FnOnce(&Arc<Service>, &str) -> Ended + Send>;

impl Service {
    /// Run `job`, a command about `provider`, on its own task, and give its
    /// ending: a bug in it is contained and ends it with a refusal.
    fn spawn_provider(self: &Arc<Self>, provider: String, job: ProviderJob) {
        self.spawn(Box::new(move |service| {
            let ended = contain::catch(|| job(service, &provider)).unwrap_or_else(|panic| {
                tracing::error!(%panic, "a bug in a provider command was contained");
                let message = contain::bug("changing a provider", &panic);
                Ended::Refused(Some(NoticeLevel::Error), message)
            });
            service.end(&provider, ended);
        }));
    }

    /// Say how a command about `provider` ended.
    pub(crate) fn end(&self, provider: &str, ended: Ended) {
        let subject = Subject::Provider(provider.to_string());
        match ended {
            Ended::Refused(Some(level), message) => self.refuse_with(level, subject, message),
            Ended::Refused(None, message) => self.refuse(subject, message),
            Ended::Done(note) => {
                if let Some(text) = &note {
                    self.emit(Event::Notice {
                        level: NoticeLevel::Warning,
                        text: text.clone(),
                    });
                }
                self.emit(Event::ProviderDone {
                    provider: provider.to_string(),
                    note,
                });
            }
            Ended::Waiting => {}
        }
    }

    /// Whether Leviath could start a settings server at its last probe:
    /// ready, or only short of a provider.
    fn leviath_can_serve(&self) -> bool {
        self.last_backend().serves()
    }

    /// Give Leviath every key only PolyWright's own item keeps, when it can
    /// serve ([`commands::offer_own_keys`]). Whether it took any. Called only
    /// from the user's gesture.
    pub(crate) fn offer_own_keys(&self) -> bool {
        commands::offer_own_keys(&WorkerOps(self), None)
    }

    /// What to tell the user when Leviath refused a change with `error`:
    /// how to update it when it is too old (remembered as a setup item),
    /// otherwise `otherwise`.
    fn refusal_text(&self, error: BackendError, otherwise: String) -> String {
        commands::refusal_text(&WorkerOps(self), &LeviathError::from(error), otherwise)
    }

    /// After a key or sign-in was taken away from Leviath: check it again,
    /// read its side, and take a Leviath left with no provider to run
    /// specialists on as short of one, so none is dispatched into a
    /// failure; then report.
    fn recheck_after_removal(&self) {
        let status = self.probe_backend();
        self.read_leviath(&status);
        let view = self
            .leviath
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        WorkerOps(self).remember(provider_view::after_removal(self.last_backend(), &view));
        self.report_setup();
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
        if settings.record_change(change) {
            self.save_settings(&settings);
        }
        if let (true, Some(text)) = (filled, commands::filled_notice(change)) {
            self.emit(Event::Notice {
                level: NoticeLevel::Info,
                text,
            });
        }
    }

    /// StoreProviderKey: check the key, check Leviath when it was never
    /// checked (`polywright key`), then store it by
    /// [`commands::store_new_key`]: other providers' keys only PolyWright
    /// keeps go to Leviath first (never this provider's old one), then the
    /// new key, to Leviath when it can serve and to PolyWright's own item
    /// otherwise or when Leviath refuses it, with one check of Leviath at
    /// the end; have the next turn read it, and report.
    pub(crate) fn store_provider_key(self: &Arc<Self>, provider: String, key: Secret) {
        self.spawn_provider(
            provider,
            Box::new(move |service, provider| {
                let (entry, key) = match commands::key_command(provider, &key) {
                    Ok(checked) => checked,
                    Err(message) => return Ended::Refused(None, message),
                };
                if service.last_backend() == BackendStatus::Unknown {
                    service.probe_backend();
                }
                let stored = commands::store_new_key(&WorkerOps(service), provider, &key);
                let problem = stored.problem(entry);
                if let (KeyStored::Lost { .. }, Some(message)) = (&stored, &problem) {
                    return Ended::Refused(Some(NoticeLevel::Error), message.clone());
                }
                service.reasoner.forget_credentials();
                service.reread_and_report();
                Ended::Done(problem)
            }),
        );
    }

    /// ForgetKey: forget PolyWright's copy of `provider`'s key or sign-in,
    /// and Leviath's when it can serve, checking Leviath first when it was
    /// never checked (`polywright key --forget`); say when Leviath may
    /// still hold one.
    pub(crate) fn forget_provider(self: &Arc<Self>, provider: String) {
        self.spawn_provider(
            provider,
            Box::new(|service, provider| {
                let entry = match commands::offered(provider) {
                    Ok(entry) => entry,
                    Err(message) => return Ended::Refused(None, message),
                };
                if service.last_backend() == BackendStatus::Unknown {
                    service.probe_backend();
                }
                if let Err(error) = service.credentials.forget(provider) {
                    tracing::warn!(%error, "a key could not be forgotten");
                    let message = commands::key_not_forgotten(entry);
                    return Ended::Refused(Some(NoticeLevel::Error), message);
                }
                let note = match service.leviath_can_serve() {
                    true => {
                        let forgotten = service
                            .runtime
                            .block_on(service.backend.forget_key(provider.to_string()));
                        // Decided from what Leviath holds now, not from
                        // the answer: a key it removed before a refresh
                        // failed is gone.
                        commands::withdraw(&WorkerOps(service), provider);
                        forgotten.err().map(|error| {
                            tracing::info!(%error, "Leviath kept its copy of a key");
                            service.refusal_text(error, commands::leviath_keeps_key(entry))
                        })
                    }
                    false => {
                        tracing::info!(
                            "Leviath cannot start a settings server, so it kept its key"
                        );
                        Some(commands::leviath_keeps_key(entry))
                    }
                };
                service.reasoner.forget_credentials();
                match service.leviath_can_serve() {
                    true => service.recheck_after_removal(),
                    false => service.reread_and_report(),
                }
                Ended::Done(note)
            }),
        );
    }

    /// SignIn: start `provider`'s browser sign-in through Leviath, open its
    /// page, and watch for the grant.
    pub(crate) fn sign_in(self: &Arc<Self>, provider: String) {
        self.spawn_provider(
            provider,
            Box::new(|service, provider| {
                let entry = match commands::sign_in_command(provider) {
                    Ok(entry) => entry,
                    Err(message) => return Ended::Refused(None, message),
                };
                if !service.leviath_can_serve() {
                    return Ended::Refused(None, SIGN_IN_NEEDS_LEVIATH.to_string());
                }
                commands::offer_and_recheck(&WorkerOps(service), None);
                let started = service
                    .runtime
                    .block_on(service.backend.connect(entry.connect_how(), None));
                match started {
                    Err(error) => {
                        tracing::warn!(%error, "the sign-in did not start");
                        let message = service.refusal_text(error, commands::sign_in_failed(entry));
                        service.report_setup();
                        Ended::Refused(None, message)
                    }
                    Ok(ConnectOutcome::Done) => {
                        service.signed_in(provider);
                        Ended::Done(None)
                    }
                    Ok(ConnectOutcome::OpenInBrowser { url }) => {
                        service.emit(Event::OpenInBrowser { url });
                        service.watch_provider_sign_in(provider.to_string());
                        Ended::Waiting
                    }
                }
            }),
        );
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
                let (checker, asked) = (Arc::clone(&service), provider.clone());
                let landed =
                    tokio::task::spawn_blocking(move || checker.grant_landed(&asked)).await;
                match landed {
                    Ok(true) => return service.end(&provider, Ended::Done(None)),
                    Ok(false) => {}
                    Err(error) => {
                        tracing::error!(%error, "a check for a sign-in did not finish");
                        let message = SIGN_IN_INTERRUPTED.to_string();
                        return service.end(&provider, Ended::Refused(None, message));
                    }
                }
            }
            let message = SIGN_IN_UNFINISHED.to_string();
            service.end(&provider, Ended::Refused(None, message));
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

    /// `provider`'s grant is in: fill an empty preference with it, check
    /// Leviath again, have the next turn read it, and report.
    fn signed_in(&self, provider: &str) {
        self.fill(provider);
        self.probe_backend();
        self.reasoner.forget_credentials();
        self.reread_and_report();
    }

    /// Fill an empty preference with `provider`; a preference Leviath will
    /// not fill is only logged. Whether it was filled.
    fn fill(&self, provider: &str) -> bool {
        match self
            .runtime
            .block_on(self.backend.fill_default(provider.to_string()))
        {
            Ok(change) => {
                commands::settle(&WorkerOps(self), provider, change);
                true
            }
            Err(error) => {
                tracing::warn!(%error, "the preference was not filled");
                commands::note_refusal(&WorkerOps(self), &LeviathError::from(error));
                false
            }
        }
    }

    /// SignOut: forget `provider`'s sign-in in Leviath, and report.
    pub(crate) fn sign_out(self: &Arc<Self>, provider: String) {
        self.spawn_provider(
            provider,
            Box::new(|service, provider| {
                let entry = match commands::offered(provider) {
                    Ok(entry) => entry,
                    Err(message) => return Ended::Refused(None, message),
                };
                if !service.leviath_can_serve() {
                    return Ended::Refused(None, SIGN_IN_NEEDS_LEVIATH.to_string());
                }
                let signed_out = service
                    .runtime
                    .block_on(service.backend.sign_out(provider.to_string()));
                service.reasoner.forget_credentials();
                commands::withdraw(&WorkerOps(service), provider);
                match signed_out {
                    Ok(()) => {
                        service.recheck_after_removal();
                        Ended::Done(None)
                    }
                    Err(error) => {
                        tracing::warn!(%error, "the sign-out did not go through");
                        let message = service.refusal_text(error, commands::sign_out_failed(entry));
                        service.reread_and_report();
                        Ended::Refused(None, message)
                    }
                }
            }),
        );
    }

    /// SetDefaultProvider: run the Project Agent on `provider` from now on,
    /// and, when Leviath can serve, give it the keys only PolyWright keeps
    /// and fill an empty preference with `provider`, checking it again when
    /// either took.
    pub(crate) fn set_default_provider(self: &Arc<Self>, provider: String) {
        self.spawn_provider(
            provider,
            Box::new(|service, provider| {
                if let Err(message) = commands::offered(provider) {
                    return Ended::Refused(None, message);
                }
                let mut settings = service.user_settings();
                settings.default_provider = provider.to_string();
                if let Err(error) = service.settings.save(&settings) {
                    let message = format!("Could not save your settings: {error}");
                    service.report_setup();
                    return Ended::Refused(Some(NoticeLevel::Error), message);
                }
                service.reasoner.forget_credentials();
                if service.leviath_can_serve() {
                    let offered = service.offer_own_keys();
                    if service.fill(provider) || offered {
                        service.probe_backend();
                    }
                }
                service.reread_and_report();
                Ended::Done(None)
            }),
        );
    }

    /// LetSpecialistsUse: the user confirmed adding `provider` to Leviath's
    /// provider preference (a one-way door that changes their Leviath
    /// setup): after every entry PolyWright did not add, with PolyWright's
    /// own best first.
    pub(crate) fn let_specialists_use(self: &Arc<Self>, provider: String) {
        self.spawn_provider(
            provider,
            Box::new(|service, provider| {
                if let Err(message) = commands::offered(provider) {
                    return Ended::Refused(None, message);
                }
                commands::offer_and_recheck(&WorkerOps(service), None);
                service.prefer(provider)
            }),
        );
    }

    /// Add `provider` to Leviath's provider preference, report either way,
    /// and say how it ended.
    fn prefer(&self, provider: &str) -> Ended {
        let ours = self.user_settings().preferred_by_polywright;
        let preferred = self
            .runtime
            .block_on(self.backend.prefer_provider(provider.to_string(), ours));
        let ended = match preferred {
            Ok(change) => {
                self.took(&change, false);
                self.probe_backend();
                Ended::Done(None)
            }
            Err(error) => {
                tracing::warn!(%error, "Leviath did not take the change");
                let message = self.refusal_text(error, commands::not_preferred(provider));
                Ended::Refused(Some(NoticeLevel::Warning), message)
            }
        };
        self.reread_and_report();
        ended
    }
}
