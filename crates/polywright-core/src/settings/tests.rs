use std::panic::{AssertUnwindSafe, catch_unwind};

use super::*;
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
        credentials: CredentialSource::PolyWright,
        model: "muse-spark-1.3-contributor".to_string(),
        effort: "high".to_string(),
        projects_folder: Some(PathBuf::from("/work/projects")),
        onboarding: Some(ONBOARDING_VERSION),
        run_without_asking: true,
        panel_storage: PanelStorage::Local,
        commit_landed: true,
        deeper_model: true,
        routing: MediaRouting {
            unfit: Vec::new(),
            rules: vec![crate::capability::routing::RouteRule {
                purpose: None,
                mime: "video/*".to_string(),
                direction: crate::capability::Direction::Write,
                scope: crate::capability::resolve::Scope::Agent,
                models: vec!["google/veo-3.1-fast".to_string()],
                source: crate::capability::routing::RuleSource::User,
                reason: String::new(),
                decided_at: chrono::DateTime::from_timestamp(1_800_000_000, 0).unwrap(),
            }],
        },
    }
}

#[test]
fn the_defaults_are_balanced_leviath_and_the_default_model() {
    let settings = UserSettings::default();
    assert_eq!(
        settings,
        UserSettings {
            autonomy: AutonomyLevel::Balanced,
            credentials: CredentialSource::Leviath,
            model: DEFAULT_MODEL.to_string(),
            effort: "low".to_string(),
            projects_folder: None,
            onboarding: None,
            run_without_asking: false,
            panel_storage: PanelStorage::Committed,
            commit_landed: false,
            deeper_model: false,
            routing: MediaRouting::default(),
        }
    );
}

#[test]
fn first_run_setup_is_due_until_this_version_is_finished() {
    assert!(onboarding_due(UserSettings::default().onboarding));
    assert!(onboarding_due(Some(ONBOARDING_VERSION - 1)));
    assert!(!onboarding_due(Some(ONBOARDING_VERSION)));
}

#[test]
fn a_stored_key_moves_the_source_to_polywright() {
    let mut settings = UserSettings::default();
    assert_eq!(settings.credentials, CredentialSource::Leviath);
    assert!(settings.use_own_key());
    assert_eq!(settings.credentials, CredentialSource::PolyWright);
    assert!(!settings.use_own_key());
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
fn the_deeper_model_is_off_until_the_user_turns_it_on_and_then_kept() {
    assert!(!UserSettings::default().deeper_model);
    let settings: UserSettings = toml::from_str("deeper_model = true").unwrap();
    assert!(settings.deeper_model);
    let text = toml::to_string(&settings).unwrap();
    assert!(text.contains("deeper_model = true"), "{text}");
}

#[test]
fn settings_serialize_in_snake_case() {
    let text = toml::to_string(&custom()).unwrap();
    assert!(text.contains("autonomy = \"autonomous\""), "{text}");
    assert!(text.contains("credentials = \"poly_wright\""), "{text}");
    assert!(text.contains("run_without_asking = true"), "{text}");
    assert!(text.contains("panel_storage = \"local\""), "{text}");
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
