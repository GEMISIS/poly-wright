use std::panic::{AssertUnwindSafe, catch_unwind};

use super::*;
use crate::blueprints::{InstalledAgent, KeptAgent};
use polywright_testkit::{TempProject, with_silenced_panics};

fn poison<T>(mutex: &Mutex<T>) {
    with_silenced_panics(|| {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let _guard = mutex.lock().unwrap();
            panic!("poison the lock");
        }));
    });
    assert!(mutex.is_poisoned());
}

fn custom() -> UserSettings {
    UserSettings {
        autonomy: AutonomyLevel::Autonomous,
        model: "muse-spark-1.3-contributor".to_string(),
        effort: "high".to_string(),
        projects_folder: Some(PathBuf::from("/work/projects")),
        onboarding: Some(ONBOARDING_VERSION),
        run_without_asking: true,
        panel_storage: PanelStorage::Local,
        commit_landed: true,
        routing: Retired::default(),
        purposes: vec![crate::capability::purposes::Learned {
            model: "foley-forge-2".to_string(),
            serves: vec!["sound_effect".to_string()],
        }],
        limits: [
            (
                "lyria-3-clip-preview".to_string(),
                crate::capability::limits::Observed {
                    seconds: Some(crate::capability::limits::Shortfall {
                        asked: 60.0,
                        made: 30.8,
                        at: chrono::DateTime::parse_from_rfc3339("2026-10-29T10:00:00Z")
                            .unwrap()
                            .to_utc(),
                    }),
                    probe: None,
                },
            ),
            (
                "lyria-002".to_string(),
                crate::capability::limits::Observed {
                    seconds: None,
                    probe: Some(crate::capability::limits::Probe {
                        asked: 2.0,
                        made: 32.5,
                        at: chrono::DateTime::parse_from_rfc3339("2026-10-30T10:00:00Z")
                            .unwrap()
                            .to_utc(),
                    }),
                },
            ),
        ]
        .into(),
        default_provider: "codex".to_string(),
        preferred_by_polywright: vec!["codex".to_string()],
        default_filled_by_polywright: named("codex"),
        installed_agents: [(
            "polywright-coder".to_string(),
            InstalledAgent {
                digest: "d1".to_string(),
                graph: "g1".to_string(),
                version: "0.1.0".to_string(),
                stages: Vec::new(),
            },
        )]
        .into(),
        kept_agents: [(
            "polywright-investigator".to_string(),
            KeptAgent {
                installed: "mine".to_string(),
                shipped: "theirs".to_string(),
            },
        )]
        .into(),
        saved_agents: [(
            "tidy".to_string(),
            crate::saved_agents::SavedAgent {
                digest: "d9".to_string(),
                project: "/work/game".to_string(),
                agent: "tidy".to_string(),
            },
        )]
        .into(),
    }
}

#[test]
fn the_defaults_are_balanced_leviath_and_the_default_model() {
    let settings = UserSettings::default();
    assert_eq!(
        settings,
        UserSettings {
            autonomy: AutonomyLevel::Balanced,
            model: DEFAULT_MODEL.to_string(),
            effort: "low".to_string(),
            projects_folder: None,
            onboarding: None,
            run_without_asking: false,
            panel_storage: PanelStorage::Committed,
            commit_landed: false,
            routing: Retired::default(),
            purposes: Vec::new(),
            limits: Limits::new(),
            default_provider: "openrouter".to_string(),
            preferred_by_polywright: Vec::new(),
            default_filled_by_polywright: None,
            installed_agents: BTreeMap::new(),
            kept_agents: BTreeMap::new(),
            saved_agents: BTreeMap::new(),
        }
    );
}

#[test]
fn a_kept_agent_holds_while_neither_side_changes() {
    let settings = custom();
    assert!(settings.keeps_agent("polywright-investigator", "mine", "theirs"));
    assert!(!settings.keeps_agent("polywright-investigator", "edited", "theirs"));
    assert!(!settings.keeps_agent("polywright-investigator", "mine", "newer"));
    assert!(!settings.keeps_agent("polywright-coder", "mine", "theirs"));
    let text = toml::to_string(&UserSettings::default()).unwrap();
    assert!(!text.contains("installed_agents"), "{text}");
    assert!(!text.contains("kept_agents"), "{text}");
}

#[test]
fn a_legacy_default_model_is_no_override() {
    let legacy: UserSettings = toml::from_str("model = \"muse-spark-1.3\"").unwrap();
    assert_eq!(legacy.model_override(), None);
    let blank = UserSettings {
        model: "  ".to_string(),
        ..UserSettings::default()
    };
    assert_eq!(blank.model_override(), None);
    assert_eq!(override_of(" openai/gpt-4.1 "), Some("openai/gpt-4.1"));
    assert_eq!(override_of(DEFAULT_MODEL), None);
    assert_eq!(
        custom().model_override(),
        Some("muse-spark-1.3-contributor")
    );
}

