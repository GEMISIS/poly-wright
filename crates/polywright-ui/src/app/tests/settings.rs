//! The Settings dialog: its sections, autonomy, the key and the model,
//! setup, this project's configuration, and the user's own preferences.

use eframe::egui;
use eframe::egui::accesskit::{Role, Toggled};
use egui_kittest::kittest::{NodeT, Queryable};
use polywright_core::decision::AutonomyLevel;
use polywright_core::manifest::ProjectManifest;
use polywright_core::settings::CredentialSource;
use polywright_core::setup::{BackendStatus, KeyOrigin, SetupReport};
use polywright_core::{Command, Event, Secret, Subject};
use polywright_testkit::tracing_guard;

use super::banners::set_up_but_missing;
use super::{LaunchConfig, Rig, Setup, config, startup_commands, summary};
use crate::screens::settings::{CLOSE, SettingsSection};
use crate::tests::fixtures::ready_report;
use crate::theme::Tone;
use crate::views::settings_view::{
    CHIME, DATA_SHARING_NOTE, DEFAULT_HIDDEN, NO_CONFIG, NOT_A_REPO, PROJECT_LEVEL_NEEDS_STATE,
    SHARE_DATA, SHARE_NOTE, SHOW_DEBUG, WAITING, backend_text, effective_text, level_name,
    origin_text, shares_data,
};

/// A rig with the Settings dialog open at `section`, whose setup report is
/// `report`.
fn settings_with(report: SetupReport, section: SettingsSection) -> Rig {
    let mut rig = Rig::new();
    assert_eq!(rig.commands(), startup_commands(false));
    rig.answer_startup(report, Vec::new());
    rig.emit(Event::ProjectConfig(Some(ProjectManifest::named(
        "todo-web",
    ))));
    rig.emit(Event::SummaryLoaded(Ok(summary(Vec::new(), false))));
    rig.harness.run();
    if rig.has_label(crate::screens::project::drawer::CLOSE) {
        rig.click(crate::screens::project::drawer::CLOSE);
    }
    rig.harness.state_mut().open_settings(Some(section));
    rig.harness.run();
    rig.commands();
    rig
}

/// Whether the choice `name` shows as the current one.
fn chosen(rig: &Rig, name: &str) -> bool {
    rig.control(name).accesskit_node().toggled() == Some(Toggled::True)
}

/// A report whose project has its own level, `level`.
fn own_level(level: AutonomyLevel) -> SetupReport {
    SetupReport {
        autonomy: level,
        autonomy_from_project: true,
        ..ready_report()
    }
}

#[test]
fn the_dialog_lists_its_sections_and_closes() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report(), SettingsSection::General);
    for section in SettingsSection::ALL {
        assert!(rig.has_label(section.label()), "{section:?}");
    }
    rig.click("Setup");
    assert_eq!(rig.app().settings_section(), Some(SettingsSection::Setup));
    rig.click(CLOSE);
    rig.harness.run();
    assert_eq!(rig.app().settings_section(), None);
    rig.harness.state_mut().open_settings(None);
    rig.harness.run();
    assert_eq!(
        rig.app().settings_section(),
        Some(SettingsSection::General),
        "it opens where it starts"
    );
    rig.harness
        .state_mut()
        .open_settings(Some(SettingsSection::Model));
    rig.harness.state_mut().open_settings(None);
    assert_eq!(
        rig.app().settings_section(),
        Some(SettingsSection::Model),
        "and stays where it was"
    );
}

#[test]
fn settings_wait_for_the_report() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.commands();
    rig.harness
        .state_mut()
        .open_settings(Some(SettingsSection::Model));
    rig.harness.run();
    assert!(rig.has_label(WAITING));
}

#[test]
fn the_general_section_sets_the_appearance_and_the_chime() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report(), SettingsSection::General);
    assert!(chosen(&rig, "System"));
    assert!(
        !rig.has_label("Volume"),
        "the volume shows only with the chime on"
    );
    rig.click(CHIME);
    assert!(rig.app().prefs.background_chime);
    assert!(rig.has_label("Volume"));
    rig.click("Light");
    assert_eq!(rig.app().prefs.appearance, crate::theme::Appearance::Light);
}

#[test]
fn the_advanced_section_shows_the_debug_window_and_the_task_runner() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        tofu: true,
        ..Setup::default()
    }
    .build()
    .loaded();
    rig.harness
        .state_mut()
        .open_settings(Some(SettingsSection::Advanced));
    rig.harness.run();
    assert!(rig.has_label("Task runner: Leviath, lev 0.6.4"));
    rig.click(SHOW_DEBUG);
    assert!(rig.app().prefs.debug_window);
}

