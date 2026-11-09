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

use polywright_core::capability::ProviderAuth;
use polywright_core::decision::AutonomyLevel;
use polywright_core::provider_view::{self, LeviathView};
use polywright_core::providers::ProviderEntry;
use polywright_core::settings::UserSettings;
use polywright_core::setup::{BackendStatus, PreferenceChange};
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
/// for the log, never the window.
pub trait ProviderSettings: Send + Sync {
    /// Every provider Leviath knows, its preference, and each sign-in's
    /// state, without changing anything.
    fn read(&self) -> Result<LeviathView, String>;
    /// Give Leviath `key` for `provider`, filling an empty preference.
    fn share_key(&self, provider: &str, key: &Secret) -> Result<PreferenceChange, String>;
    /// Fill an empty preference, with `provider` asked about.
    fn fill_default(&self, provider: &str) -> Result<PreferenceChange, String>;
    /// Add `provider` to the preference after every entry PolyWright did
    /// not add; `by_polywright` is what it added before.
    fn prefer(&self, provider: &str, by_polywright: &[String]) -> Result<PreferenceChange, String>;
    /// Sign in to `provider` in the browser: hand its page to `open` as
    /// soon as there is one, and answer once the grant is in.
    fn sign_in(&self, provider: &str, open: &dyn Fn(String)) -> Result<(), String>;
    /// Forget `provider`'s sign-in.
    fn sign_out(&self, provider: &str) -> Result<(), String>;
    /// Take `provider`'s key out of Leviath's settings.
    fn forget_key(&self, provider: &str) -> Result<(), String>;
}

pub use polywright_core::providers::{MIN_KEY_CHARS, key_problem};

/// Why a key could not be saved, in plain words.
pub const KEY_NOT_SAVED: &str = "Couldn’t save your key — this computer’s password storage didn’t answer. Unlock it and try again.";

/// Why a saved key could not be given to specialists.
pub const KEY_NOT_SHARED: &str = "Your key is saved for PolyWright, but Leviath didn’t take it, so specialists can’t use it yet. Check Leviath, then save the key again.";

/// Why a change to Leviath's provider preference did not happen.
pub const NOT_PREFERRED: &str = "Leviath didn’t take the change, so specialists still can’t use it. Check Leviath, then try again.";

/// Why a provider command names a provider PolyWright does not offer.
pub const UNKNOWN_PROVIDER: &str =
    "PolyWright doesn’t offer that provider. Choose one from Settings › Providers.";

/// Why a key could not be forgotten.
pub const KEY_NOT_FORGOTTEN: &str = "Couldn’t forget that key — this computer’s password storage didn’t answer. Unlock it and try again.";

/// Why a sign-in or sign-out did not happen.
pub const SIGN_IN_FAILED: &str = "That didn’t go through — the sign-in wasn’t finished, or Leviath didn’t answer. Check Leviath, then try again.";

/// Why a saved key still is not found.
pub const KEY_NOT_FOUND: &str =
    "Your key was saved, but PolyWright couldn’t find it afterwards. Try again, or open Details.";

/// Why a user setting could not be saved.
pub const NOT_SAVED: &str = "Couldn’t save that — your settings file couldn’t be written.";

/// Why a user setting could not be changed at all.
pub const NOT_READ: &str = "Couldn’t save that — your saved settings couldn’t be read.";

/// The shown provider `provider`, or the refusal about `about` that says
/// PolyWright does not offer it.
fn offered(
    provider: &str,
    about: LauncherSubject,
) -> Result<&'static ProviderEntry, Vec<LauncherEvent>> {
    provider_view::offered(provider).ok_or_else(|| vec![refused(about, UNKNOWN_PROVIDER)])
}