#[test]
fn the_provider_fields_default_and_round_trip() {
    let old: UserSettings = toml::from_str("autonomy = \"guide_me\"").unwrap();
    assert_eq!(old.default_provider, "openrouter");
    assert!(old.preferred_by_polywright.is_empty());
    assert_eq!(old.default_filled_by_polywright, None, "missing means none");
    let text = toml::to_string(&old).unwrap();
    assert!(!text.contains("preferred_by_polywright"), "{text}");
    assert!(!text.contains("default_filled_by_polywright"), "{text}");
    assert!(!text.contains("default_provider"), "{text}");
    assert!(
        toml::to_string(&custom())
            .unwrap()
            .contains("default_provider = \"codex\"")
    );
    let back: UserSettings = toml::from_str(&toml::to_string(&custom()).unwrap()).unwrap();
    assert_eq!(back, custom());
}

#[test]
fn first_run_setup_is_due_until_this_version_is_finished() {
    assert!(onboarding_due(UserSettings::default().onboarding));
    assert!(onboarding_due(Some(ONBOARDING_VERSION - 1)));
    assert!(!onboarding_due(Some(ONBOARDING_VERSION)));
}

#[test]
fn the_retired_key_source_still_loads_and_is_never_written() {
    let settings: UserSettings =
        toml::from_str("credentials = \"poly_wright\"\nmodel = \"m\"").unwrap();
    assert_eq!(settings.model, "m");
    let text = toml::to_string(&settings).unwrap();
    assert!(!text.contains("credentials"), "{text}");
}

#[test]
fn settings_without_onboarding_leave_it_out_of_the_file() {
    let text = toml::to_string(&UserSettings::default()).unwrap();
    assert!(!text.contains("onboarding"), "{text}");
    let done = UserSettings {
        onboarding: Some(1),
        ..UserSettings::default()
    };
    let text = toml::to_string(&done).unwrap();
    assert!(text.contains("onboarding = 1"), "{text}");
    assert_eq!(toml::from_str::<UserSettings>(&text).unwrap(), done);
}

#[test]
fn the_projects_folder_defaults_to_projects_in_the_home_directory() {
    let home = dirs::home_dir().unwrap();
    assert_eq!(default_projects_folder(), home.join("Projects"));
}

#[test]
fn a_chosen_projects_folder_wins() {
    let sandbox = PathBuf::from("/sandbox/Projects");
    assert_eq!(
        custom().projects_folder_or(sandbox.clone()),
        PathBuf::from("/work/projects")
    );
    assert_eq!(
        UserSettings::default().projects_folder_or(sandbox.clone()),
        sandbox
    );
}

#[test]
fn without_a_home_directory_the_default_folder_is_relative() {
    assert_eq!(projects_folder_in(None), PathBuf::from("Projects"));
    assert_eq!(
        projects_folder_in(Some(PathBuf::from("/home/me"))),
        PathBuf::from("/home/me/Projects")
    );
}

#[test]
fn an_unset_projects_folder_is_not_written() {
    let text = toml::to_string(&UserSettings::default()).unwrap();
    assert!(!text.contains("projects_folder"), "{text}");
    let text = toml::to_string(&custom()).unwrap();
    let back: UserSettings = toml::from_str(&text).unwrap();
    assert_eq!(back, custom());
}

#[test]
fn missing_fields_take_their_defaults() {
    let settings: UserSettings = toml::from_str("").unwrap();
    assert_eq!(settings, UserSettings::default());
    let settings: UserSettings = toml::from_str("autonomy = \"guide_me\"").unwrap();
    assert_eq!(settings.autonomy, AutonomyLevel::GuideMe);
    assert_eq!(settings.model, DEFAULT_MODEL);
    assert!(
        !settings.run_without_asking,
        "off unless the user turns it on"
    );
}

#[test]
fn settings_serialize_in_snake_case() {
    let text = toml::to_string(&custom()).unwrap();
    assert!(text.contains("autonomy = \"autonomous\""), "{text}");
    assert!(text.contains("run_without_asking = true"), "{text}");
    assert!(text.contains("panel_storage = \"local\""), "{text}");
}

#[test]
fn an_observed_limit_is_kept_by_the_bare_model_and_none_is_not_written() {
    // `{model: {seconds: {asked, made, at}}}`, under `limits`; a machine
    // that saw no shortfall writes no table.
    let text = toml::to_string(&custom()).unwrap();
    assert!(
        text.contains("[limits.lyria-3-clip-preview.seconds]\nasked = 60.0\nmade = 30.8\n"),
        "{text}"
    );
    // A measured model's record is its own table, beside a shortfall's.
    assert!(
        text.contains("[limits.lyria-002.probe]\nasked = 2.0\nmade = 32.5\n"),
        "{text}"
    );
    assert!(
        !text.lines().any(|line| line.starts_with("provider")),
        "{text}"
    );
    let text = toml::to_string(&UserSettings::default()).unwrap();
    assert!(!text.contains("limits"), "{text}");
}

