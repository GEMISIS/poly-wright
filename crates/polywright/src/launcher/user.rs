//! What the user sets up once, beyond any one project: the model's API
//! key, the task runner, the default autonomy level and whether first-run
//! setup is done.
//!
//! These are the launcher's because they are needed before a project
//! opens: first-run setup and the start-up check run on the start page.
//! The key is stored and looked up through the same [`CredentialProvider`]
//! a project's service uses, and the task runner is checked by the same
//! preflight its backend runs, through [`TaskRunnerCheck`]. A key shared
//! with specialists goes to Leviath through [`KeySharer`], Leviath's own
//! settings. Every command answers with the whole [`UserSetup`]; a key
//! travels only as a [`Secret`] and never reaches the log.

use polywright_core::decision::AutonomyLevel;
use polywright_core::settings::UserSettings;
use polywright_core::setup::BackendStatus;
use polywright_core::{LauncherEvent, LauncherSubject, Secret, UserSetup};

use super::{Launcher, refused};

/// Checks whether the task runner is installed and ready, without starting
/// anything. A seam: the binary passes Leviath's own preflight, and tests a
/// scripted answer. It runs programs, so the launcher calls it off its
/// command loop.
pub type TaskRunnerCheck = dyn Fn() -> BackendStatus + Send + Sync;

/// Gives the key to Leviath for specialists, or says why it could not. A
/// seam: the binary passes Leviath's settings passthrough, which starts a
/// short-lived `lev serve`, and tests a scripted answer. It runs programs,
/// so a shared key is stored off the launcher's command loop.
pub type KeySharer = dyn Fn(&Secret) -> Result<(), String> + Send + Sync;

/// The fewest characters a pasted key can have and still be a key.
pub const MIN_KEY_CHARS: usize = 12;

/// What is wrong with `key` as pasted, in plain words, or `None` when it
/// looks like a key: something long enough, with no spaces in it.
pub fn key_problem(key: &str) -> Option<&'static str> {
    if key.is_empty() {
        Some("Paste your API key first.")
    } else if key.chars().any(char::is_whitespace) {
        Some(
            "That doesn’t look like an API key — it has spaces in it. Copy just the key and paste it again.",
        )
    } else if key.chars().count() < MIN_KEY_CHARS {
        Some("That key looks too short. Copy the whole key and paste it again.")
    } else {
        None
    }
}

/// Why a key could not be saved, in plain words.
pub const KEY_NOT_SAVED: &str = "Couldn’t save your key — this computer’s password storage didn’t answer. Unlock it and try again.";

/// Why a saved key could not be given to specialists.
pub const KEY_NOT_SHARED: &str = "Your key is saved for PolyWright, but Leviath didn’t take it, so specialists can’t use it yet. Check Leviath, then save the key again.";

/// Why a saved key still is not found.
pub const KEY_NOT_FOUND: &str =
    "Your key was saved, but PolyWright couldn’t find it afterwards. Try again, or open Details.";

/// Why a user setting could not be saved.
pub const NOT_SAVED: &str = "Couldn’t save that — your settings file couldn’t be written.";

/// Why a user setting could not be changed at all.
pub const NOT_READ: &str = "Couldn’t save that — your saved settings couldn’t be read.";

impl Launcher {
    /// Everything the user has set up, with the task runner as it stood at
    /// its last check.
    pub(super) fn user_setup(&self) -> LauncherEvent {
        LauncherEvent::UserSetup(self.setup())
    }

    /// What [`Launcher::user_setup`] reports.
    fn setup(&self) -> UserSetup {
        let settings = self.settings_or_default();
        let task_runner = self
            .task_runner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        UserSetup {
            credentials: self.parts.credentials.status(settings.credentials),
            task_runner,
            autonomy: settings.autonomy,
            onboarding: settings.onboarding,
        }
    }

    /// Check the task runner, remember what it said, and report.
    pub(super) fn check_task_runner(&self) -> Vec<LauncherEvent> {
        let status = (self.parts.task_runner)();
        *self
            .task_runner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = status;
        vec![self.user_setup()]
    }

    /// Store `key` as PolyWright's own, give it to Leviath for specialists
    /// with `share`, look for it where it was put, and report.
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
            true => (self.parts.share_key)(&key),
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
mod tests;
