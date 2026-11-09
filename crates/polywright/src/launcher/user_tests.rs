//! Tests for what the user sets up through the launcher.

use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use polywright_backend::{CredentialError, CredentialProvider, CredentialStatus, KeyOrigin};
use polywright_core::capability::{ProviderAuth, ProviderInfo};
use polywright_core::recents::MemoryRecentsStore;
use polywright_core::settings::{
    CredentialSource, MemorySettingsStore, SettingsError, SettingsStore,
};
use polywright_core::setup::{ProviderCredential, ProviderPreference};
use polywright_core::{LauncherCommand, PickPurpose};
use polywright_testkit::tracing_guard;

use super::*;
use polywright_core::provider_commands::{self as commands, KeyStored};

fn entry(id: &str) -> &'static polywright_core::providers::ProviderEntry {
    polywright_core::providers::entry(id).unwrap()
}

/// What the shared rules tell the user about `stored`, for OpenRouter.
fn stored_problem(stored: KeyStored) -> String {
    stored.problem(entry("openrouter")).unwrap()
}
use crate::launcher::{FolderPicker, LauncherParts, Spawner};

/// Keys in memory: a stored key is PolyWright's own, found only where
/// PolyWright looks for its own; Leviath's item may hold one of its own.
#[derive(Default)]
struct Keys {
    /// PolyWright's own key.
    stored: Mutex<Option<Secret>>,
    /// Each provider's key.
    by_provider: Mutex<BTreeMap<String, Secret>>,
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