#[test]
fn the_default_path_is_in_the_os_config_directory() {
    let path = FileSettingsStore::default_path().unwrap();
    assert_eq!(
        path,
        dirs::config_dir()
            .unwrap()
            .join("dev.polywright.app")
            .join("settings.toml")
    );
}

#[test]
fn a_store_reports_its_path() {
    let store = FileSettingsStore::at(PathBuf::from("x/settings.toml"));
    assert_eq!(store.path(), Path::new("x/settings.toml"));
}

#[test]
fn a_missing_file_loads_the_defaults() {
    let temp = TempProject::new();
    let store = FileSettingsStore::at(temp.path().join("settings.toml"));
    assert_eq!(store.load().unwrap(), UserSettings::default());
    assert!(!store.path().exists(), "loading never creates the file");
}

#[test]
fn saved_settings_load_back_and_create_the_directory() {
    let temp = TempProject::new();
    let path = temp.path().join(CONFIG_DIR_NAME).join(SETTINGS_FILE_NAME);
    let store = FileSettingsStore::at(path.clone());
    store.save(&custom()).unwrap();
    assert_eq!(store.load().unwrap(), custom());

    let mut changed = custom();
    changed.model = "other".to_string();
    store.save(&changed).unwrap();
    assert_eq!(store.load().unwrap(), changed);
    let names: Vec<_> = std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, [SETTINGS_FILE_NAME], "no temporary file is left");
}

#[test]
fn a_file_that_is_not_toml_is_invalid() {
    let temp = TempProject::new().with_file("settings.toml", "autonomy = [");
    let path = temp.path().join("settings.toml");
    let err = FileSettingsStore::at(path.clone()).load().unwrap_err();
    let SettingsError::Invalid {
        path: reported,
        message,
    } = &err
    else {
        unreachable!("{err:?}")
    };
    assert_eq!(reported, &path);
    assert!(!message.is_empty());
    let text = err.to_string();
    assert!(text.contains("is not a valid settings file: "), "{text}");
}

#[test]
fn a_value_of_the_wrong_kind_is_invalid() {
    let temp = TempProject::new().with_file("settings.toml", "autonomy = \"reckless\"");
    let err = FileSettingsStore::at(temp.path().join("settings.toml"))
        .load()
        .unwrap_err();
    assert!(format!("{err:?}").starts_with("Invalid"), "{err:?}");
    assert!(err.to_string().contains("reckless"), "{err}");
}

#[test]
fn an_unreadable_file_is_an_io_error() {
    let temp = TempProject::new().with_dir("settings.toml");
    let err = FileSettingsStore::at(temp.path().join("settings.toml"))
        .load()
        .unwrap_err();
    assert!(format!("{err:?}").starts_with("Io"), "{err:?}");
    assert!(err.to_string().starts_with("could not access "), "{err}");
    assert!(std::error::Error::source(&err).is_some());
}

#[test]
fn an_unwritable_location_is_an_io_error() {
    // The settings directory's place is taken by a file.
    let temp = TempProject::new().with_file("taken", "");
    let store = FileSettingsStore::at(temp.path().join("taken").join("settings.toml"));
    let err = store.save(&custom()).unwrap_err();
    assert!(format!("{err:?}").starts_with("Io"), "{err:?}");
}

#[test]
fn memory_settings_start_at_the_defaults_or_the_given_settings() {
    assert_eq!(
        MemorySettingsStore::default().load().unwrap(),
        UserSettings::default()
    );
    assert_eq!(
        MemorySettingsStore::with(custom()).load().unwrap(),
        custom()
    );
}

#[test]
fn memory_settings_keep_what_is_saved() {
    let store = MemorySettingsStore::default();
    store.save(&custom()).unwrap();
    assert_eq!(store.load().unwrap(), custom());
}

#[test]
fn memory_settings_survive_a_poisoned_lock() {
    let store = MemorySettingsStore::with(custom());
    poison(&store.settings);
    assert_eq!(store.load().unwrap(), custom());
    store.save(&UserSettings::default()).unwrap();
    assert_eq!(store.load().unwrap(), UserSettings::default());
}

