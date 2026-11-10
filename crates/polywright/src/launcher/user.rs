//! What the user sets up once, beyond any one project: the providers and
//! their keys or sign-ins, the task runner, the default autonomy level,
//! whether agents run commands without asking, and whether first-run setup
//! is done.
//!
//! These are the launcher's because they are needed before a project
//! opens: first-run setup and the start-up check run on the start page.
//! Keys are stored and looked up through the same [`CredentialProvider`] a
//! project's service uses, and the task runner is checked by the same
//! preflight its backend runs, through [`TaskRunnerCheck`]. Everything that
//! reaches Leviath's own settings (giving it a key, signing in or out,
//! reading and changing its provider preference) goes through
//! [`ProviderSettings`]. Every command answers with the whole
//! [`UserSetup`], built by [`provider_view::reports`] exactly as a
//! project's report is, so a hidden provider is never named; a key travels
//! only as a [`Secret`] and never reaches the log.

use polywright_core::decision::AutonomyLevel;
use polywright_core::provider_commands::{self as commands, KeyStored, LeviathError, ProviderOps};
use polywright_core::provider_view::{self, LeviathView};
use polywright_core::settings::UserSettings;
use polywright_core::setup::{BackendStatus, PreferenceChange, Withdrawal};
use polywright_core::{LauncherEvent, LauncherSubject, Secret, UserSetup};

use super::{Launcher, refused};

/// Checks whether the task runner is installed and ready, without starting
/// anything. A seam: the binary passes Leviath's own preflight, and tests a
/// scripted answer. It runs programs, so the launcher calls it off its
/// command loop.
pub type TaskRunnerCheck = dyn Fn() -> BackendStatus + Send + Sync;

/// What the launcher asks of Leviath's own settings about providers. A
/// seam: the binary passes Leviath's settings servers (each call starts a
/// short-lived `lev serve`), and tests a scripted Leviath. Every method runs
/// programs, so the launcher calls them off its command loop; each error is
/// for the log, never the window, except a Leviath too old for the change
/// ([`LeviathError::Outdated`]), whose remedy the window shows.
pub trait ProviderSettings: Send + Sync {
    /// Every provider Leviath knows, its preference, and each sign-in's
    /// state, without changing anything.
    fn read(&self) -> Result<LeviathView, String>;
    /// Give Leviath `key` for `provider`, filling an empty preference.
    fn share_key(&self, provider: &str, key: &Secret) -> Result<PreferenceChange, LeviathError>;
    /// Fill an empty preference with `provider`, when it is the only kind
    /// of provider set up.
    fn fill_default(&self, provider: &str) -> Result<PreferenceChange, LeviathError>;
    /// Add `provider` to the preference after every entry PolyWright did
    /// not add; `by_polywright` is what it added before.
    fn prefer(
        &self,
        provider: &str,
        by_polywright: &[String],
    ) -> Result<PreferenceChange, LeviathError>;
    /// Sign in to `provider` in the browser: hand its page to `open` as
    /// soon as there is one, and, once the grant is in, fill an empty
    /// preference with it in the same settings session.
    fn sign_in(
        &self,
        provider: &str,
        open: &dyn Fn(String),
    ) -> Result<PreferenceChange, LeviathError>;
    /// Take `provider` out of the preference when Leviath can no longer
    /// use it; when it was the default and PolyWright filled it
    /// (`default_filled`), the default moves to the best provider left, or
    /// is cleared when none is. What it came to.
    fn withdraw(&self, provider: &str, default_filled: bool) -> Result<Withdrawal, LeviathError>;
    /// Forget `provider`'s sign-in.
    fn sign_out(&self, provider: &str) -> Result<(), LeviathError>;
    /// Take `provider`'s key out of Leviath's settings.
    fn forget_key(&self, provider: &str) -> Result<(), LeviathError>;
}

pub use polywright_core::providers::{MIN_KEY_CHARS, key_problem};

/// Why a user setting could not be saved.
pub const NOT_SAVED: &str = "Couldn’t save that — your settings file couldn’t be written.";

/// Why a user setting could not be changed at all.
pub const NOT_READ: &str = "Couldn’t save that — your saved settings couldn’t be read.";

/// `checked`'s value, or its refusal about `provider`.
fn or_refuse<T>(checked: Result<T, String>, provider: &str) -> Result<T, Vec<LauncherEvent>> {
    checked.map_err(|message| vec![refused(about(provider), message)])
}

/// What a refusal of a command about `provider` is about.
fn about(provider: &str) -> LauncherSubject {
    LauncherSubject::Provider(provider.to_string())
}

/// The launcher as the shared provider rules see it.
struct LauncherOps<'a>(&'a Launcher);

