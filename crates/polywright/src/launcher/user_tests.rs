//! Tests for what the user sets up through the launcher.

use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use polywright_backend::{CredentialError, CredentialProvider, KeyOrigin};
use polywright_core::capability::{ProviderAuth, ProviderInfo};
use polywright_core::recents::MemoryRecentsStore;
use polywright_core::settings::{MemorySettingsStore, SettingsError, SettingsStore};
use polywright_core::setup::{ProviderCredential, ProviderPreference, Withdrawal};
use polywright_core::{LauncherCommand, PickPurpose};
use polywright_testkit::tracing_guard;

use super::*;
use polywright_core::provider_commands::{self as commands, KeyStored, LeviathError};

fn entry(id: &str) -> &'static polywright_core::providers::ProviderEntry {
    polywright_core::providers::entry(id).unwrap()
}

/// What the shared rules tell the user about `stored`, for OpenRouter.
fn stored_problem(stored: KeyStored) -> String {
    stored.problem(entry("openrouter")).unwrap()
}
use crate::launcher::{FolderPicker, LauncherParts, Spawner};

/// Each provider's key, in memory. The launcher never reads the legacy
/// single key, so that lookup finds none.
#[derive(Default)]
struct Keys {
    /// Each provider's key.
    by_provider: Mutex<BTreeMap<String, Secret>>,
    /// Storing fails.
    broken: bool,
    /// Its keys can be read back, as PolyWright's own item's can.
    readable: bool,
}

impl Keys {
    fn has(&self, provider: &str) -> bool {
        self.by_provider.lock().unwrap().contains_key(provider)
    }
}

impl CredentialProvider for Keys {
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