#[test]
fn the_start_page_offers_only_the_user_s_own_sections() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        config: LaunchConfig {
            project: None,
            ..config()
        },
        ..Setup::default()
    }
    .build();
    rig.harness
        .state_mut()
        .open_settings(Some(SettingsSection::Model));
    rig.harness.run();
    assert!(rig.has_label("General"));
    assert!(rig.has_label("Advanced"));
    assert!(!rig.has_label("Model"), "no project, no model section");
    assert!(rig.has_label(CHIME), "it fell back to General");
    rig.click("Advanced");
    assert!(rig.has_label(SHOW_DEBUG));
    assert!(!rig.has_label_containing("Task runner:"));
}

#[test]
fn autonomy_shows_the_level_in_effect_from_the_report() {
    let _trace = tracing_guard();
    let rig = settings_with(ready_report(), SettingsSection::Decisions);
    assert!(rig.has_label("In effect: Balanced (your default)"));
    assert!(chosen(&rig, "This project: Use my default"));
    assert!(chosen(&rig, "Your default: Balanced"));
    assert!(!chosen(&rig, "Your default: Guide me"));
    assert!(!rig.has_label(DEFAULT_HIDDEN));
    assert!(rig.has_label_containing("Guide me: Asks before every decision"));

    let own = settings_with(
        own_level(AutonomyLevel::Autonomous),
        SettingsSection::Decisions,
    );
    assert!(own.has_label("In effect: Autonomous (this project's own level)"));
    assert!(chosen(&own, "This project: Autonomous"));
    assert!(!chosen(&own, "This project: Use my default"));
    assert!(own.has_label(DEFAULT_HIDDEN));
}

#[test]
fn the_default_level_is_sent_and_shown_once_the_report_says_so() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report(), SettingsSection::Decisions);
    rig.click("Your default: Balanced");
    assert!(rig.commands().is_empty(), "already the default");
    rig.click("Your default: Guide me");
    assert_eq!(
        rig.commands(),
        [Command::SetAutonomy(AutonomyLevel::GuideMe)]
    );
    assert!(rig.has_label("Saving…"));
    assert!(chosen(&rig, "Your default: Balanced"), "the report decides");

    rig.emit(Event::Setup(SetupReport {
        autonomy: AutonomyLevel::GuideMe,
        ..ready_report()
    }));
    rig.harness.run();
    assert!(!rig.has_label("Saving…"));
    assert!(chosen(&rig, "Your default: Guide me"));
}

#[test]
fn the_project_s_own_level_is_set_and_cleared() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report(), SettingsSection::Decisions);
    rig.click("This project: Use my default");
    assert!(rig.commands().is_empty(), "already following the default");
    rig.click("This project: Autonomous");
    assert_eq!(
        rig.commands(),
        [Command::SetProjectAutonomy(Some(AutonomyLevel::Autonomous))]
    );
    rig.emit(Event::Setup(own_level(AutonomyLevel::Autonomous)));
    rig.harness.run();
    rig.click("This project: Autonomous");
    assert!(rig.commands().is_empty(), "already the project's level");
    rig.click("This project: Use my default");
    assert_eq!(rig.commands(), [Command::SetProjectAutonomy(None)]);
}

#[test]
fn a_project_without_state_cannot_have_its_own_level_yet() {
    let _trace = tracing_guard();
    let mut rig = settings_with(
        SetupReport {
            project_state: false,
            ..ready_report()
        },
        SettingsSection::Decisions,
    );
    assert!(rig.has_label(PROJECT_LEVEL_NEEDS_STATE));
    rig.click("This project: Guide me");
    assert!(
        !rig.commands()
            .contains(&Command::SetProjectAutonomy(Some(AutonomyLevel::GuideMe))),
        "disabled"
    );
}

#[test]
fn levels_read_naturally() {
    assert_eq!(level_name(AutonomyLevel::Autonomous), "Autonomous");
    assert_eq!(
        effective_text(&own_level(AutonomyLevel::GuideMe)),
        "In effect: Guide me (this project's own level)"
    );
}

#[test]
fn a_refused_setting_clears_saving_and_says_why_until_the_next_try() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report(), SettingsSection::Decisions);
    rig.click("Your default: Autonomous");
    rig.commands();
    rig.emit(Event::Refused {
        subject: Subject::Settings,
        message: "Could not save your settings: disk full.".to_string(),
    });
    rig.emit(Event::Setup(ready_report()));
    rig.harness.run();
    assert!(!rig.has_label("Saving…"));
    assert!(rig.has_label("Could not save your settings: disk full."));
    assert!(rig.played().is_empty());
    rig.click("Your default: Autonomous");
    assert_eq!(
        rig.commands(),
        [Command::SetAutonomy(AutonomyLevel::Autonomous)]
    );
    assert!(!rig.has_label("Could not save your settings: disk full."));
}

