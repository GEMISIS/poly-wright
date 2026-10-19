//! Tests for what the user sets up through the launcher.

use std::io;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use polywright_backend::{CredentialError, CredentialProvider, CredentialStatus, KeyOrigin};
use polywright_core::recents::MemoryRecentsStore;
use polywright_core::settings::{
    CredentialSource, MemorySettingsStore, SettingsError, SettingsStore,
};
use polywright_core::{LauncherCommand, PickPurpose};
use polywright_testkit::tracing_guard;

use super::*;
use crate::launcher::{FolderPicker, LauncherParts, Spawner};

/// Keys in memory, found only under the source they were stored for: a
/// key kept for PolyWright alone is not found where Leviath looks.
#[derive(Default)]
struct Keys {
    /// The key, and whether it was shared.
    stored: Mutex<Option<(Secret, bool)>>,
    /// Storing fails.
    broken: bool,
}

impl Keys {
    fn holding(shared: bool) -> Self {
        Self {
            stored: Mutex::new(Some((Secret::new("k".repeat(MIN_KEY_CHARS)), shared))),
            broken: false,
        }
    }

    fn found(&self, source: CredentialSource) -> bool {
        let stored = self.stored.lock().unwrap();
        stored
            .as_ref()
            .is_some_and(|(_, shared)| *shared || source == CredentialSource::PolyWright)
    }
}

impl CredentialProvider for Keys {
    fn status(&self, source: CredentialSource) -> CredentialStatus {
        let found = self.found(source).then_some(KeyOrigin::LeviathKeychain);
        CredentialStatus {
            source,
            found,
            detail: String::new(),
        }
    }

    fn key(&self, source: CredentialSource) -> Result<Secret, CredentialError> {
        let stored = self.stored.lock().unwrap().clone();
        match stored {
            Some((key, _)) if self.found(source) => Ok(key),
            _ => Err(CredentialError::Missing("none".to_string())),
        }
    }

    fn store(&self, key: &Secret, share: bool) -> Result<(), CredentialError> {
        if self.broken {
            return Err(CredentialError::StoreUnavailable("locked".to_string()));
        }
        *self.stored.lock().unwrap() = Some((key.clone(), share));
        Ok(())
    }
}

/// Settings that fail to load or to save.
struct Failing {
    loads: bool,
    inner: MemorySettingsStore,
}

impl SettingsStore for Failing {
    fn load(&self) -> Result<UserSettings, SettingsError> {
        if self.loads {
            self.inner.load()
        } else {
            Err(SettingsError::Invalid {
                path: "settings.toml".into(),
                message: "garbled".to_string(),
            })
        }
    }

    fn save(&self, _settings: &UserSettings) -> Result<(), SettingsError> {
        Err(SettingsError::Io {
            path: "settings.toml".into(),
            source: io::Error::other("read-only"),
        })
    }
}

struct NoPicker;

impl FolderPicker for NoPicker {
    fn pick_folder(&self, _title: &str, _start: &std::path::Path) -> Option<std::path::PathBuf> {
        None
    }
}

struct NoSpawner;

impl Spawner for NoSpawner {
    fn spawn(&self, _program: &std::ffi::OsStr, _args: &[std::ffi::OsString]) -> io::Result<()> {
        Ok(())
    }
}

fn ready() -> BackendStatus {
    BackendStatus::Ready {
        version: "lev 0.6.4".to_string(),
    }
}

fn launcher(keys: Arc<Keys>, settings: Arc<dyn SettingsStore>) -> Launcher {
    Launcher::new(LauncherParts {
        recents: Arc::new(MemoryRecentsStore::default()),
        settings,
        picker: Arc::new(NoPicker),
        spawner: Arc::new(NoSpawner),
        exe: "polywright".into(),
        os: "linux",
        now: SystemTime::now,
        credentials: keys,
        task_runner: Arc::new(ready),
    })
}

