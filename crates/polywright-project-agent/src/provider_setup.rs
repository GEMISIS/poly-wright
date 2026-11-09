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
//! a key goes to Leviath's own store when Leviath is ready, to PolyWright's
//! own item otherwise or when Leviath refuses it. Whatever PolyWright adds
//! to Leviath's provider preference is recorded in
//! [`UserSettings::preferred_by_polywright`](polywright_core::settings::UserSettings::preferred_by_polywright),
//! so a later change moves only those entries.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use polywright_core::capability::ConnectOutcome;
use polywright_core::provider_commands::{
    self as commands, KeyStored, ProviderOps, SIGN_IN_INTERRUPTED, SIGN_IN_NEEDS_LEVIATH,
    SIGN_IN_UNFINISHED,
};
use polywright_core::setup::{BackendStatus, PreferenceChange};
use polywright_core::worker::{Event, NoticeLevel, Subject};
use polywright_core::{Secret, contain};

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

    /// StoreProviderKey: check the key, then store it where Leviath keeps
    /// keys when Leviath is ready, and in PolyWright's own item when it is
    /// not or refuses it; have the next turn read it, and report.
    pub(crate) fn store_provider_key(self: &Arc<Self>, provider: String, key: Secret) {
        self.spawn_provider(
            provider,
            Box::new(move |service, provider| {
                let (entry, key) = match commands::key_command(provider, &key) {
                    Ok(checked) => checked,
                    Err(message) => return Ended::Refused(None, message),
                };
                let stored = commands::store_key(&WorkerOps(service), provider, &key);
                for error in stored.errors() {
                    tracing::warn!(%error, "a key did not go where it was meant to");
                }
                if let KeyStored::InLeviath(change) = &stored {
                    service.took(change, true);
                }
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
    /// and Leviath's when it is ready; say when Leviath may still hold one.
    pub(crate) fn forget_provider(self: &Arc<Self>, provider: String) {
        self.spawn_provider(
            provider,
            Box::new(|service, provider| {
                let entry = match commands::offered(provider) {
                    Ok(entry) => entry,
                    Err(message) => return Ended::Refused(None, message),
                };
                if let Err(error) = service.credentials.forget(provider) {
                    tracing::warn!(%error, "a key could not be forgotten");
                    let message = commands::key_not_forgotten(entry);
                    return Ended::Refused(Some(NoticeLevel::Error), message);
                }
                let kept = match service.leviath_ready() {
                    true => service
                        .runtime
                        .block_on(service.backend.forget_key(provider.to_string()))
                        .err()
                        .map(|error| error.to_string()),
                    false => Some("Leviath is not ready".to_string()),
                };
                if let Some(error) = &kept {
                    tracing::info!(%error, "Leviath kept its copy of a key");
                }
                service.reasoner.forget_credentials();
                service.reread_and_report();
                Ended::Done(kept.map(|_| commands::leviath_keeps_key(entry)))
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
                if !service.leviath_ready() {
                    return Ended::Refused(None, SIGN_IN_NEEDS_LEVIATH.to_string());
                }
                let started = service
                    .runtime
                    .block_on(service.backend.connect(entry.connect_how(), None));
                match started {
                    Err(error) => {
                        tracing::warn!(%error, "the sign-in did not start");
                        Ended::Refused(None, commands::sign_in_failed(entry))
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
        self.spawn_provider(
            provider,
            Box::new(|service, provider| {
                let entry = match commands::offered(provider) {
                    Ok(entry) => entry,
                    Err(message) => return Ended::Refused(None, message),
                };
                if !service.leviath_ready() {
                    return Ended::Refused(None, SIGN_IN_NEEDS_LEVIATH.to_string());
                }
                let signed_out = service
                    .runtime
                    .block_on(service.backend.sign_out(provider.to_string()));
                service.reasoner.forget_credentials();
                service.reread_and_report();
                match signed_out {
                    Ok(()) => Ended::Done(None),
                    Err(error) => {
                        tracing::warn!(%error, "the sign-out did not go through");
                        Ended::Refused(None, commands::sign_out_failed(entry))
                    }
                }
            }),
        );
    }

    /// SetDefaultProvider: run the Project Agent on `provider` from now on,
    /// and, when Leviath is ready, fill an empty preference with it.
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
                if service.leviath_ready() {
                    service.fill(provider);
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
                Ended::Done(None)
            }
            Err(error) => {
                tracing::warn!(%error, "Leviath did not take the change");
                let message = commands::not_preferred(provider);
                Ended::Refused(Some(NoticeLevel::Warning), message)
            }
        };
        self.reread_and_report();
        ended
    }
}