#[test]
fn the_key_source_switches_only_when_it_changes() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report(), SettingsSection::Model);
    assert!(rig.has_label("Connected"));
    rig.click("Details");
    assert!(rig.has_label("Found in Leviath's credential store item"));
    rig.reveal_and_click("Shared with specialists (default)");
    assert!(rig.commands().is_empty(), "already the source");
    rig.reveal_and_click("Separate PolyWright key");
    assert_eq!(
        rig.commands(),
        [Command::SetCredentialSource(CredentialSource::PolyWright)]
    );
}

#[test]
fn a_key_is_saved_masked_shared_only_when_ticked_and_cleared() {
    let _trace = tracing_guard();
    let mut rig = settings_with(set_up_but_missing(), SettingsSection::Model);
    assert!(rig.has_label("Not connected"));
    rig.click("Details");
    assert!(rig.has_label("No key found"));
    assert!(rig.has_label("Store a key in Settings."));
    rig.click("What this changes");
    assert!(rig.has_label(SHARE_NOTE));
    rig.type_into(Role::PasswordInput, "API key", " sk-secret ");
    assert!(!rig.has_label_containing("sk-secret"), "masked");
    rig.reveal_and_click("Also use this key for specialists");
    rig.reveal_and_click("Save key");
    assert_eq!(
        rig.commands(),
        [Command::StoreApiKey {
            key: Secret::new("sk-secret".to_string()),
            share_with_leviath: true,
        }]
    );
    assert!(rig.has_label("Saving the key…"));
    assert!(rig.project_screen().ui_state.api_key.is_empty());
    assert!(!rig.project_screen().ui_state.share_key);

    rig.emit(Event::Setup(ready_report()));
    rig.harness.run();
    assert!(!rig.has_label("Saving the key…"));
}

#[test]
fn the_model_is_edited_and_saved() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report(), SettingsSection::Model);
    rig.type_into(Role::TextInput, "Model", "-pro");
    rig.reveal_and_click("Save model");
    assert_eq!(
        rig.commands(),
        [Command::SetModel {
            model: "muse-spark-1.3-pro".to_string(),
            allow_data_sharing: false,
        }]
    );
    assert!(!rig.has_label(DATA_SHARING_NOTE));
    assert_eq!(
        rig.project_screen().ui_state.model_draft.as_deref(),
        Some("muse-spark-1.3-pro"),
        "the edit stays until the report catches up"
    );
    rig.emit(Event::Setup(SetupReport {
        model: "muse-spark-1.3-pro".to_string(),
        ..ready_report()
    }));
    rig.harness.run();
    assert_eq!(rig.project_screen().ui_state.model_draft, None);
}

#[test]
fn a_model_that_trains_on_your_data_is_used_only_after_a_confirmation() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report(), SettingsSection::Model);
    rig.type_into(Role::TextInput, "Model", "-contributor");
    rig.reveal_and_click("Save model");
    assert!(rig.commands().is_empty(), "not before the confirmation");
    assert!(rig.has_label(DATA_SHARING_NOTE));
    assert!(!rig.has_label("Save model"));
    rig.reveal_and_click("Cancel");
    assert!(rig.commands().is_empty());
    assert!(!rig.has_label(DATA_SHARING_NOTE));

    rig.reveal_and_click("Save model");
    rig.reveal_and_click(SHARE_DATA);
    assert_eq!(
        rig.commands(),
        [Command::SetModel {
            model: "muse-spark-1.3-contributor".to_string(),
            allow_data_sharing: true,
        }]
    );
    assert!(rig.has_label("Save model"));
}

#[test]
fn only_contributor_models_share_data() {
    assert!(shares_data("muse-spark-1.3-contributor"));
    assert!(!shares_data("muse-spark-1.3"));
}