fn setup_of(events: &[LauncherEvent]) -> &UserSetup {
    match events.first() {
        Some(LauncherEvent::UserSetup(setup)) => setup,
        other => panic!("expected the user's setup, got {other:?}"),
    }
}

fn api_key_refusal(message: &str) -> LauncherEvent {
    LauncherEvent::Refused {
        about: LauncherSubject::ApiKey,
        message: message.to_string(),
    }
}

#[test]
fn pasted_keys_are_checked_for_the_obvious_mistakes() {
    assert_eq!(key_problem(""), Some("Paste your API key first."));
    assert!(
        key_problem("abc def ghi jkl mno")
            .unwrap()
            .contains("spaces")
    );
    assert!(key_problem("short").unwrap().contains("too short"));
    assert_eq!(key_problem(&"x".repeat(MIN_KEY_CHARS)), None);
}

#[test]
fn the_user_s_setup_reports_the_key_the_settings_and_the_last_check() {
    let settings = Arc::new(MemorySettingsStore::with(UserSettings {
        autonomy: AutonomyLevel::Autonomous,
        onboarding: Some(1),
        ..UserSettings::default()
    }));
    let launcher = launcher(Arc::new(Keys::holding(true)), settings);
    let events = launcher.handle(LauncherCommand::LoadUserSetup);
    let setup = setup_of(&events);
    assert_eq!(setup.credentials.found, Some(KeyOrigin::LeviathKeychain));
    assert_eq!(setup.task_runner, BackendStatus::Unknown);
    assert_eq!(setup.autonomy, AutonomyLevel::Autonomous);
    assert_eq!(setup.onboarding, Some(1));
    // The check is remembered for every later report.
    let checked = launcher.handle(LauncherCommand::CheckTaskRunner);
    assert_eq!(setup_of(&checked).task_runner, ready());
    let events = launcher.handle(LauncherCommand::LoadUserSetup);
    assert_eq!(setup_of(&events).task_runner, ready());
}

#[test]
fn a_key_that_is_not_a_key_is_refused_and_not_stored() {
    let keys = Arc::new(Keys::default());
    let launcher = launcher(Arc::clone(&keys), Arc::new(MemorySettingsStore::default()));
    let events = launcher.handle(LauncherCommand::StoreApiKey {
        key: Secret::new("  not a key  ".to_string()),
        share: true,
    });
    assert_eq!(events.len(), 1);
    assert!(matches!(
        &events[0],
        LauncherEvent::Refused { about: LauncherSubject::ApiKey, message } if message.contains("spaces")
    ));
    assert!(keys.stored.lock().unwrap().is_none());
    assert!(keys.key(CredentialSource::Leviath).is_err());
}

#[test]
fn a_shared_key_is_stored_trimmed_and_found_where_it_was() {
    let keys = Arc::new(Keys::default());
    let settings = Arc::new(MemorySettingsStore::default());
    let launcher = launcher(Arc::clone(&keys), settings.clone());
    let pasted = format!("  {}\n", "k".repeat(20));
    let events = launcher.handle(LauncherCommand::StoreApiKey {
        key: Secret::new(pasted),
        share: true,
    });
    assert_eq!(events.len(), 1);
    assert!(setup_of(&events).credentials.found.is_some());
    let key = keys.key(CredentialSource::Leviath).unwrap();
    assert_eq!(key.expose(), "k".repeat(20));
    assert_eq!(
        settings.load().unwrap().credentials,
        CredentialSource::Leviath
    );
}

#[test]
fn a_key_for_polywright_alone_switches_where_polywright_looks() {
    let keys = Arc::new(Keys::default());
    let settings = Arc::new(MemorySettingsStore::default());
    let launcher = launcher(keys, settings.clone());
    let events = launcher.handle(LauncherCommand::StoreApiKey {
        key: Secret::new("k".repeat(20)),
        share: false,
    });
    assert_eq!(events.len(), 1);
    assert_eq!(
        setup_of(&events).credentials.source,
        CredentialSource::PolyWright
    );
    assert_eq!(
        settings.load().unwrap().credentials,
        CredentialSource::PolyWright
    );
}