impl ProviderOps for LauncherOps<'_> {
    fn leviath_can_serve(&self) -> bool {
        self.0.runner_serves()
    }

    fn own_only_key(&self, provider: &str) -> Option<Secret> {
        polywright_backend::own_only_key(self.0.parts.credentials.as_ref(), provider)
    }

    fn share_key(&self, provider: &str, key: &Secret) -> Result<PreferenceChange, LeviathError> {
        self.0.parts.providers.share_key(provider, key)
    }

    fn store_own(&self, provider: &str, key: &Secret) -> Result<(), String> {
        let stored = self.0.parts.credentials.store_for(provider, key);
        stored.map(drop).map_err(|error| error.to_string())
    }

    fn took(&self, change: &PreferenceChange) {
        self.0.took(change);
    }

    fn by_polywright(&self) -> Vec<String> {
        self.0.settings_or_default().preferred_by_polywright
    }

    fn prefer(
        &self,
        provider: &str,
        by_polywright: &[String],
    ) -> Result<PreferenceChange, LeviathError> {
        self.0.parts.providers.prefer(provider, by_polywright)
    }

    fn default_filled(&self) -> bool {
        self.0.settings_or_default().default_filled_by_polywright
    }

    fn withdraw(&self, provider: &str, default_filled: bool) -> Result<Withdrawal, LeviathError> {
        self.0.parts.providers.withdraw(provider, default_filled)
    }

    fn default_cleared(&self) {
        self.0
            .record(&mut |settings| settings.drop_default_filled());
    }

    fn dropped(&self, provider: &str) {
        self.0
            .record(&mut |settings| settings.drop_preferred(provider));
    }

    fn remember(&self, status: BackendStatus) {
        self.0.remember(status);
    }

    fn recheck(&self) {
        self.0.recheck();
    }
}

impl Launcher {
    /// Everything the user has set up, with the task runner as it stood at
    /// its last check.
    pub(super) fn user_setup(&self) -> LauncherEvent {
        LauncherEvent::UserSetup(self.setup())
    }