    fn provider_key(&self, provider: &str) -> Result<Secret, CredentialError> {
        let keys = self.by_provider.lock().unwrap();
        match (self.readable, keys.get(provider)) {
            (true, Some(key)) => Ok(key.clone()),
            _ => Err(CredentialError::Missing(provider.to_string())),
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
fn unchanged() -> Result<PreferenceChange, LeviathError> {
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
    share: Result<PreferenceChange, LeviathError>,
    /// What filling the preference answers.
    fill: Result<PreferenceChange, LeviathError>,
    /// What letting specialists use a provider answers.
    prefer: Result<PreferenceChange, LeviathError>,
    /// What a sign-in, a sign-out and forgetting a key answer.
    sign_in: Result<PreferenceChange, LeviathError>,
    sign_out: Result<(), LeviathError>,
    forget: Result<(), LeviathError>,
    /// What taking a provider out of the preference answers.
    withdraw: Result<Withdrawal, LeviathError>,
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
            withdraw: Ok(Withdrawal {
                removed: true,
                promoted: None,
            }),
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

    fn share_key(&self, provider: &str, key: &Secret) -> Result<PreferenceChange, LeviathError> {
        self.called(format!("share {provider} {}", key.expose()));
        self.share.clone()
    }

    fn fill_default(&self, provider: &str) -> Result<PreferenceChange, LeviathError> {
        self.called(format!("fill {provider}"));
        self.fill.clone()
    }

    fn prefer(
        &self,
        provider: &str,
        by_polywright: &[String],
    ) -> Result<PreferenceChange, LeviathError> {
        self.called(format!("prefer {provider} after {by_polywright:?}"));
        self.prefer.clone()
    }

    fn sign_in(
        &self,
        provider: &str,
        open: &dyn Fn(String),
    ) -> Result<PreferenceChange, LeviathError> {
        self.called(format!("sign in {provider}"));
        open(SIGN_IN_PAGE.to_string());
        self.sign_in.clone()
    }

    fn sign_out(&self, provider: &str) -> Result<(), LeviathError> {
        self.called(format!("sign out {provider}"));
        self.sign_out.clone()
    }

    fn forget_key(&self, provider: &str) -> Result<(), LeviathError> {
        self.called(format!("forget {provider}"));
        self.forget.clone()
    }

    fn withdraw(
        &self,
        provider: &str,
        own_default: Option<&[String]>,
    ) -> Result<Withdrawal, LeviathError> {
        let own = own_default.map_or("-".to_string(), |ours| ours.join("+"));
        self.called(format!("withdraw {provider} {own}"));
        self.withdraw.clone()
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

fn added(provider: &str) -> Result<PreferenceChange, LeviathError> {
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
    refusal(about("openrouter"), message)
}

fn about(provider: &str) -> LauncherSubject {
    LauncherSubject::Provider(provider.to_string())
}

/// That the command about `provider` finished, with `note`.
fn done(provider: &str, note: Option<&str>) -> LauncherEvent {
    LauncherEvent::ProviderDone {
        provider: provider.to_string(),
        note: note.map(str::to_string),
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
    let keys = Arc::new(Keys::default());
    keys.store_for("meta", &key()).unwrap();
    let launcher = launcher(keys, settings);
    let events = launcher.handle(LauncherCommand::LoadUserSetup);
    let setup = setup_of(&events);
    assert!(setup.connected, "a hidden provider counts as connected");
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
    let keys = Arc::new(Keys::default());
    keys.store_for("openrouter", &key()).unwrap();
    let launcher = sharing(
        keys,
        Arc::new(MemorySettingsStore::default()),
        Arc::clone(&leviath),
    );
    let before = launcher.handle(LauncherCommand::LoadUserSetup);
    assert!(setup_of(&before).specialists.is_empty());
    let checked = launcher.handle(LauncherCommand::CheckTaskRunner);
    assert_eq!(setup_of(&checked).specialists[0].standing, left_out());
    assert_eq!(setup_of(&checked).specialists[0].provider, "openrouter");
    let later = launcher.handle(LauncherCommand::LoadUserSetup);
    assert_eq!(setup_of(&later).specialists[0].standing, left_out());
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
        Arc::new(Keys::default()),
        Arc::new(MemorySettingsStore::default()),
        Arc::clone(&leviath),
        not_installed,
    );
    let checked = launcher.handle(LauncherCommand::CheckTaskRunner);
    assert!(setup_of(&checked).specialists.is_empty());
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
    assert!(setup_of(&checked).specialists.is_empty());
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
        let commands = [
            store(provider),
            LauncherCommand::ForgetKey(name()),
            LauncherCommand::SetDefaultProvider(name()),
            LauncherCommand::SignIn(name()),
            LauncherCommand::SignOut(name()),
            LauncherCommand::LetSpecialistsUse(name()),
        ];
        for command in commands {
            assert_eq!(
                launcher.handle(command.clone()),
                [refusal(about(provider), commands::UNKNOWN_PROVIDER)],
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
    assert_eq!(events.len(), 2);
    assert_eq!(events[1], done("openrouter", None));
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
        share: Err("lev is gone".into()),
        ..FakeLeviath::default()
    });
    let keys = Arc::new(Keys::default());
    let launcher = checked(
        Arc::clone(&keys),
        Arc::new(MemorySettingsStore::default()),
        leviath,
    );
    let events = launcher.handle(store("openrouter"));
    let note = stored_problem(KeyStored::Own {
        refused: Some(LeviathError::from("")),
    });
    assert_eq!(
        events[1],
        done("openrouter", Some(&note)),
        "it took, with a note"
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
    assert_eq!(
        events,
        [api_key_refusal(&stored_problem(lost))],
        "nothing changed"
    );
    let short = LauncherCommand::StoreProviderKey {
        provider: "openrouter".to_string(),
        key: Secret::new("short".to_string()),
    };
    assert!(matches!(
        &launcher.handle(short)[0],
        LauncherEvent::Refused { about: LauncherSubject::Provider(id), message } if id == "openrouter" && message.contains("too short")
    ));
    assert_eq!(
        launcher.handle(store("codex")),
        [refusal(
            about("codex"),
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
    assert_eq!(events[1..], [done("openrouter", None)]);
    assert!(!keys.has("openrouter"));
    assert_eq!(leviath.calls(), ["forget openrouter"]);

    let kept = &commands::leviath_keeps_key(entry("openrouter"));
    let refusing = Arc::new(FakeLeviath {
        forget: Err("lev is gone".into()),
        ..FakeLeviath::default()
    });
    let refused = checked(
        Arc::new(Keys::default()),
        Arc::new(MemorySettingsStore::default()),
        refusing,
    );
    let events = refused.handle(LauncherCommand::ForgetKey("openrouter".to_string()));
    assert_eq!(events[1], done("openrouter", Some(kept)));
    // A task runner that is not ready keeps its copy too.
    let unchecked = launcher_not_checked();
    let events = unchecked.handle(LauncherCommand::ForgetKey("openrouter".to_string()));
    assert_eq!(events[1], done("openrouter", Some(kept)));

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
            about("openrouter"),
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
    assert_eq!(events[2], done("codex", None));
    assert_eq!(
        leviath.calls(),
        ["sign in codex"],
        "one settings session signs in and fills the preference"
    );
    assert_eq!(settings.load().unwrap().preferred_by_polywright, ["codex"]);
    assert_eq!(
        launcher.handle(LauncherCommand::SignIn("openrouter".to_string())),
        [refusal(
            about("openrouter"),
            "OpenRouter connects with a key, not a sign-in."
        )]
    );
}

#[test]
fn a_sign_in_or_out_that_does_not_go_through_is_refused() {
    let _trace = tracing_guard();
    let leviath = Arc::new(FakeLeviath {
        sign_in: Err("timed out".into()),
        sign_out: Err("lev is gone".into()),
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
        events.last(),
        Some(&refusal(about("codex"), &commands::sign_in_failed(codex)))
    );
    let events = launcher.handle(LauncherCommand::SignOut("codex".to_string()));
    assert_eq!(
        events[1],
        refusal(about("codex"), &commands::sign_out_failed(codex))
    );
    let fine = Arc::new(FakeLeviath::default());
    let launcher = sharing(
        Arc::new(Keys::default()),
        Arc::new(MemorySettingsStore::default()),
        Arc::clone(&fine),
    );
    let events = launcher.handle(LauncherCommand::SignOut("codex".to_string()));
    assert_eq!(events[1..], [done("codex", None)]);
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
    assert_eq!(events[1..], [done("codex", None)]);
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
        fill: Err("lev is gone".into()),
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
        [refusal(about("codex"), NOT_SAVED)]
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
    assert_eq!(events[1..], [done("codex", None)]);
    assert_eq!(leviath.calls(), ["prefer codex after [\"openrouter\"]"]);
    assert_eq!(
        settings.load().unwrap().preferred_by_polywright,
        ["openrouter", "codex"]
    );
    let _trace = tracing_guard();
    let refusing = Arc::new(FakeLeviath {
        prefer: Err("lev is gone".into()),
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
        refusal(about("codex"), &commands::not_preferred("codex"))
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
    let events = launcher.handle(LauncherCommand::StoreProviderKey {
        provider: "openrouter".to_string(),
        key: Secret::new("  not a key  ".to_string()),
    });
    assert_eq!(events.len(), 1);
    assert!(matches!(
        &events[0],
        LauncherEvent::Refused { about: LauncherSubject::Provider(_), message } if message.contains("spaces")
    ));
    assert!(!keys.has("openrouter"));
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

/// What a fresh Leviath's check says: it serves, but has no provider.
fn fresh() -> BackendStatus {
    BackendStatus::NeedsProvider {
        problem: "default_provider = 'anthropic' is not configured".to_string(),
        remedy: "Run `lev setup` to configure a model provider, then check again.".to_string(),
    }
}

/// A task runner whose check says what `status` holds, counting checks.
struct Runner {
    status: Arc<Mutex<BackendStatus>>,
    checks: Arc<Mutex<usize>>,
}

impl Runner {
    fn new(status: BackendStatus) -> Self {
        Self {
            status: Arc::new(Mutex::new(status)),
            checks: Arc::new(Mutex::new(0)),
        }
    }

    fn set(&self, status: BackendStatus) {
        *self.status.lock().unwrap() = status;
    }

    fn checks(&self) -> usize {
        *self.checks.lock().unwrap()
    }
}

/// A launcher on `runner`, whose keys can be read back.
fn on_runner(keys: Arc<Keys>, leviath: Arc<FakeLeviath>, runner: &Runner) -> Launcher {
    let (status, checks) = (Arc::clone(&runner.status), Arc::clone(&runner.checks));
    Launcher::new(LauncherParts {
        recents: Arc::new(MemoryRecentsStore::default()),
        settings: Arc::new(MemorySettingsStore::default()),
        picker: Arc::new(NoPicker),
        spawner: Arc::new(NoSpawner),
        exe: "polywright".into(),
        os: "linux",
        now: SystemTime::now,
        credentials: keys,
        task_runner: Arc::new(move || {
            *checks.lock().unwrap() += 1;
            status.lock().unwrap().clone()
        }),
        providers: leviath,
        profile: polywright_core::profile::Profile::real(Default::default()),
        report: crate::report::tests::idle(),
    })
}

/// Keys that hold OpenRouter's key, which can be read back.
fn holding_openrouter() -> Arc<Keys> {
    let keys = Arc::new(Keys {
        readable: true,
        ..Keys::default()
    });
    keys.store_for("openrouter", &key()).unwrap();
    keys
}

#[test]
fn a_fresh_task_runner_gets_the_key_and_reads_ready_without_a_restart() {
    let leviath = Arc::new(FakeLeviath {
        share: added("openrouter"),
        ..FakeLeviath::default()
    });
    let runner = Runner::new(fresh());
    let launcher = on_runner(Arc::new(Keys::default()), Arc::clone(&leviath), &runner);
    let events = launcher.handle(LauncherCommand::CheckTaskRunner);
    let BackendStatus::NeedsProvider { problem, remedy } = &setup_of(&events).task_runner else {
        panic!("a fresh task runner only lacks a provider");
    };
    assert_eq!(problem, polywright_core::provider_view::NO_PROVIDER);
    assert!(!remedy.contains("lev setup"), "{remedy}");
    runner.set(ready());
    let events = launcher.handle(store("openrouter"));
    assert_eq!(leviath.calls(), ["share openrouter sk-or-v1-0123456789"]);
    assert_eq!(runner.checks(), 2, "checked again once Leviath took it");
    assert_eq!(setup_of(&events).task_runner, ready());
}

#[test]
fn a_key_only_polywright_keeps_is_offered_on_check_again_never_on_the_start_check() {
    let leviath = Arc::new(FakeLeviath {
        share: added("openrouter"),
        ..FakeLeviath::default()
    });
    let runner = Runner::new(fresh());
    let launcher = on_runner(holding_openrouter(), Arc::clone(&leviath), &runner);
    launcher.handle(LauncherCommand::CheckTaskRunner);
    assert!(
        leviath.calls().is_empty(),
        "the start page's check changes nothing"
    );
    runner.set(ready());
    let events = launcher.handle(LauncherCommand::CheckAgain);
    assert_eq!(leviath.calls(), ["share openrouter sk-or-v1-0123456789"]);
    assert_eq!(runner.checks(), 3, "checked, offered, checked again");
    assert_eq!(setup_of(&events).task_runner, ready());
    // A refusal is only logged, and nothing is checked again for it.
    let refusing = Arc::new(FakeLeviath {
        share: Err("lev is gone".into()),
        ..FakeLeviath::default()
    });
    let runner = Runner::new(fresh());
    let launcher = on_runner(holding_openrouter(), Arc::clone(&refusing), &runner);
    launcher.handle(LauncherCommand::CheckAgain);
    assert_eq!(refusing.calls().len(), 1);
    assert_eq!(runner.checks(), 1);
}

#[test]
fn a_lev_too_old_for_provider_settings_is_a_setup_item_until_checked_again() {
    let _trace = tracing_guard();
    let outdated = || LeviathError::Outdated {
        needs: "forget a provider's key".to_string(),
    };
    let leviath = Arc::new(FakeLeviath {
        share: Err(outdated()),
        fill: Err(outdated()),
        prefer: Err(outdated()),
        sign_in: Err(outdated()),
        sign_out: Err(outdated()),
        forget: Err(outdated()),
        ..FakeLeviath::default()
    });
    let runner = Runner::new(fresh());
    let launcher = on_runner(Arc::new(Keys::default()), Arc::clone(&leviath), &runner);
    launcher.handle(LauncherCommand::CheckTaskRunner);
    let events = launcher.handle(store("openrouter"));
    let is_outdated = |events: &[LauncherEvent]| {
        events.iter().any(|event| {
            matches!(
                event,
                LauncherEvent::UserSetup(UserSetup {
                    task_runner: BackendStatus::NeedsAttention { problem, .. },
                    ..
                }) if problem == polywright_core::setup::LEVIATH_OUTDATED
            )
        })
    };
    assert!(is_outdated(&events), "{events:?}");
    let note = stored_problem(KeyStored::Own {
        refused: Some(outdated()),
    });
    assert_eq!(events[1], done("openrouter", Some(&note)));
    // Filling the preference says the same.
    launcher.handle(LauncherCommand::CheckTaskRunner);
    let events = launcher.handle(LauncherCommand::SetDefaultProvider("codex".to_string()));
    assert!(is_outdated(&events), "{events:?}");
    // The start page's check goes back to what Leviath says.
    let events = launcher.handle(LauncherCommand::CheckTaskRunner);
    assert!(!is_outdated(&events));
    // Every other change says how to update, and keeps the setup item.
    let update = commands::outdated_message("forget a provider's key");
    let refusal = |provider: &str| refusal(about(provider), &update);
    for command in [
        LauncherCommand::LetSpecialistsUse("openrouter".to_string()),
        LauncherCommand::SignIn("codex".to_string()),
        LauncherCommand::SignOut("codex".to_string()),
    ] {
        launcher.handle(LauncherCommand::CheckTaskRunner);
        let provider = match &command {
            LauncherCommand::LetSpecialistsUse(id)
            | LauncherCommand::SignIn(id)
            | LauncherCommand::SignOut(id) => id.clone(),
            _ => unreachable!(),
        };
        let events = launcher.handle(command);
        assert!(is_outdated(&events), "{events:?}");
        assert_eq!(events.last(), Some(&refusal(&provider)));
    }
    launcher.handle(LauncherCommand::CheckTaskRunner);
    let events = launcher.handle(LauncherCommand::ForgetKey("openrouter".to_string()));
    assert!(is_outdated(&events), "{events:?}");
    assert_eq!(events[1], done("openrouter", Some(&update)));
}

#[test]
fn taking_a_key_or_sign_in_away_checks_the_task_runner_again() {
    let leviath = Arc::new(FakeLeviath::default());
    let runner = Runner::new(ready());
    let launcher = on_runner(Arc::new(Keys::default()), Arc::clone(&leviath), &runner);
    launcher.handle(LauncherCommand::CheckTaskRunner);
    // Leviath has no provider left once the key is gone.
    runner.set(fresh());
    let events = launcher.handle(LauncherCommand::ForgetKey("openrouter".to_string()));
    assert!(matches!(
        setup_of(&events).task_runner,
        BackendStatus::NeedsProvider { .. }
    ));
    runner.set(ready());
    launcher.handle(LauncherCommand::CheckTaskRunner);
    runner.set(fresh());
    let events = launcher.handle(LauncherCommand::SignOut("codex".to_string()));
    assert!(matches!(
        setup_of(&events).task_runner,
        BackendStatus::NeedsProvider { .. }
    ));
    assert_eq!(runner.checks(), 4);
}

#[test]
fn a_new_key_never_sends_the_old_one_first() {
    let leviath = Arc::new(FakeLeviath::default());
    let runner = Runner::new(fresh());
    let launcher = on_runner(holding_openrouter(), Arc::clone(&leviath), &runner);
    launcher.handle(LauncherCommand::CheckTaskRunner);
    launcher.handle(LauncherCommand::StoreProviderKey {
        provider: "openrouter".to_string(),
        key: Secret::new("sk-or-v1-new0123456789".to_string()),
    });
    assert_eq!(leviath.calls(), ["share openrouter sk-or-v1-new0123456789"]);
    assert_eq!(runner.checks(), 2, "one check at the end");
}

#[test]
fn every_provider_gesture_offers_the_keys_only_polywright_keeps() {
    let leviath = Arc::new(FakeLeviath::default());
    let runner = Runner::new(fresh());
    let launcher = on_runner(holding_openrouter(), Arc::clone(&leviath), &runner);
    launcher.handle(LauncherCommand::CheckTaskRunner);
    launcher.handle(LauncherCommand::SignIn("codex".to_string()));
    launcher.handle(LauncherCommand::LetSpecialistsUse("openrouter".to_string()));
    launcher.handle(LauncherCommand::SetDefaultProvider(
        "openrouter".to_string(),
    ));
    let shared = leviath
        .calls()
        .iter()
        .filter(|call| call.starts_with("share openrouter"))
        .count();
    assert_eq!(shared, 3, "{:?}", leviath.calls());
    assert!(leviath.calls().contains(&"fill openrouter".to_string()));
    // Storing another provider's key offers the rest; never its own twice.
    let leviath = Arc::new(FakeLeviath::default());
    let launcher = on_runner(holding_openrouter(), Arc::clone(&leviath), &runner);
    launcher.handle(LauncherCommand::CheckTaskRunner);
    launcher.handle(store("openrouter"));
    assert_eq!(leviath.calls(), ["share openrouter sk-or-v1-0123456789"]);
}

/// Settings where PolyWright filled the preference with OpenRouter.
fn openrouter_filled() -> Arc<MemorySettingsStore> {
    Arc::new(MemorySettingsStore::with(UserSettings {
        preferred_by_polywright: vec!["openrouter".to_string()],
        ..UserSettings::default()
    }))
}

#[test]
fn a_sign_in_after_a_key_joins_polywright_s_own_preference_without_asking() {
    let leviath = Arc::new(FakeLeviath {
        sign_in: Ok(PreferenceChange::unchanged(ProviderPreference::LeftOut {
            preference: vec!["openrouter".to_string()],
        })),
        prefer: Ok(PreferenceChange {
            standing: preferred(),
            added: vec!["codex".to_string()],
        }),
        ..FakeLeviath::default()
    });
    let settings = openrouter_filled();
    let launcher = checked(
        Arc::new(Keys::default()),
        settings.clone(),
        Arc::clone(&leviath),
    );
    let events = launcher.handle(LauncherCommand::SignIn("codex".to_string()));
    assert_eq!(events.last(), Some(&done("codex", None)));
    assert_eq!(
        leviath.calls(),
        ["sign in codex", "prefer codex after [\"openrouter\"]"]
    );
    assert_eq!(
        settings.load().unwrap().preferred_by_polywright,
        ["openrouter", "codex"]
    );
}

#[test]
fn taking_away_a_provider_polywright_preferred_takes_it_out_of_the_preference() {
    let leviath = Arc::new(FakeLeviath::default());
    let settings = Arc::new(MemorySettingsStore::with(UserSettings {
        preferred_by_polywright: vec!["openrouter".to_string(), "codex".to_string()],
        ..UserSettings::default()
    }));
    let launcher = checked(
        Arc::new(Keys::default()),
        settings.clone(),
        Arc::clone(&leviath),
    );
    launcher.handle(LauncherCommand::ForgetKey("openrouter".to_string()));
    launcher.handle(LauncherCommand::SignOut("codex".to_string()));
    assert_eq!(
        leviath.calls(),
        [
            "forget openrouter",
            "withdraw openrouter openrouter+codex",
            "sign out codex",
            "withdraw codex codex"
        ]
    );
    assert!(settings.load().unwrap().preferred_by_polywright.is_empty());
}

/// A launcher over `settings` and a Leviath that answers `withdraw` to a
/// forgotten OpenRouter key, with the calls it saw.
fn forgetting_openrouter(
    settings: UserSettings,
    withdraw: Withdrawal,
) -> (Vec<String>, UserSettings) {
    let leviath = Arc::new(FakeLeviath {
        withdraw: Ok(withdraw),
        ..FakeLeviath::default()
    });
    let settings = Arc::new(MemorySettingsStore::with(settings));
    let launcher = checked(
        Arc::new(Keys::default()),
        settings.clone(),
        Arc::clone(&leviath),
    );
    launcher.handle(LauncherCommand::ForgetKey("openrouter".to_string()));
    (leviath.calls(), settings.load().unwrap())
}

fn gone_for_good(promoted: Option<&str>) -> Withdrawal {
    Withdrawal {
        removed: true,
        promoted: promoted.map(str::to_string),
    }
}

#[test]
fn a_default_polywright_filled_stays_when_nothing_of_ours_is_left() {
    let filled = UserSettings {
        preferred_by_polywright: vec!["openrouter".to_string()],
        default_filled_by_polywright: Some("openrouter".to_string()),
        ..UserSettings::default()
    };
    let (calls, after) = forgetting_openrouter(filled, gone_for_good(None));
    assert_eq!(
        calls,
        ["forget openrouter", "withdraw openrouter openrouter"]
    );
    assert!(after.preferred_by_polywright.is_empty());
    assert_eq!(
        after.default_filled_by_polywright.as_deref(),
        Some("openrouter"),
        "the record stays, as the default does"
    );
}

#[test]
fn a_promoted_default_is_recorded_as_the_one_polywright_filled() {
    let filled = UserSettings {
        preferred_by_polywright: vec!["openrouter".to_string(), "codex".to_string()],
        default_filled_by_polywright: Some("openrouter".to_string()),
        ..UserSettings::default()
    };
    let (_, after) = forgetting_openrouter(filled, gone_for_good(Some("codex")));
    assert_eq!(after.preferred_by_polywright, ["codex"]);
    assert_eq!(after.default_filled_by_polywright.as_deref(), Some("codex"));
}

#[test]
fn a_default_set_after_polywright_filled_one_is_not_polywright_s_to_move() {
    // PolyWright filled the default with codex; OpenRouter is in its list
    // too. Forgetting OpenRouter's key is told there is no default of its.
    let filled = UserSettings {
        preferred_by_polywright: vec!["codex".to_string(), "openrouter".to_string()],
        default_filled_by_polywright: Some("codex".to_string()),
        ..UserSettings::default()
    };
    let (calls, after) = forgetting_openrouter(filled, gone_for_good(None));
    assert_eq!(calls, ["forget openrouter", "withdraw openrouter -"]);
    assert_eq!(after.preferred_by_polywright, ["codex"]);
    assert_eq!(after.default_filled_by_polywright.as_deref(), Some("codex"));
}

#[test]
fn filling_the_default_is_recorded_when_a_key_is_stored() {
    let leviath = Arc::new(FakeLeviath {
        share: Ok(PreferenceChange {
            standing: ProviderPreference::Preferred { made_default: true },
            added: vec!["openrouter".to_string()],
        }),
        ..FakeLeviath::default()
    });
    let settings = Arc::new(MemorySettingsStore::with(UserSettings::default()));
    let launcher = checked(
        Arc::new(Keys::default()),
        settings.clone(),
        Arc::clone(&leviath),
    );
    launcher.handle(store("openrouter"));
    let after = settings.load().unwrap();
    assert_eq!(after.preferred_by_polywright, ["openrouter"]);
    assert_eq!(
        after.default_filled_by_polywright.as_deref(),
        Some("openrouter")
    );
}

#[test]
fn a_removal_is_judged_by_what_leviath_holds_after_it() {
    let _trace = tracing_guard();
    // Leviath removed the key but could not list the models again, so it
    // answered an error: the provider is gone all the same, and leaves.
    let refreshing = Arc::new(FakeLeviath {
        forget: Err("the key is gone, but Leviath could not list the models again".into()),
        withdraw: Ok(Withdrawal {
            removed: true,
            promoted: Some("codex".to_string()),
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
        Arc::clone(&refreshing),
    );
    launcher.handle(LauncherCommand::ForgetKey("openrouter".to_string()));
    assert_eq!(
        refreshing.calls(),
        ["forget openrouter", "withdraw openrouter openrouter"]
    );
    // The default PolyWright moved to codex is now its own.
    assert_eq!(settings.load().unwrap().preferred_by_polywright, ["codex"]);
    // Still usable (its key from the environment, or a copy Leviath kept):
    // nothing is dropped, whatever the forget answered.
    for forget in [Ok(()), Err("Leviath kept it".into())] {
        let kept = Arc::new(FakeLeviath {
            forget,
            withdraw: Ok(Withdrawal::default()),
            ..FakeLeviath::default()
        });
        let settings = Arc::new(MemorySettingsStore::with(UserSettings {
            preferred_by_polywright: vec!["openrouter".to_string()],
            ..UserSettings::default()
        }));
        let launcher = checked(Arc::new(Keys::default()), settings.clone(), kept);
        launcher.handle(LauncherCommand::ForgetKey("openrouter".to_string()));
        assert_eq!(
            settings.load().unwrap().preferred_by_polywright,
            ["openrouter"]
        );
    }
}