    fn has(&self, provider: &str) -> bool {
        self.by_provider.lock().unwrap().contains_key(provider)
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

    fn provider_status(&self, provider: &str) -> ProviderCredential {
        match self.has(provider) {
            true => ProviderCredential::Key {
                origin: KeyOrigin::PolyWrightKeychain,
            },
            false => ProviderCredential::Missing {
                detail: "none".to_string(),
            },
        }
    }

    fn store_for(&self, provider: &str, key: &Secret) -> Result<KeyOrigin, CredentialError> {
        if self.broken {
            return Err(CredentialError::StoreUnavailable("locked".to_string()));
        }
        let mut keys = self.by_provider.lock().unwrap();
        keys.insert(provider.to_string(), key.clone());
        Ok(KeyOrigin::PolyWrightKeychain)
    }

    fn forget(&self, provider: &str) -> Result<bool, CredentialError> {
        if self.broken {
            return Err(CredentialError::StoreUnavailable("locked".to_string()));
        }
        Ok(self.by_provider.lock().unwrap().remove(provider).is_some())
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

/// Where [`FakeLeviath`] sends a sign-in.
pub(crate) const SIGN_IN_PAGE: &str = "https://auth.example/codex";

/// What [`FakeLeviath`] answers a change to the preference with, unless a
/// test says otherwise: preferred, with nothing added.
fn unchanged() -> Result<PreferenceChange, String> {
    Ok(PreferenceChange::unchanged(preferred()))
}

/// Leviath's settings as the launcher sees them: what each call answers,
/// and every call made.
pub(crate) struct FakeLeviath {
    /// What reading finds, or why it fails.
    view: Result<LeviathView, String>,
    /// How many times it was read.
    reads: Mutex<usize>,
    /// What giving it a key answers.
    share: Result<PreferenceChange, String>,
    /// What filling the preference answers.
    fill: Result<PreferenceChange, String>,
    /// What letting specialists use a provider answers.
    prefer: Result<PreferenceChange, String>,
    /// What a sign-in, a sign-out and forgetting a key answer.
    sign_in: Result<PreferenceChange, String>,
    sign_out: Result<(), String>,
    forget: Result<(), String>,
    /// Every call, in words.
    calls: Mutex<Vec<String>>,
}

impl Default for FakeLeviath {
    fn default() -> Self {
        Self {
            view: Ok(LeviathView::default()),
            reads: Mutex::new(0),
            share: unchanged(),
            fill: unchanged(),
            prefer: unchanged(),
            sign_in: unchanged(),
            sign_out: Ok(()),
            forget: Ok(()),
            calls: Mutex::new(Vec::new()),
        }
    }
}

impl FakeLeviath {
    fn called(&self, call: String) {
        self.calls.lock().unwrap().push(call);
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl ProviderSettings for FakeLeviath {
    fn read(&self) -> Result<LeviathView, String> {
        *self.reads.lock().unwrap() += 1;
        self.view.clone()
    }

    fn share_key(&self, provider: &str, key: &Secret) -> Result<PreferenceChange, String> {
        self.called(format!("share {provider} {}", key.expose()));
        self.share.clone()
    }

    fn fill_default(&self, provider: &str) -> Result<PreferenceChange, String> {
        self.called(format!("fill {provider}"));
        self.fill.clone()
    }

    fn prefer(&self, provider: &str, by_polywright: &[String]) -> Result<PreferenceChange, String> {
        self.called(format!("prefer {provider} after {by_polywright:?}"));
        self.prefer.clone()
    }

    fn sign_in(&self, provider: &str, open: &dyn Fn(String)) -> Result<PreferenceChange, String> {
        self.called(format!("sign in {provider}"));
        open(SIGN_IN_PAGE.to_string());
        self.sign_in.clone()
    }

    fn sign_out(&self, provider: &str) -> Result<(), String> {
        self.called(format!("sign out {provider}"));
        self.sign_out.clone()
    }

    fn forget_key(&self, provider: &str) -> Result<(), String> {
        self.called(format!("forget {provider}"));
        self.forget.clone()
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

fn added(provider: &str) -> Result<PreferenceChange, String> {
    Ok(PreferenceChange {
        standing: ProviderPreference::Preferred { made_default: true },
        added: vec![provider.to_string()],
    })
}

fn configured(id: &str) -> ProviderInfo {
    ProviderInfo {
        id: id.to_string(),
        name: id.to_string(),
        auth: ProviderAuth::ApiKey,
        configured: true,
    }
}

/// A view where OpenRouter and the legacy provider are set up but the
/// preference leaves them out.
fn openrouter_left_out() -> LeviathView {
    LeviathView::of(
        vec![
            configured("anthropic"),
            configured("openrouter"),
            configured("meta"),
        ],
        vec!["anthropic".to_string()],
    )
}

fn launcher(keys: Arc<Keys>, settings: Arc<dyn SettingsStore>) -> Launcher {
    sharing(keys, settings, Arc::new(FakeLeviath::default()))
}

fn sharing(
    keys: Arc<Keys>,
    settings: Arc<dyn SettingsStore>,
    leviath: Arc<FakeLeviath>,
) -> Launcher {
    checking(keys, settings, leviath, ready)
}

fn checking(
    keys: Arc<Keys>,
    settings: Arc<dyn SettingsStore>,
    leviath: Arc<FakeLeviath>,
    runner: fn() -> BackendStatus,
) -> Launcher {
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
        providers: leviath,
        profile: polywright_core::profile::Profile::real(Default::default()),
        report: crate::report::tests::idle(),
    })
}

/// A launcher whose task runner was checked and is ready.
fn checked(
    keys: Arc<Keys>,
    settings: Arc<dyn SettingsStore>,
    leviath: Arc<FakeLeviath>,
) -> Launcher {
    let launcher = sharing(keys, settings, leviath);
    launcher.handle(LauncherCommand::CheckTaskRunner);
    launcher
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

fn refusal(about: LauncherSubject, message: &str) -> LauncherEvent {
    LauncherEvent::Refused {
        about,
        message: message.to_string(),
    }
}

fn key() -> Secret {
    Secret::new("sk-or-v1-0123456789".to_string())
}

fn store(provider: &str) -> LauncherCommand {
    LauncherCommand::StoreProviderKey {
        provider: provider.to_string(),
        key: key(),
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
    assert_eq!(setup.default_provider, "openrouter");
    let ids: Vec<&str> = setup.providers.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids, ["openrouter", "codex"], "never a hidden provider");
    // The check is remembered for every later report.
    let checked = launcher.handle(LauncherCommand::CheckTaskRunner);
    assert_eq!(setup_of(&checked).task_runner, ready());
    let events = launcher.handle(LauncherCommand::LoadUserSetup);
    assert_eq!(setup_of(&events).task_runner, ready());
}

#[test]
fn the_check_reads_leviath_and_every_report_keeps_it() {
    let leviath = Arc::new(FakeLeviath {
        view: Ok(openrouter_left_out()),
        ..FakeLeviath::default()
    });
    let keys = Arc::new(Keys::in_leviath());
    keys.store_for("openrouter", &key()).unwrap();
    let launcher = sharing(
        keys,
        Arc::new(MemorySettingsStore::default()),
        Arc::clone(&leviath),
    );
    let before = launcher.handle(LauncherCommand::LoadUserSetup);
    assert_eq!(
        setup_of(&before).meta_preference,
        ProviderPreference::Unknown
    );
    let checked = launcher.handle(LauncherCommand::CheckTaskRunner);
    assert_eq!(setup_of(&checked).meta_preference, left_out());
    assert_eq!(setup_of(&checked).specialists[0].provider, "openrouter");
    let later = launcher.handle(LauncherCommand::LoadUserSetup);
    assert_eq!(setup_of(&later).meta_preference, left_out());
    assert_eq!(*leviath.reads.lock().unwrap(), 1);
}

fn not_installed() -> BackendStatus {
    BackendStatus::NotInstalled {
        hint: "install it".to_string(),
    }
}

#[test]
fn nothing_is_read_from_a_task_runner_that_is_not_installed_or_that_fails() {
    let _trace = tracing_guard();
    let leviath = Arc::new(FakeLeviath {
        view: Ok(openrouter_left_out()),
        ..FakeLeviath::default()
    });
    let launcher = checking(
        Arc::new(Keys::in_leviath()),
        Arc::new(MemorySettingsStore::default()),
        Arc::clone(&leviath),
        not_installed,
    );
    let checked = launcher.handle(LauncherCommand::CheckTaskRunner);
    assert_eq!(
        setup_of(&checked).meta_preference,
        ProviderPreference::Unknown
    );
    assert_eq!(*leviath.reads.lock().unwrap(), 0);

    let failing = Arc::new(FakeLeviath {
        view: Err("lev is gone".to_string()),
        ..FakeLeviath::default()
    });
    let launcher = sharing(
        Arc::new(Keys::default()),
        Arc::new(MemorySettingsStore::default()),
        failing,
    );
    let checked = launcher.handle(LauncherCommand::CheckTaskRunner);
    assert_eq!(
        setup_of(&checked).meta_preference,
        ProviderPreference::Unknown
    );
}

#[test]
fn a_shared_key_the_old_way_goes_to_the_default_provider_and_is_recorded() {
    let leviath = Arc::new(FakeLeviath {
        share: added("openrouter"),
        ..FakeLeviath::default()
    });
    let settings = Arc::new(MemorySettingsStore::default());
    let launcher = sharing(
        Arc::new(Keys::default()),
        settings.clone(),
        Arc::clone(&leviath),
    );
    launcher.handle(LauncherCommand::StoreApiKey {
        key: Secret::new("k".repeat(20)),
        share: true,
    });
    assert_eq!(leviath.calls(), [format!("share meta {}", "k".repeat(20))]);
    assert_eq!(
        settings.load().unwrap().preferred_by_polywright,
        ["openrouter"]
    );
}

#[test]
fn letting_specialists_use_the_old_way_asks_for_the_default_provider() {
    let leviath = Arc::new(FakeLeviath::default());
    let launcher = checked(
        Arc::new(Keys::in_leviath()),
        Arc::new(MemorySettingsStore::default()),
        Arc::clone(&leviath),
    );
    let events = launcher.handle(LauncherCommand::LetSpecialistsUseMeta);
    assert_eq!(events.len(), 1);
    assert_eq!(leviath.calls(), ["prefer meta after []"]);

    let refusing = Arc::new(FakeLeviath {
        prefer: Err("lev is gone".to_string()),
        ..FakeLeviath::default()
    });
    let _trace = tracing_guard();
    let launcher = checked(
        Arc::new(Keys::in_leviath()),
        Arc::new(MemorySettingsStore::default()),
        refusing,
    );
    let events = launcher.handle(LauncherCommand::LetSpecialistsUseMeta);
    assert_eq!(
        events[1],
        refusal(
            LauncherSubject::MetaPreference,
            &commands::not_preferred("meta")
        )
    );
}

#[test]
fn a_provider_polywright_does_not_offer_is_refused_by_every_command() {
    let leviath = Arc::new(FakeLeviath::default());
    let launcher = sharing(
        Arc::new(Keys::default()),
        Arc::new(MemorySettingsStore::default()),
        Arc::clone(&leviath),
    );
    for provider in ["meta", "anthropic"] {
        let name = || provider.to_string();
        let cases = [
            (store(provider), LauncherSubject::ApiKey),
            (
                LauncherCommand::ForgetKey(name()),
                LauncherSubject::UserSetup,
            ),
            (
                LauncherCommand::SetDefaultProvider(name()),
                LauncherSubject::UserSetup,
            ),
            (LauncherCommand::SignIn(name()), LauncherSubject::SignIn),
            (LauncherCommand::SignOut(name()), LauncherSubject::SignIn),
            (
                LauncherCommand::LetSpecialistsUse(name()),
                LauncherSubject::Preference(name()),
            ),
        ];
        for (command, about) in cases {
            assert_eq!(
                launcher.handle(command.clone()),
                [refusal(about, commands::UNKNOWN_PROVIDER)],
                "{command:?}"
            );
        }
    }
    assert!(leviath.calls().is_empty());
}

#[test]
fn a_provider_key_goes_to_leviath_when_the_task_runner_is_ready() {
    let leviath = Arc::new(FakeLeviath {
        share: added("openrouter"),
        ..FakeLeviath::default()
    });
    let keys = Arc::new(Keys::default());
    let settings = Arc::new(MemorySettingsStore::default());
    let launcher = checked(Arc::clone(&keys), settings.clone(), Arc::clone(&leviath));
    let events = launcher.handle(LauncherCommand::StoreProviderKey {
        provider: "openrouter".to_string(),
        key: Secret::new("  sk-or-v1-0123456789\n".to_string()),
    });
    assert_eq!(events.len(), 1);
    assert_eq!(leviath.calls(), ["share openrouter sk-or-v1-0123456789"]);
    assert!(!keys.has("openrouter"), "Leviath keeps it");
    assert_eq!(
        settings.load().unwrap().preferred_by_polywright,
        ["openrouter"]
    );
    assert_eq!(*leviath.reads.lock().unwrap(), 2, "read again after");
}

#[test]
fn a_provider_key_is_polywrights_own_while_the_task_runner_is_not_ready() {
    let leviath = Arc::new(FakeLeviath::default());
    let keys = Arc::new(Keys::default());
    let launcher = sharing(
        Arc::clone(&keys),
        Arc::new(MemorySettingsStore::default()),
        Arc::clone(&leviath),
    );
    let events = launcher.handle(store("openrouter"));
    assert_eq!(
        setup_of(&events).providers[0].state,
        ProviderCredential::Key {
            origin: KeyOrigin::PolyWrightKeychain
        }
    );
    assert!(leviath.calls().is_empty());
}

#[test]
fn a_provider_key_leviath_refuses_is_kept_as_polywrights_own() {
    let _trace = tracing_guard();
    let leviath = Arc::new(FakeLeviath {
        share: Err("lev is gone".to_string()),
        ..FakeLeviath::default()
    });
    let keys = Arc::new(Keys::default());
    let launcher = checked(
        Arc::clone(&keys),
        Arc::new(MemorySettingsStore::default()),
        leviath,
    );
    let events = launcher.handle(store("openrouter"));
    assert_eq!(
        events[1],
        api_key_refusal(&stored_problem(KeyStored::Own {
            refused: Some(String::new())
        }))
    );
    assert!(keys.has("openrouter"));
}

#[test]
fn a_provider_key_that_cannot_be_kept_or_is_not_a_key_is_refused() {
    let _trace = tracing_guard();
    let broken = Arc::new(Keys {
        broken: true,
        ..Keys::default()
    });
    let launcher = launcher(broken, Arc::new(MemorySettingsStore::default()));
    let events = launcher.handle(store("openrouter"));
    let lost = KeyStored::Lost {
        refused: None,
        store: String::new(),
    };
    assert_eq!(events[1], api_key_refusal(&stored_problem(lost)));
    let short = LauncherCommand::StoreProviderKey {
        provider: "openrouter".to_string(),
        key: Secret::new("short".to_string()),
    };
    assert!(matches!(
        &launcher.handle(short)[0],
        LauncherEvent::Refused { about: LauncherSubject::ApiKey, message } if message.contains("too short")
    ));
    assert_eq!(
        launcher.handle(store("codex")),
        [api_key_refusal(
            "ChatGPT (OpenAI) connects with a sign-in, not a key."
        )]
    );
}

#[test]
fn forgetting_a_key_takes_leviath_s_copy_too_when_it_can() {
    let _trace = tracing_guard();
    let leviath = Arc::new(FakeLeviath::default());
    let keys = Arc::new(Keys::default());
    keys.store_for("openrouter", &key()).unwrap();
    let forgetting = checked(
        Arc::clone(&keys),
        Arc::new(MemorySettingsStore::default()),
        Arc::clone(&leviath),
    );
    let events = forgetting.handle(LauncherCommand::ForgetKey("openrouter".to_string()));
    assert_eq!(events.len(), 1);
    assert!(!keys.has("openrouter"));
    assert_eq!(leviath.calls(), ["forget openrouter"]);

    let kept = &commands::leviath_keeps_key(entry("openrouter"));
    let refusing = Arc::new(FakeLeviath {
        forget: Err("lev is gone".to_string()),
        ..FakeLeviath::default()
    });
    let refused = checked(
        Arc::new(Keys::default()),
        Arc::new(MemorySettingsStore::default()),
        refusing,
    );
    let events = refused.handle(LauncherCommand::ForgetKey("openrouter".to_string()));
    assert_eq!(events[1], refusal(LauncherSubject::UserSetup, kept));
    // A task runner that is not ready keeps its copy too.
    let unchecked = launcher_not_checked();
    let events = unchecked.handle(LauncherCommand::ForgetKey("openrouter".to_string()));
    assert_eq!(events[1], refusal(LauncherSubject::UserSetup, kept));

    let broken = launcher(
        Arc::new(Keys {
            broken: true,
            ..Keys::default()
        }),
        Arc::new(MemorySettingsStore::default()),
    );
    assert_eq!(
        broken.handle(LauncherCommand::ForgetKey("openrouter".to_string())),
        [refusal(
            LauncherSubject::UserSetup,
            &commands::key_not_forgotten(entry("openrouter"))
        )]
    );
}

fn launcher_not_checked() -> Launcher {
    launcher(
        Arc::new(Keys::default()),
        Arc::new(MemorySettingsStore::default()),
    )
}

#[test]
fn a_sign_in_sends_its_page_first_then_reports_once_the_grant_is_in() {
    let leviath = Arc::new(FakeLeviath {
        sign_in: added("codex"),
        ..FakeLeviath::default()
    });
    let settings = Arc::new(MemorySettingsStore::default());
    let launcher = sharing(
        Arc::new(Keys::default()),
        settings.clone(),
        Arc::clone(&leviath),
    );
    let events = launcher.handle(LauncherCommand::SignIn("codex".to_string()));
    assert_eq!(
        events[0],
        LauncherEvent::OpenInBrowser {
            url: SIGN_IN_PAGE.to_string()
        }
    );
    assert!(matches!(events[1], LauncherEvent::UserSetup(_)));
    assert_eq!(
        leviath.calls(),
        ["sign in codex"],
        "one settings session signs in and fills the preference"
    );
    assert_eq!(settings.load().unwrap().preferred_by_polywright, ["codex"]);
    assert_eq!(
        launcher.handle(LauncherCommand::SignIn("openrouter".to_string())),
        [refusal(
            LauncherSubject::SignIn,
            "OpenRouter connects with a key, not a sign-in."
        )]
    );
}

#[test]
fn a_sign_in_or_out_that_does_not_go_through_is_refused() {
    let _trace = tracing_guard();
    let leviath = Arc::new(FakeLeviath {
        sign_in: Err("timed out".to_string()),
        sign_out: Err("lev is gone".to_string()),
        ..FakeLeviath::default()
    });
    let launcher = sharing(
        Arc::new(Keys::default()),
        Arc::new(MemorySettingsStore::default()),
        leviath,
    );
    let codex = entry("codex");
    let events = launcher.handle(LauncherCommand::SignIn("codex".to_string()));
    assert_eq!(
        events[1],
        refusal(LauncherSubject::SignIn, &commands::sign_in_failed(codex))
    );
    let events = launcher.handle(LauncherCommand::SignOut("codex".to_string()));
    assert_eq!(
        events[1],
        refusal(LauncherSubject::SignIn, &commands::sign_out_failed(codex))
    );
    let fine = Arc::new(FakeLeviath::default());
    let launcher = sharing(
        Arc::new(Keys::default()),
        Arc::new(MemorySettingsStore::default()),
        Arc::clone(&fine),
    );
    let events = launcher.handle(LauncherCommand::SignOut("codex".to_string()));
    assert_eq!(events.len(), 1);
    assert!(fine.calls().contains(&"sign out codex".to_string()));
}

#[test]
fn the_default_provider_is_saved_and_fills_an_empty_preference_when_ready() {
    let _trace = tracing_guard();
    let leviath = Arc::new(FakeLeviath {
        fill: added("openrouter"),
        ..FakeLeviath::default()
    });
    let settings = Arc::new(MemorySettingsStore::default());
    // Not checked: only the setting changes.
    let launcher = sharing(
        Arc::new(Keys::default()),
        settings.clone(),
        Arc::clone(&leviath),
    );
    let events = launcher.handle(LauncherCommand::SetDefaultProvider("codex".to_string()));
    assert_eq!(setup_of(&events).default_provider, "codex");
    assert!(leviath.calls().is_empty());
    launcher.handle(LauncherCommand::CheckTaskRunner);
    let events = launcher.handle(LauncherCommand::SetDefaultProvider(
        "openrouter".to_string(),
    ));
    assert_eq!(setup_of(&events).default_provider, "openrouter");
    assert!(setup_of(&events).providers[0].is_default);
    assert_eq!(leviath.calls(), ["fill openrouter"]);
    assert_eq!(
        settings.load().unwrap().preferred_by_polywright,
        ["openrouter"]
    );
    // A preference Leviath will not fill is only logged.
    let unfilled = Arc::new(FakeLeviath {
        fill: Err("lev is gone".to_string()),
        ..FakeLeviath::default()
    });
    let launcher = checked(
        Arc::new(Keys::default()),
        Arc::new(MemorySettingsStore::default()),
        unfilled,
    );
    let events = launcher.handle(LauncherCommand::SetDefaultProvider("codex".to_string()));
    assert_eq!(setup_of(&events).default_provider, "codex");
    // Settings that cannot be saved are refused, and Leviath is left alone.
    let unsaved = Arc::new(FakeLeviath::default());
    let launcher = checked(
        Arc::new(Keys::default()),
        Arc::new(Failing {
            loads: true,
            inner: MemorySettingsStore::default(),
        }),
        Arc::clone(&unsaved),
    );
    assert_eq!(
        launcher.handle(LauncherCommand::SetDefaultProvider("codex".to_string())),
        [refusal(LauncherSubject::UserSetup, NOT_SAVED)]
    );
    assert!(unsaved.calls().is_empty());
}

#[test]
fn letting_specialists_use_a_provider_passes_what_polywright_added_before() {
    let leviath = Arc::new(FakeLeviath {
        prefer: Ok(PreferenceChange {
            standing: preferred(),
            added: vec!["codex".to_string()],
        }),
        ..FakeLeviath::default()
    });
    let settings = Arc::new(MemorySettingsStore::with(UserSettings {
        preferred_by_polywright: vec!["openrouter".to_string()],
        ..UserSettings::default()
    }));
    let launcher = checked(
        Arc::new(Keys::default()),
        settings.clone(),
        Arc::clone(&leviath),
    );
    let events = launcher.handle(LauncherCommand::LetSpecialistsUse("codex".to_string()));
    assert_eq!(events.len(), 1);
    assert_eq!(leviath.calls(), ["prefer codex after [\"openrouter\"]"]);
    assert_eq!(
        settings.load().unwrap().preferred_by_polywright,
        ["openrouter", "codex"]
    );
    let _trace = tracing_guard();
    let refusing = Arc::new(FakeLeviath {
        prefer: Err("lev is gone".to_string()),
        ..FakeLeviath::default()
    });
    let launcher = checked(
        Arc::new(Keys::default()),
        Arc::new(MemorySettingsStore::default()),
        refusing,
    );
    let events = launcher.handle(LauncherCommand::LetSpecialistsUse("codex".to_string()));
    assert_eq!(
        events[1],
        refusal(
            LauncherSubject::Preference("codex".to_string()),
            &commands::not_preferred("codex")
        )
    );
}

#[test]
fn what_polywright_added_is_only_logged_when_the_settings_will_not_keep_it() {
    let _trace = tracing_guard();
    for loads in [true, false] {
        let leviath = Arc::new(FakeLeviath {
            share: added("openrouter"),
            ..FakeLeviath::default()
        });
        let launcher = checked(
            Arc::new(Keys::default()),
            Arc::new(Failing {
                loads,
                inner: MemorySettingsStore::default(),
            }),
            Arc::clone(&leviath),
        );
        let events = launcher.handle(store("openrouter"));
        assert!(matches!(events[0], LauncherEvent::UserSetup(_)));
        assert_eq!(leviath.calls().len(), 1);
    }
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
    let leviath = Arc::new(FakeLeviath::default());
    let launcher = sharing(Arc::clone(&keys), settings.clone(), Arc::clone(&leviath));
    let pasted = format!("  {}\n", "k".repeat(20));
    let events = launcher.handle(LauncherCommand::StoreApiKey {
        key: Secret::new(pasted),
        share: true,
    });
    assert_eq!(events.len(), 1);
    assert!(setup_of(&events).credentials.found.is_some());
    let key = keys.key(CredentialSource::PolyWright).unwrap();
    assert_eq!(key.expose(), "k".repeat(20));
    assert_eq!(leviath.calls().len(), 1);
    assert_eq!(
        settings.load().unwrap().credentials,
        CredentialSource::PolyWright,
        "Leviath keeps its copy where PolyWright does not read it"
    );
}

#[test]
fn a_key_leviath_will_not_take_is_still_polywrights() {
    let _trace = tracing_guard();
    let leviath = Arc::new(FakeLeviath {
        share: Err("lev is gone".to_string()),
        ..FakeLeviath::default()
    });
    let launcher = sharing(
        Arc::new(Keys::default()),
        Arc::new(MemorySettingsStore::default()),
        leviath,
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
    let leviath = Arc::new(FakeLeviath::default());
    let launcher = sharing(
        Arc::new(Keys::default()),
        Arc::new(MemorySettingsStore::default()),
        Arc::clone(&leviath),
    );
    launcher.handle(LauncherCommand::StoreApiKey {
        key: Secret::new("k".repeat(20)),
        share: false,
    });
    assert!(leviath.calls().is_empty());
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