    /// The task runner's status at its last check.
    fn runner(&self) -> BackendStatus {
        self.task_runner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// What [`Launcher::user_setup`] reports.
    fn setup(&self) -> UserSetup {
        let settings = self.settings_or_default();
        let view = self
            .leviath
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let credentials = &self.parts.credentials;
        let found = |provider: &str| credentials.provider_status(provider);
        let reports = provider_view::reports(&found, &settings.default_provider, &view);
        UserSetup {
            task_runner: provider_view::leviath_status(self.runner(), &reports),
            autonomy: settings.autonomy,
            run_without_asking: settings.run_without_asking,
            onboarding: settings.onboarding,
            connected: reports.connected.is_some(),
            providers: reports.providers,
            default_provider: settings.default_provider,
            specialists: reports.specialists,
        }
    }

    /// Check the task runner, and, unless it is not installed, read what
    /// Leviath says about providers; remember both, and report.
    pub(super) fn check_task_runner(&self) -> Vec<LauncherEvent> {
        self.recheck();
        self.reread();
        vec![self.user_setup()]
    }

    /// The user's own Check again: check the task runner, give a Leviath
    /// that can serve every key only PolyWright's own item keeps, checking
    /// it again when it took one, and report.
    pub(super) fn check_again(&self) -> Vec<LauncherEvent> {
        self.recheck();
        commands::offer_and_recheck(&LauncherOps(self), None);
        self.reread();
        vec![self.user_setup()]
    }

    /// Check the task runner, and remember what it said.
    fn recheck(&self) {
        self.remember((self.parts.task_runner)());
    }

    /// Remember `status` as the task runner's.
    fn remember(&self, status: BackendStatus) {
        *self
            .task_runner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = status;
    }

    /// What to tell the user when Leviath refused a change with `error`:
    /// how to update it when it is too old (remembered as a setup item),
    /// otherwise `otherwise`.
    fn refusal_text(&self, error: &LeviathError, otherwise: String) -> String {
        commands::refusal_text(&LauncherOps(self), error, otherwise)
    }

    /// Read what Leviath says about providers again, unless the task
    /// runner is not installed, and remember it.
    fn reread(&self) {
        let view = match self.runner() {
            BackendStatus::NotInstalled { .. } => LeviathView::default(),
            _ => self.parts.providers.read().unwrap_or_else(|error| {
                tracing::info!(%error, "Leviath's providers were not read");
                LeviathView::default()
            }),
        };
        *self
            .leviath
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = view;
    }

    /// Whether the task runner could start a settings server at its last
    /// check: ready, or only short of a provider.
    fn runner_serves(&self) -> bool {
        self.runner().serves()
    }

    /// Record what PolyWright put into Leviath's provider preference.
    fn took(&self, change: &PreferenceChange) {
        self.record(&mut |settings| settings.record_change(change));
    }

    /// Save the settings as `change` leaves them, when it says they
    /// changed: what PolyWright put into or took out of Leviath's provider
    /// preference.
    fn record(&self, change: &mut dyn FnMut(&mut UserSettings) -> bool) {
        match self.parts.settings.load() {
            Ok(mut settings) => {
                if change(&mut settings)
                    && let Err(error) = self.parts.settings.save(&settings)
                {
                    tracing::warn!(%error, "what PolyWright preferred could not be saved");
                }
            }
            Err(error) => tracing::warn!(%error, "the settings could not be read"),
        }
    }

    /// Read Leviath again, and report with `refusals` after.
    fn report_after(&self, refusals: Vec<LauncherEvent>) -> Vec<LauncherEvent> {
        self.reread();
        std::iter::once(self.user_setup()).chain(refusals).collect()
    }

    /// Read Leviath again, report, and say the command about `provider`
    /// finished, with `note` when the user should know something about it.
    fn done(&self, provider: &str, note: Option<String>) -> Vec<LauncherEvent> {
        self.report_after(vec![LauncherEvent::ProviderDone {
            provider: provider.to_string(),
            note,
        }])
    }

    /// The user confirmed letting specialists use `provider`: add it to
    /// Leviath's provider preference after every entry PolyWright did not
    /// add, and report, with a refusal about the provider when Leviath did
    /// not take it.
    pub(super) fn let_specialists_use(&self, provider: &str) -> Vec<LauncherEvent> {
        if let Err(refusal) = or_refuse(commands::offered(provider), provider) {
            return refusal;
        }
        commands::offer_and_recheck(&LauncherOps(self), None);
        self.prefer(provider)
    }

    /// Add `provider` to Leviath's provider preference, and report, with a
    /// refusal about it when Leviath did not take it.
    fn prefer(&self, provider: &str) -> Vec<LauncherEvent> {
        let ours = self.settings_or_default().preferred_by_polywright;
        match self.parts.providers.prefer(provider, &ours) {
            Ok(change) => {
                self.took(&change);
                self.recheck();
                self.done(provider, None)
            }
            Err(error) => {
                tracing::warn!(%error, "Leviath did not let specialists use a provider");
                let message = self.refusal_text(&error, commands::not_preferred(provider));
                self.report_after(vec![refused(about(provider), message)])
            }
        }
    }

    /// Store `key` for `provider` by the shared rules
    /// ([`commands::store_new_key`]): other providers' keys only PolyWright
    /// keeps go to Leviath first (never this provider's old one), then the
    /// new key, to Leviath's own store when the task runner can serve and to
    /// PolyWright's own item when it cannot or Leviath refuses it, with one
    /// check of the task runner at the end; and report.
    pub(super) fn store_provider_key(&self, provider: &str, key: &Secret) -> Vec<LauncherEvent> {
        let (entry, key) = match or_refuse(commands::key_command(provider, key), provider) {
            Ok(checked) => checked,
            Err(refusal) => return refusal,
        };
        let stored = commands::store_new_key(&LauncherOps(self), provider, &key);
        let problem = stored.problem(entry);
        if let (KeyStored::Lost { .. }, Some(message)) = (&stored, &problem) {
            return vec![refused(about(provider), message.clone())];
        }
        self.done(provider, problem)
    }

    /// Forget PolyWright's copy of `provider`'s key or sign-in, and
    /// Leviath's when the task runner can serve, then check the task runner
    /// again, since it may have no provider left; say when Leviath may still
    /// hold one.
    pub(super) fn forget_key(&self, provider: &str) -> Vec<LauncherEvent> {
        let entry = match or_refuse(commands::offered(provider), provider) {
            Ok(entry) => entry,
            Err(refusal) => return refusal,
        };
        if let Err(error) = self.parts.credentials.forget(provider) {
            tracing::warn!(%error, "the key could not be forgotten");
            let message = commands::key_not_forgotten(entry);
            return vec![refused(about(provider), message)];
        }
        let note = match self.runner_serves() {
            true => {
                let kept = self.parts.providers.forget_key(provider).err();
                // Decided from what Leviath holds now, not from the
                // answer: a key it removed before a refresh failed is gone.
                commands::withdraw(&LauncherOps(self), provider);
                self.recheck();
                kept.map(|error| {
                    tracing::info!(%error, "Leviath kept its copy of a key");
                    self.refusal_text(&error, commands::leviath_keeps_key(entry))
                })
            }
            false => {
                tracing::info!(
                    "the task runner cannot start a settings server, so Leviath kept its key"
                );
                Some(commands::leviath_keeps_key(entry))
            }
        };
        self.done(provider, note)
    }

    /// Sign in to `provider` in the browser: its page goes to `early` at
    /// once, and the report follows once the grant is in and an empty
    /// preference was filled, in one settings session.
    pub(super) fn sign_in(
        &self,
        provider: &str,
        early: &dyn Fn(LauncherEvent),
    ) -> Vec<LauncherEvent> {
        let entry = match or_refuse(commands::sign_in_command(provider), provider) {
            Ok(entry) => entry,
            Err(refusal) => return refusal,
        };
        commands::offer_and_recheck(&LauncherOps(self), None);
        let open = |url: String| early(LauncherEvent::OpenInBrowser { url });
        match self.parts.providers.sign_in(provider, &open) {
            Ok(change) => {
                commands::settle(&LauncherOps(self), provider, change);
                self.recheck();
                self.done(provider, None)
            }
            Err(error) => {
                tracing::warn!(%error, "the sign-in did not finish");
                let message = self.refusal_text(&error, commands::sign_in_failed(entry));
                self.report_after(vec![refused(about(provider), message)])
            }
        }
    }

    /// Forget `provider`'s sign-in in Leviath, check the task runner again,
    /// since it may have no provider left, and report.
    pub(super) fn sign_out(&self, provider: &str) -> Vec<LauncherEvent> {
        let entry = match or_refuse(commands::offered(provider), provider) {
            Ok(entry) => entry,
            Err(refusal) => return refusal,
        };
        let signed_out = self.parts.providers.sign_out(provider);
        commands::withdraw(&LauncherOps(self), provider);
        match signed_out {
            Ok(()) => {
                self.recheck();
                self.done(provider, None)
            }
            Err(error) => {
                tracing::warn!(%error, "the sign-out did not go through");
                let message = self.refusal_text(&error, commands::sign_out_failed(entry));
                self.report_after(vec![refused(about(provider), message)])
            }
        }
    }

    /// Run the Project Agent on `provider` from now on, and, when the task
    /// runner can serve, give it the keys only PolyWright keeps and fill an
    /// empty preference with `provider`, checking it again when either took.
    pub(super) fn set_default_provider(&self, provider: &str) -> Vec<LauncherEvent> {
        if let Err(refusal) = or_refuse(commands::offered(provider), provider) {
            return refusal;
        }
        let events =
            self.change_settings(&mut |settings| settings.default_provider = provider.to_string());
        if let Some(LauncherEvent::Refused { message, .. }) = events.first() {
            return vec![refused(about(provider), message.clone())];
        }
        if self.runner_serves() {
            let offered = commands::offer_own_keys(&LauncherOps(self), None);
            let filled = match self.parts.providers.fill_default(provider) {
                Ok(change) => {
                    commands::settle(&LauncherOps(self), provider, change);
                    true
                }
                Err(error) => {
                    tracing::warn!(%error, "the preference was not filled");
                    commands::note_refusal(&LauncherOps(self), &error);
                    false
                }
            };
            if filled || offered {
                self.recheck();
            }
        }
        self.done(provider, None)
    }

    /// Change the user's default autonomy level.
    pub(super) fn set_autonomy(&self, level: AutonomyLevel) -> Vec<LauncherEvent> {
        self.change_settings(&mut |settings| settings.autonomy = level)
    }

    /// Let specialists run commands without asking, or stop them.
    pub(super) fn set_run_without_asking(&self, on: bool) -> Vec<LauncherEvent> {
        self.change_settings(&mut |settings| settings.run_without_asking = on)
    }

    /// Record that first-run setup `version` is done.
    pub(super) fn set_onboarding(&self, version: u32) -> Vec<LauncherEvent> {
        self.change_settings(&mut |settings| settings.onboarding = Some(version))
    }

    /// Save the settings as `change` leaves them, and report; a file that
    /// cannot be read is left alone rather than replaced.
    fn change_settings(&self, change: &mut dyn FnMut(&mut UserSettings)) -> Vec<LauncherEvent> {
        let mut settings = match self.parts.settings.load() {
            Ok(settings) => settings,
            Err(error) => {
                tracing::warn!(%error, "the settings could not be read, so they were not changed");
                return vec![refused(LauncherSubject::UserSetup, NOT_READ)];
            }
        };
        change(&mut settings);
        match self.parts.settings.save(&settings) {
            Ok(()) => vec![self.user_setup()],
            Err(error) => {
                tracing::warn!(%error, "the settings could not be saved");
                vec![refused(LauncherSubject::UserSetup, NOT_SAVED)]
            }
        }
    }
}

#[cfg(test)]
#[path = "user_tests.rs"]
pub(crate) mod tests;
