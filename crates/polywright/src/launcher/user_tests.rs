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

/// Keys in memory: a stored key is PolyWright's own, found only where
/// PolyWright looks for its own; Leviath's item may hold one of its own.
#[derive(Default)]
struct Keys {
    /// PolyWright's own key.
    stored: Mutex<Option<Secret>>,
    /// Whether Leviath's item holds a key.
    in_leviath: bool,
    /// Storing fails.
    broken: bool,
}

impl Keys {
    /// Leviath's item holds a key.
    fn in_leviath() -> Self {
        Self {
            in_leviath: true,
            ..Self::default()
        }
    }

    fn found(&self, source: CredentialSource) -> bool {
        match source {
            CredentialSource::Leviath => self.in_leviath,
            CredentialSource::PolyWright => self.stored.lock().unwrap().is_some(),
        }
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
            Some(key) if self.found(source) => Ok(key),
            _ => Err(CredentialError::Missing("none".to_string())),
        }
    }

    fn store(&self, key: &Secret) -> Result<(), CredentialError> {
        if self.broken {
            return Err(CredentialError::StoreUnavailable("locked".to_string()));
        }
        *self.stored.lock().unwrap() = Some(key.clone());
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

/// Leviath as the launcher sees it: the keys given to it and whether it
/// takes them, where Meta stands in its preference, and whether it takes a
/// change to that preference.
struct Sharer {
    shared: Mutex<Vec<Secret>>,
    refuses: bool,
    /// Where sharing a key leaves Meta.
    after_share: ProviderPreference,
    /// What reading the preference finds.
    standing: ProviderPreference,
    /// How many times the preference was read.
    reads: Mutex<usize>,
    /// What letting specialists use Meta answers.
    preferring: Result<ProviderPreference, String>,
    /// How many times it was asked to.
    preferred: Mutex<usize>,
}

impl Default for Sharer {
    fn default() -> Self {
        Self {
            shared: Mutex::new(Vec::new()),
            refuses: false,
            after_share: ProviderPreference::Unknown,
            standing: ProviderPreference::Unknown,
            reads: Mutex::new(0),
            preferring: Ok(preferred()),
            preferred: Mutex::new(0),
        }
    }
}

impl Sharer {
    fn share(&self, key: &Secret) -> Result<ProviderPreference, String> {
        self.shared.lock().unwrap().push(key.clone());
        match self.refuses {
            true => Err("lev is gone".to_string()),
            false => Ok(self.after_share.clone()),
        }
    }

    fn read(&self) -> ProviderPreference {
        *self.reads.lock().unwrap() += 1;
        self.standing.clone()
    }

    fn prefer(&self) -> Result<ProviderPreference, String> {
        *self.preferred.lock().unwrap() += 1;
        self.preferring.clone()
    }
}

fn preferred() -> ProviderPreference {
    ProviderPreference::Preferred {
        made_default: false,
    }
}

fn left_out() -> ProviderPreference {
    ProviderPreference::LeftOut {
        preference: vec!["anthropic".to_string()],
    }
}

fn launcher(keys: Arc<Keys>, settings: Arc<dyn SettingsStore>) -> Launcher {
    sharing(keys, settings, Arc::new(Sharer::default()))
}

fn sharing(keys: Arc<Keys>, settings: Arc<dyn SettingsStore>, sharer: Arc<Sharer>) -> Launcher {
    checking(keys, settings, sharer, ready)
}

fn checking(
    keys: Arc<Keys>,
    settings: Arc<dyn SettingsStore>,
    sharer: Arc<Sharer>,
    runner: fn() -> BackendStatus,
) -> Launcher {
    let reader = Arc::clone(&sharer);
    let preferrer = Arc::clone(&sharer);
    Launcher::new(LauncherParts {
        recents: Arc::new(MemoryRecentsStore::default()),
        settings,
        picker: Arc::new(NoPicker),
        spawner: Arc::new(NoSpawner),
        exe: "polywright".into(),
        os: "linux",
        now: SystemTime::now,
        credentials: keys,
        task_runner: Arc::new(runner),
        share_key: Arc::new(move |key: &Secret| sharer.share(key)),
        meta_preference: Arc::new(move || reader.read()),
        prefer_meta: Arc::new(move || preferrer.prefer()),
        profile: polywright_core::profile::Profile::real(Default::default()),
        report: crate::report::tests::idle(),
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
    let launcher = launcher(Arc::new(Keys::in_leviath()), settings);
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
fn the_check_reads_where_meta_stands_and_every_report_keeps_it() {
    let sharer = Arc::new(Sharer {
        standing: left_out(),
        ..Sharer::default()
    });
    let launcher = sharing(
        Arc::new(Keys::in_leviath()),
        Arc::new(MemorySettingsStore::default()),
        Arc::clone(&sharer),
    );
    let before = launcher.handle(LauncherCommand::LoadUserSetup);
    assert_eq!(
        setup_of(&before).meta_preference,
        ProviderPreference::Unknown
    );
    let checked = launcher.handle(LauncherCommand::CheckTaskRunner);
    assert_eq!(setup_of(&checked).meta_preference, left_out());
    let later = launcher.handle(LauncherCommand::LoadUserSetup);
    assert_eq!(setup_of(&later).meta_preference, left_out());
    assert_eq!(*sharer.reads.lock().unwrap(), 1);
}

fn not_installed() -> BackendStatus {
    BackendStatus::NotInstalled {
        hint: "install it".to_string(),
    }
}

#[test]
fn nothing_is_read_from_a_task_runner_that_is_not_installed() {
    let sharer = Arc::new(Sharer {
        standing: left_out(),
        ..Sharer::default()
    });
    let launcher = checking(
        Arc::new(Keys::in_leviath()),
        Arc::new(MemorySettingsStore::default()),
        Arc::clone(&sharer),
        not_installed,
    );
    let checked = launcher.handle(LauncherCommand::CheckTaskRunner);
    assert_eq!(
        setup_of(&checked).meta_preference,
        ProviderPreference::Unknown
    );
    assert_eq!(*sharer.reads.lock().unwrap(), 0);
}

#[test]
fn a_key_that_fills_an_empty_preference_says_so() {
    let made = ProviderPreference::Preferred { made_default: true };
    let sharer = Arc::new(Sharer {
        after_share: made.clone(),
        ..Sharer::default()
    });
    let launcher = sharing(
        Arc::new(Keys::default()),
        Arc::new(MemorySettingsStore::default()),
        sharer,
    );
    let events = launcher.handle(LauncherCommand::StoreApiKey {
        key: Secret::new("k".repeat(20)),
        share: true,
    });
    assert_eq!(setup_of(&events).meta_preference, made);
}

#[test]
fn letting_specialists_use_meta_reports_where_it_stands() {
    let sharer = Arc::new(Sharer {
        standing: left_out(),
        ..Sharer::default()
    });
    let launcher = sharing(
        Arc::new(Keys::in_leviath()),
        Arc::new(MemorySettingsStore::default()),
        Arc::clone(&sharer),
    );
    launcher.handle(LauncherCommand::CheckTaskRunner);
    let events = launcher.handle(LauncherCommand::LetSpecialistsUseMeta);
    assert_eq!(events.len(), 1);
    assert_eq!(setup_of(&events).meta_preference, preferred());
    assert_eq!(*sharer.preferred.lock().unwrap(), 1);
}

#[test]
fn a_change_leviath_refuses_is_said_and_the_preference_kept() {
    let _trace = tracing_guard();
    let sharer = Arc::new(Sharer {
        standing: left_out(),
        preferring: Err("lev is gone".to_string()),
        ..Sharer::default()
    });
    let launcher = sharing(
        Arc::new(Keys::in_leviath()),
        Arc::new(MemorySettingsStore::default()),
        sharer,
    );
    launcher.handle(LauncherCommand::CheckTaskRunner);
    let events = launcher.handle(LauncherCommand::LetSpecialistsUseMeta);
    assert_eq!(setup_of(&events).meta_preference, left_out());
    assert_eq!(
        events[1],
        LauncherEvent::Refused {
            about: LauncherSubject::MetaPreference,
            message: NOT_PREFERRED.to_string(),
        }
    );
}

#[test]
fn provider_commands_are_refused_until_they_are_wired() {
    let launcher = launcher(
        Arc::new(Keys::default()),
        Arc::new(MemorySettingsStore::default()),
    );
    let provider = || "codex".to_string();
    let cases = [
        (
            LauncherCommand::StoreProviderKey {
                provider: provider(),
                key: Secret::new("sk-test-key-1234".to_string()),
            },
            LauncherSubject::ApiKey,
        ),
        (
            LauncherCommand::ForgetKey(provider()),
            LauncherSubject::UserSetup,
        ),
        (
            LauncherCommand::SetDefaultProvider(provider()),
            LauncherSubject::UserSetup,
        ),
        (LauncherCommand::SignIn(provider()), LauncherSubject::SignIn),
        (
            LauncherCommand::SignOut(provider()),
            LauncherSubject::SignIn,
        ),
        (
            LauncherCommand::LetSpecialistsUse(provider()),
            LauncherSubject::Preference(provider()),
        ),
    ];
    for (command, about) in cases {
        assert_eq!(
            launcher.handle(command.clone()),
            vec![LauncherEvent::Refused {
                about,
                message: PROVIDER_NOT_WIRED.to_string(),
            }],
            "{command:?}"
        );
    }
}

#[test]
fn the_setup_carries_the_default_provider_and_no_reports_yet() {
    let launcher = launcher(
        Arc::new(Keys::default()),
        Arc::new(MemorySettingsStore::default()),
    );
    let events = launcher.handle(LauncherCommand::LoadUserSetup);
    let setup = setup_of(&events);
    assert_eq!(setup.default_provider, "openrouter");
    assert!(setup.providers.is_empty() && setup.specialists.is_empty());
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
    assert!(keys.key(CredentialSource::PolyWright).is_err());
}

#[test]
fn a_shared_key_is_stored_trimmed_given_to_leviath_and_found_where_it_was() {
    let keys = Arc::new(Keys::default());
    let settings = Arc::new(MemorySettingsStore::default());
    let sharer = Arc::new(Sharer::default());
    let launcher = sharing(Arc::clone(&keys), settings.clone(), Arc::clone(&sharer));
    let pasted = format!("  {}\n", "k".repeat(20));
    let events = launcher.handle(LauncherCommand::StoreApiKey {
        key: Secret::new(pasted),
        share: true,
    });
    assert_eq!(events.len(), 1);
    assert!(setup_of(&events).credentials.found.is_some());
    let key = keys.key(CredentialSource::PolyWright).unwrap();
    assert_eq!(key.expose(), "k".repeat(20));
    assert_eq!(*sharer.shared.lock().unwrap(), vec![key]);
    assert_eq!(
        settings.load().unwrap().credentials,
        CredentialSource::PolyWright,
        "Leviath keeps its copy where PolyWright does not read it"
    );
}

#[test]
fn a_key_leviath_will_not_take_is_still_polywrights() {
    let _trace = tracing_guard();
    let sharer = Arc::new(Sharer {
        refuses: true,
        ..Sharer::default()
    });
    let launcher = sharing(
        Arc::new(Keys::default()),
        Arc::new(MemorySettingsStore::default()),
        sharer,
    );
    let events = launcher.handle(LauncherCommand::StoreApiKey {
        key: Secret::new("k".repeat(20)),
        share: true,
    });
    assert_eq!(events.len(), 2);
    assert!(setup_of(&events).credentials.found.is_some());
    assert_eq!(events[1], api_key_refusal(KEY_NOT_SHARED));
}

#[test]
fn a_key_kept_for_polywright_is_never_given_to_leviath() {
    let sharer = Arc::new(Sharer::default());
    let launcher = sharing(
        Arc::new(Keys::default()),
        Arc::new(MemorySettingsStore::default()),
        Arc::clone(&sharer),
    );
    launcher.handle(LauncherCommand::StoreApiKey {
        key: Secret::new("k".repeat(20)),
        share: false,
    });
    assert!(sharer.shared.lock().unwrap().is_empty());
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
    // The settings cannot be saved, so PolyWright keeps looking in Leviath's
    // item, and the key PolyWright just stored is not there.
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
    let keys = Arc::new(Keys::default());
    let launcher = launcher(Arc::clone(&keys), settings);
    let events = launcher.handle(LauncherCommand::StoreApiKey {
        key: Secret::new("k".repeat(20)),
        share: true,
    });
    assert!(keys.key(CredentialSource::PolyWright).is_ok(), "stored");
    // Still looking in Leviath's item, which the settings could not change.
    assert_eq!(setup_of(&events).credentials.found, None);
    assert_eq!(events[1], api_key_refusal(KEY_NOT_FOUND));
}

#[test]
fn the_default_autonomy_and_onboarding_are_saved_and_reported() {
    let settings = Arc::new(MemorySettingsStore::default());
    let launcher = launcher(Arc::new(Keys::default()), settings.clone());
    let events = launcher.handle(LauncherCommand::SetAutonomy(AutonomyLevel::GuideMe));
    assert_eq!(setup_of(&events).autonomy, AutonomyLevel::GuideMe);
    let events = launcher.handle(LauncherCommand::SetOnboarding(1));
    assert_eq!(setup_of(&events).onboarding, Some(1));
    assert!(!setup_of(&events).run_without_asking);
    let events = launcher.handle(LauncherCommand::SetRunWithoutAsking(true));
    assert!(setup_of(&events).run_without_asking);
    let saved = settings.load().unwrap();
    assert_eq!(saved.autonomy, AutonomyLevel::GuideMe);
    assert_eq!(saved.onboarding, Some(1));
    assert!(saved.run_without_asking);
    let events = launcher.handle(LauncherCommand::SetRunWithoutAsking(false));
    assert!(!setup_of(&events).run_without_asking);
    assert!(!settings.load().unwrap().run_without_asking);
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