#[test]
fn the_task_runner_s_state_is_shown_with_its_remedy_and_can_be_checked_again() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report(), SettingsSection::Setup);
    assert!(rig.has_label("Ready"));
    rig.reveal_and_click("Check again");
    assert_eq!(rig.commands(), [Command::LoadSetup]);

    rig.emit(Event::Setup(SetupReport {
        backend: BackendStatus::NeedsAttention {
            problem: "An older daemon is running.".to_string(),
            remedy: "Restart it with lev daemon restart.".to_string(),
        },
        ..ready_report()
    }));
    rig.harness.run();
    assert!(rig.has_label("Needs attention"));
    rig.click("Details");
    assert!(rig.has_label("An older daemon is running. Restart it with lev daemon restart."));

    assert_eq!(backend_text(&BackendStatus::Unknown).2, Tone::Neutral);
    assert_eq!(
        backend_text(&BackendStatus::NotInstalled {
            hint: "brew install lev".to_string()
        }),
        (
            "Not installed".to_string(),
            Some("brew install lev".to_string()),
            Tone::Warning
        )
    );
}

#[test]
fn git_is_initialized_only_after_a_confirmation() {
    let _trace = tracing_guard();
    let note = "This folder is inside the repository at /code.";
    let mut rig = settings_with(
        SetupReport {
            git_note: Some(note.to_string()),
            ..set_up_but_missing()
        },
        SettingsSection::Setup,
    );
    assert!(rig.has_label(NOT_A_REPO));
    assert!(rig.has_label(note));
    rig.reveal_and_click("Make it a repository…");
    assert!(rig.has_label("Runs git init here and commits everything in the folder."));
    rig.reveal_and_click("Cancel");
    rig.reveal_and_click("Make it a repository…");
    rig.reveal_and_click("Confirm");
    assert_eq!(rig.commands(), [Command::InitGit]);
    assert!(rig.has_label("Making it a repository…"));
    rig.emit(Event::Refused {
        subject: Subject::Settings,
        message: "git is not installed.".to_string(),
    });
    rig.harness.run();
    assert!(rig.has_label("git is not installed."));
    assert!(rig.has_label("Make it a repository…"));
}

#[test]
fn project_state_can_be_set_up_from_settings() {
    let _trace = tracing_guard();
    let mut rig = settings_with(
        SetupReport {
            project_state: false,
            ..ready_report()
        },
        SettingsSection::Setup,
    );
    assert!(rig.has_label("Not set up"));
    rig.reveal_and_click("Set up project");
    assert_eq!(rig.commands(), [Command::InitProjectState]);
    assert!(rig.has_label("Setting up the project…"));
    let ready = settings_with(ready_report(), SettingsSection::Setup);
    assert!(ready.has_label("Saved with the project"));
}

#[test]
fn this_project_s_configuration_is_edited_and_saved() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report(), SettingsSection::Project);
    assert!(
        rig.control("Save").accesskit_node().is_disabled(),
        "nothing changed"
    );
    rig.type_into(
        Role::MultilineTextInput,
        "Project description",
        "A todo app.",
    );
    rig.type_into(Role::TextInput, "Project kind", "web app");
    rig.type_into(Role::TextInput, "Project stack", "html, , js");
    rig.reveal_and_click("Save");
    let saved = ProjectManifest {
        description: "A todo app.".to_string(),
        kind: Some("web app".to_string()),
        stack: vec!["html".to_string(), "js".to_string()],
        ..ProjectManifest::named("todo-web")
    };
    assert_eq!(rig.commands(), [Command::SaveProjectConfig(saved.clone())]);
    rig.emit(Event::Refused {
        subject: Subject::Settings,
        message: "The project folder is read-only.".to_string(),
    });
    rig.harness.run();
    assert!(rig.has_label("The project folder is read-only."));
    rig.emit(Event::ProjectConfig(Some(saved)));
    rig.emit(Event::Setup(ready_report()));
    rig.harness.run();
    assert!(rig.has_label("Saved with the project"));
    assert!(rig.has_label("web app · html, js"), "the toolbar shows it");
}

#[test]
fn a_project_needs_a_name_and_a_setup_to_be_configured() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report(), SettingsSection::Project);
    let name = rig
        .harness
        .get_by_role_and_label(Role::TextInput, "Project name");
    name.focus();
    for _ in 0..8 {
        rig.harness.key_press(egui::Key::Backspace);
    }
    rig.harness.run();
    assert!(
        rig.control("Save").accesskit_node().is_disabled(),
        "no name"
    );
    rig.emit(Event::ProjectConfig(None));
    rig.harness.run();
    assert!(rig.has_label(NO_CONFIG));
}

#[test]
fn every_key_origin_reads_naturally() {
    assert_eq!(
        origin_text(Some(&KeyOrigin::PolyWrightKeychain)),
        "Found in PolyWright's credential store item"
    );
    assert_eq!(
        origin_text(Some(&KeyOrigin::Environment("META_AI_API_KEY".to_string()))),
        "Found in the environment variable META_AI_API_KEY"
    );
    assert_eq!(origin_text(None), "No key found");
}