#[test]
fn a_key_the_store_will_not_take_is_refused_in_plain_words() {
    let _trace = tracing_guard();
    let keys = Arc::new(Keys {
        broken: true,
        ..Keys::default()
    });
    let launcher = launcher(keys, Arc::new(MemorySettingsStore::default()));
    let events = launcher.handle(LauncherCommand::StoreApiKey {
        key: Secret::new("k".repeat(20)),
        share: true,
    });
    assert_eq!(events, [api_key_refusal(KEY_NOT_SAVED)]);
}

#[test]
fn a_key_stored_where_polywright_cannot_look_says_so() {
    let _trace = tracing_guard();
    // The settings cannot be saved, so PolyWright keeps looking where
    // specialists do, and the key kept for PolyWright alone is not there.
    let settings = Arc::new(Failing {
        loads: true,
        inner: MemorySettingsStore::default(),
    });
    let launcher = launcher(Arc::new(Keys::default()), settings);
    let events = launcher.handle(LauncherCommand::StoreApiKey {
        key: Secret::new("k".repeat(20)),
        share: false,
    });
    assert_eq!(events.len(), 2);
    assert_eq!(setup_of(&events).credentials.found, None);
    assert_eq!(events[1], api_key_refusal(KEY_NOT_FOUND));
}

#[test]
fn unreadable_settings_still_store_the_key() {
    let _trace = tracing_guard();
    let settings = Arc::new(Failing {
        loads: false,
        inner: MemorySettingsStore::default(),
    });
    let launcher = launcher(Arc::new(Keys::default()), settings);
    let events = launcher.handle(LauncherCommand::StoreApiKey {
        key: Secret::new("k".repeat(20)),
        share: true,
    });
    assert_eq!(events.len(), 1);
    assert!(setup_of(&events).credentials.found.is_some());
}

#[test]
fn the_default_autonomy_and_onboarding_are_saved_and_reported() {
    let settings = Arc::new(MemorySettingsStore::default());
    let launcher = launcher(Arc::new(Keys::default()), settings.clone());
    let events = launcher.handle(LauncherCommand::SetAutonomy(AutonomyLevel::GuideMe));
    assert_eq!(setup_of(&events).autonomy, AutonomyLevel::GuideMe);
    let events = launcher.handle(LauncherCommand::SetOnboarding(1));
    assert_eq!(setup_of(&events).onboarding, Some(1));
    let saved = settings.load().unwrap();
    assert_eq!(saved.autonomy, AutonomyLevel::GuideMe);
    assert_eq!(saved.onboarding, Some(1));
}

#[test]
fn settings_that_cannot_be_read_or_saved_are_refused_and_left_alone() {
    let _trace = tracing_guard();
    let unreadable = launcher(
        Arc::new(Keys::default()),
        Arc::new(Failing {
            loads: false,
            inner: MemorySettingsStore::default(),
        }),
    );
    let refusal = |message: &str| LauncherEvent::Refused {
        about: LauncherSubject::UserSetup,
        message: message.to_string(),
    };
    assert_eq!(
        unreadable.handle(LauncherCommand::SetOnboarding(1)),
        [refusal(NOT_READ)]
    );
    let unsaveable = launcher(
        Arc::new(Keys::default()),
        Arc::new(Failing {
            loads: true,
            inner: MemorySettingsStore::default(),
        }),
    );
    assert_eq!(
        unsaveable.handle(LauncherCommand::SetAutonomy(AutonomyLevel::Autonomous)),
        [refusal(NOT_SAVED)]
    );
    // The fakes still pick folders and start programs.
    assert!(matches!(
        unsaveable.handle(LauncherCommand::PickFolder(PickPurpose::OpenProject))[0],
        LauncherEvent::FolderPicked { path: None, .. }
    ));
    assert!(
        unsaveable
            .handle(LauncherCommand::OpenWindow(
                polywright_core::WindowRequest::Start
            ))
            .is_empty()
    );
}