#[test]
fn old_routing_rules_are_read_but_never_written_back() {
    let text = r#"
autonomy = "autonomous"

[[routing.rules]]
mime = "audio/*"
direction = "write"
use = "agent"
models = ["google/lyria-002"]
source = "user"
decided_at = "2027-01-15T08:00:00Z"
"#;
    let settings: UserSettings = toml::from_str(text).unwrap();
    assert_eq!(settings.routing.rules.len(), 1);
    assert_eq!(
        settings.routing.rules[0].describe(),
        "audio/* -> google/lyria-002"
    );
    let written = toml::to_string(&settings).unwrap();
    assert!(!written.contains("routing"), "{written}");
}

fn named(provider: &str) -> Option<String> {
    Some(provider.to_string())
}

#[test]
fn filling_the_default_records_the_provider_it_was_filled_with() {
    use crate::setup::ProviderPreference;
    let change = |made_default, added: &[&str]| PreferenceChange {
        standing: ProviderPreference::Preferred { made_default },
        added: added.iter().map(ToString::to_string).collect(),
    };
    let mut settings = UserSettings::default();
    // Joining a preference fills no default.
    assert!(settings.record_change(&change(false, &["codex"])));
    assert_eq!(settings.default_filled_by_polywright, None);
    assert!(!settings.record_change(&change(false, &["codex"])));
    // A first fill records the provider, once.
    assert!(settings.record_change(&change(true, &["codex"])));
    assert_eq!(settings.default_filled_by_polywright, named("codex"));
    assert!(!settings.record_change(&change(true, &["codex"])));
    let written = toml::to_string(&settings).unwrap();
    assert!(
        written.contains("default_filled_by_polywright"),
        "{written}"
    );
    // A later fill (after the first provider went) records the new one.
    assert!(settings.record_change(&change(true, &["openrouter"])));
    assert_eq!(settings.default_filled_by_polywright, named("openrouter"));
    // A fill that added nothing names no provider, so records none.
    let mut settings = UserSettings::default();
    assert!(!settings.record_change(&change(true, &[])));
    assert_eq!(settings.default_filled_by_polywright, None);
}

#[test]
fn only_a_default_polywright_filled_with_the_provider_may_move_with_it() {
    let with = |record: Option<&str>, ours: &[&str]| UserSettings {
        default_filled_by_polywright: record.map(str::to_string),
        preferred_by_polywright: ours.iter().map(ToString::to_string).collect(),
        ..UserSettings::default()
    };
    // Recorded: only that provider's removal moves the default, and only
    // among what PolyWright added.
    let settings = with(Some("openrouter"), &["openrouter", "codex"]);
    assert_eq!(
        settings.own_default_for("openrouter"),
        Some(vec!["openrouter".to_string(), "codex".to_string()])
    );
    assert_eq!(
        settings.own_default_for("codex"),
        None,
        "the user's default"
    );
    // No record (filled before it was kept): a provider PolyWright added
    // is taken as the one it filled the default with.
    let settings = with(None, &["openrouter"]);
    assert!(settings.own_default_for("openrouter").is_some());
    assert_eq!(settings.own_default_for("codex"), None);
    assert_eq!(with(None, &[]).own_default_for("openrouter"), None);
}

#[test]
fn a_withdrawal_is_recorded_in_one_change() {
    let mut settings = UserSettings {
        default_filled_by_polywright: named("openrouter"),
        preferred_by_polywright: vec!["openrouter".to_string(), "codex".to_string()],
        ..UserSettings::default()
    };
    // Gone with nothing to promote: it leaves the list, the record stays.
    let gone = Withdrawal {
        removed: true,
        promoted: None,
    };
    assert!(settings.record_withdrawal("openrouter", &gone));
    assert_eq!(settings.preferred_by_polywright, ["codex"]);
    assert_eq!(settings.default_filled_by_polywright, named("openrouter"));
    assert!(
        !settings.record_withdrawal("openrouter", &gone),
        "nothing new"
    );
    // Still usable: nothing changes.
    assert!(!settings.record_withdrawal("codex", &Withdrawal::default()));
    // Promoted: the default is recorded as the promoted one's.
    let moved = Withdrawal {
        removed: true,
        promoted: named("codex"),
    };
    assert!(settings.record_withdrawal("openrouter", &moved));
    assert_eq!(settings.default_filled_by_polywright, named("codex"));
    assert!(!settings.record_withdrawal("openrouter", &moved));
}

#[test]
fn what_polywright_preferred_is_recorded_once_each() {
    let mut settings = UserSettings::default();
    assert!(!settings.record_preferred(&[]));
    assert!(settings.record_preferred(&["openrouter".to_string()]));
    assert!(!settings.record_preferred(&["openrouter".to_string()]));
    assert!(settings.record_preferred(&["codex".to_string(), "openrouter".to_string()]));
    assert_eq!(settings.preferred_by_polywright, ["openrouter", "codex"]);
    assert!(settings.drop_preferred("openrouter"));
    assert!(!settings.drop_preferred("openrouter"));
    assert_eq!(settings.preferred_by_polywright, ["codex"]);
}