/// What is said when Leviath kept its copy of a key PolyWright forgot.
fn leviath_keeps(entry: &ProviderEntry) -> String {
    format!(
        "PolyWright forgot its copy, but Leviath still holds a key for {}. Check Leviath, then forget it again.",
        entry.name
    )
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
            credentials: reports.legacy_credentials(credentials.status(settings.credentials)),
            task_runner: self.runner(),
            autonomy: settings.autonomy,
            run_without_asking: settings.run_without_asking,
            onboarding: settings.onboarding,
            meta_preference: reports.default_standing,
            providers: reports.providers,
            default_provider: settings.default_provider,
            specialists: reports.specialists,
        }
    }

    /// Check the task runner, and, unless it is not installed, read what
    /// Leviath says about providers; remember both, and report.
    pub(super) fn check_task_runner(&self) -> Vec<LauncherEvent> {
        let status = (self.parts.task_runner)();
        *self
            .task_runner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = status;
        self.reread();
        vec![self.user_setup()]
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

    /// Whether the task runner was ready at its last check.
    fn runner_ready(&self) -> bool {
        matches!(self.runner(), BackendStatus::Ready { .. })
    }

    /// Record what PolyWright put into Leviath's provider preference.
    fn took(&self, change: &PreferenceChange) {
        match self.parts.settings.load() {
            Ok(mut settings) => {
                if settings.record_preferred(&change.added)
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

    /// The user confirmed letting specialists use `provider`: add it to
    /// Leviath's provider preference after every entry PolyWright did not
    /// add, and report, with a refusal about `about` when Leviath did not
    /// take it.
    pub(super) fn let_specialists_use(
        &self,
        provider: &str,
        about: LauncherSubject,
    ) -> Vec<LauncherEvent> {
        if let Err(refusal) = offered(provider, about.clone()) {
            return refusal;
        }
        let ours = self.settings_or_default().preferred_by_polywright;
        match self.parts.providers.prefer(provider, &ours) {
            Ok(change) => {
                self.took(&change);
                self.report_after(Vec::new())
            }
            Err(error) => {
                tracing::warn!(%error, "Leviath did not let specialists use a provider");
                self.report_after(vec![refused(about, NOT_PREFERRED)])
            }
        }
    }

    /// LetSpecialistsUseMeta, from before the provider catalog: let
    /// specialists use the default provider.
    pub(super) fn let_specialists_use_default(&self) -> Vec<LauncherEvent> {
        let provider = self.settings_or_default().default_provider;
        self.let_specialists_use(&provider, LauncherSubject::MetaPreference)
    }

    /// Store `key` as PolyWright's own, give it to Leviath for specialists
    /// as the default provider's with `share`, look for it where it was put,
    /// and report.
    pub(super) fn store_key(&self, key: &Secret, share: bool) -> Vec<LauncherEvent> {
        let text = key.expose().trim();
        if let Some(problem) = key_problem(text) {
            return vec![refused(LauncherSubject::ApiKey, problem)];
        }
        let key = Secret::new(text.to_string());
        if let Err(error) = self.parts.credentials.store(&key) {
            tracing::warn!(%error, "the API key could not be stored");
            return vec![refused(LauncherSubject::ApiKey, KEY_NOT_SAVED)];
        }
        self.use_own_key();
        let shared = match share {
            true => {
                let provider = self.settings_or_default().default_provider;
                self.parts
                    .providers
                    .share_key(&provider, &key)
                    .map(|change| self.took(&change))
            }
            false => Ok(()),
        };
        let setup = self.setup();
        let found = setup.credentials.found.is_some();
        let mut events = vec![LauncherEvent::UserSetup(setup)];
        if !found {
            events.push(refused(LauncherSubject::ApiKey, KEY_NOT_FOUND));
        } else if let Err(error) = shared {
            tracing::warn!(%error, "the API key could not be given to Leviath");
            events.push(refused(LauncherSubject::ApiKey, KEY_NOT_SHARED));
        }
        events
    }

    /// Store `key` for `provider`: in Leviath's own store when the task
    /// runner is ready (PolyWright's own item when it is not, or when
    /// Leviath refuses it), and report.
    pub(super) fn store_provider_key(&self, provider: &str, key: &Secret) -> Vec<LauncherEvent> {
        let entry = match offered(provider, LauncherSubject::ApiKey) {
            Ok(entry) => entry,
            Err(refusal) => return refusal,
        };
        if entry.auth != ProviderAuth::ApiKey {
            let message = format!("{} connects with a sign-in, not a key.", entry.name);
            return vec![refused(LauncherSubject::ApiKey, message)];
        }
        let text = key.expose().trim();
        if let Some(problem) = key_problem(text) {
            return vec![refused(LauncherSubject::ApiKey, problem)];
        }
        let key = Secret::new(text.to_string());
        let mut refusals = Vec::new();
        let shared = match self.runner_ready() {
            true => match self.parts.providers.share_key(provider, &key) {
                Ok(change) => {
                    self.took(&change);
                    true
                }
                Err(error) => {
                    tracing::warn!(%error, "the key could not be given to Leviath");
                    refusals.push(refused(LauncherSubject::ApiKey, KEY_NOT_SHARED));
                    false
                }
            },
            false => false,
        };
        if !shared && let Err(error) = self.parts.credentials.store_for(provider, &key) {
            tracing::warn!(%error, "the key could not be stored");
            refusals = vec![refused(LauncherSubject::ApiKey, KEY_NOT_SAVED)];
        }
        self.report_after(refusals)
    }

    /// Forget PolyWright's copy of `provider`'s key or sign-in, and
    /// Leviath's when the task runner is ready; say when Leviath kept its
    /// copy.
    pub(super) fn forget_key(&self, provider: &str) -> Vec<LauncherEvent> {
        let entry = match offered(provider, LauncherSubject::UserSetup) {
            Ok(entry) => entry,
            Err(refusal) => return refusal,
        };
        if let Err(error) = self.parts.credentials.forget(provider) {
            tracing::warn!(%error, "the key could not be forgotten");
            return vec![refused(LauncherSubject::UserSetup, KEY_NOT_FORGOTTEN)];
        }
        let kept = match self.runner_ready() {
            true => self.parts.providers.forget_key(provider).err(),
            false => Some("the task runner is not ready".to_string()),
        };
        let refusals = match kept {
            Some(error) => {
                tracing::info!(%error, "Leviath kept its copy of a key");
                vec![refused(LauncherSubject::UserSetup, leviath_keeps(entry))]
            }
            None => Vec::new(),
        };
        self.report_after(refusals)
    }

    /// Sign in to `provider` in the browser: its page goes to `early` at
    /// once, and the report follows once the grant is in.
    pub(super) fn sign_in(
        &self,
        provider: &str,
        early: &dyn Fn(LauncherEvent),
    ) -> Vec<LauncherEvent> {
        let entry = match offered(provider, LauncherSubject::SignIn) {
            Ok(entry) => entry,
            Err(refusal) => return refusal,
        };
        if entry.auth != ProviderAuth::SignIn {
            let message = format!("{} connects with a key, not a sign-in.", entry.name);
            return vec![refused(LauncherSubject::SignIn, message)];
        }
        let open = |url: String| early(LauncherEvent::OpenInBrowser { url });
        match self.parts.providers.sign_in(provider, &open) {
            Ok(()) => {
                match self.parts.providers.fill_default(provider) {
                    Ok(change) => self.took(&change),
                    Err(error) => tracing::warn!(%error, "the preference was not filled"),
                }
                self.report_after(Vec::new())
            }
            Err(error) => {
                tracing::warn!(%error, "the sign-in did not finish");
                vec![refused(LauncherSubject::SignIn, SIGN_IN_FAILED)]
            }
        }
    }

    /// Forget `provider`'s sign-in in Leviath, and report.
    pub(super) fn sign_out(&self, provider: &str) -> Vec<LauncherEvent> {
        if let Err(refusal) = offered(provider, LauncherSubject::SignIn) {
            return refusal;
        }
        let refusals = match self.parts.providers.sign_out(provider) {
            Ok(()) => Vec::new(),
            Err(error) => {
                tracing::warn!(%error, "the sign-out did not go through");
                vec![refused(LauncherSubject::SignIn, SIGN_IN_FAILED)]
            }
        };
        self.report_after(refusals)
    }

    /// Run the Project Agent on `provider` from now on, and, when the task
    /// runner is ready, fill an empty preference.
    pub(super) fn set_default_provider(&self, provider: &str) -> Vec<LauncherEvent> {
        if let Err(refusal) = offered(provider, LauncherSubject::UserSetup) {
            return refusal;
        }
        let events =
            self.change_settings(&mut |settings| settings.default_provider = provider.to_string());
        let saved = matches!(events.first(), Some(LauncherEvent::UserSetup(_)));
        if !saved || !self.runner_ready() {
            return events;
        }
        match self.parts.providers.fill_default(provider) {
            Ok(change) => self.took(&change),
            Err(error) => tracing::warn!(%error, "the preference was not filled"),
        }
        self.report_after(Vec::new())
    }

    /// Point the settings at PolyWright's own item, where the key just went.
    /// A failure is logged; looking for the key afterwards tells the user.
    fn use_own_key(&self) {
        match self.parts.settings.load() {
            Ok(mut settings) => {
                if settings.use_own_key()
                    && let Err(error) = self.parts.settings.save(&settings)
                {
                    tracing::warn!(%error, "the key's new source could not be saved");
                }
            }
            Err(error) => {
                tracing::warn!(%error, "the settings could not be read after storing the key")
            }
        }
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
