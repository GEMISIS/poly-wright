//! The Settings dialog: its sections, the user's own preferences, the key
//! and the model, autonomy, this project's configuration and Advanced.

use eframe::egui;
use eframe::egui::accesskit::{Role, Toggled};
use egui_kittest::kittest::{NodeT, Queryable};
use polywright_audio::Cue;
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
use crate::views::settings_view::advanced::{RUNNER, SHOW_DEBUG, location_text, runner_text};
use crate::views::settings_view::autonomy::{
    INTRO, PROJECT_LINK, effective_text, layer_hint, level_name,
};
use crate::views::settings_view::general::CHIME;
use crate::views::settings_view::model::{
    DATA_SHARING_NOTE, REPLACE_KEY, SHARE_DATA, SHARE_NOTE, origin_text, shares_data,
};
use crate::views::settings_view::project::{FOLLOW_DEFAULT, NO_CONFIG};
use crate::views::settings_view::{Field, FieldStatus, SettingsUi, WAITING};

/// A rig with the Settings dialog open at `section`, whose setup report is
/// `report`.
pub(crate) fn settings_with(report: SetupReport, section: SettingsSection) -> Rig {
    settings_in(Setup::default(), report, section)
}

/// [`settings_with`] in the window `setup` builds.
fn settings_in(setup: Setup, report: SetupReport, section: SettingsSection) -> Rig {
    let mut rig = setup.build();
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
fn a_confirmation_in_settings_stays_inside_the_sheet_and_off_its_own_button() {
    let _trace = tracing_guard();
    for size in [egui::vec2(1280.0, 800.0), egui::vec2(960.0, 620.0)] {
        let setup = Setup {
            size,
            ..Setup::default()
        };
        let mut rig = settings_in(setup, ready_report(), SettingsSection::Model);
        rig.type_into(Role::TextInput, "Model", "-contributor");
        let save = rig.control("Save model").rect();
        rig.reveal_and_click("Save model");
        rig.harness.run();
        let popover = rig.control(SHARE_DATA).rect();
        let note = rig.harness.get_by_label(DATA_SHARING_NOTE).rect();
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let sheet = egui::Rect::from_center_size(window.center(), crate::screens::settings::SIZE);
        assert!(sheet.contains_rect(popover), "{popover:?} in {sheet:?}");
        assert!(sheet.contains_rect(note), "{note:?} in {sheet:?}");
        let title = rig
            .harness
            .get_by_label("Use a model that trains on your data?");
        let whole = title.rect().union(popover);
        assert!(!whole.intersects(save), "{whole:?} covers {save:?}");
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
fn settings_close_with_their_own_control_on_every_platform() {
    let _trace = tracing_guard();
    for os in super::about::PLATFORMS {
        let mut rig = super::about::rig_on(os);
        rig.harness.state_mut().open_settings(None);
        rig.harness.run();
        assert!(rig.app().settings_section().is_some(), "{os:?}");
        rig.control(CLOSE).click();
        rig.harness.run();
        assert_eq!(rig.app().settings_section(), None, "{os:?}");
    }
}

#[test]
fn a_click_outside_settings_closes_them() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report(), SettingsSection::General);
    super::about::click_at(&mut rig, eframe::egui::pos2(20.0, 780.0));
    assert_eq!(rig.app().settings_section(), None);
}

#[test]
fn settings_wait_for_the_report() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.commands();
    for section in [SettingsSection::Model, SettingsSection::Decisions] {
        rig.harness.state_mut().open_settings(Some(section));
        rig.harness.run();
        assert!(rig.has_label(WAITING), "{section:?}");
    }
}

#[test]
fn the_general_section_sets_the_appearance_and_the_chime() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report(), SettingsSection::General);
    assert!(chosen(&rig, "System"));
    assert!(rig.has_label("Follows your system’s light or dark setting."));
    assert!(
        !rig.has_label("Volume"),
        "the volume shows only with the chime on"
    );
    rig.click(CHIME);
    assert!(rig.app().prefs.background_chime);
    assert!(rig.has_label("Volume"));
    rig.click("Light");
    assert_eq!(rig.app().prefs.appearance, crate::theme::Appearance::Light);
    assert!(rig.has_label("Stays this way whatever the system does."));
}

#[test]
fn notifications_are_on_until_the_user_turns_them_off() {
    use crate::views::settings_view::notifications::{NOTIFY, NOTIFY_NOTE};
    let _trace = tracing_guard();
    // In a project window.
    let mut rig = settings_with(ready_report(), SettingsSection::Notifications);
    assert!(rig.app().prefs.notify);
    assert!(rig.has_label(NOTIFY_NOTE));
    rig.click(NOTIFY);
    assert!(!rig.app().prefs.notify);
    // On the start page too: it is the user's own.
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
        .open_settings(Some(SettingsSection::Notifications));
    rig.harness.run();
    assert!(rig.has_label(NOTIFY));
    rig.click(NOTIFY);
    assert!(!rig.app().prefs.notify);
}

#[test]
fn the_advanced_section_shows_debugging_timing_cues_the_task_runner_and_storage() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        tofu: true,
        ..Setup::default()
    }
    .build()
    .loaded();
    rig.harness.state_mut().stats.record(Some(0.2));
    rig.harness.state_mut().stats.record(Some(0.004));
    rig.harness.state_mut().stats.record(Some(0.020));
    rig.harness
        .state_mut()
        .open_settings(Some(SettingsSection::Advanced));
    rig.harness.run();
    assert!(rig.has_label("Frames sampled: 2"));
    assert!(rig.has_label(RUNNER));
    assert!(rig.has_label("Ready, lev 0.6.4"));
    rig.reveal_and_click("Check again");
    assert_eq!(rig.commands(), [Command::LoadSetup]);
    rig.reveal_and_click(&format!("Play {}", Cue::Done.label()));
    rig.harness.run();
    assert_eq!(rig.played(), [Cue::Done], "auditioned, whatever the chime");
    rig.reveal_and_click(SHOW_DEBUG);
    assert!(rig.app().prefs.debug_window);
}

#[test]
fn advanced_explains_a_task_runner_that_needs_attention() {
    let _trace = tracing_guard();
    let problem = "An older daemon is running.";
    let mut rig = settings_with(
        SetupReport {
            backend: BackendStatus::NeedsAttention {
                problem: problem.to_string(),
                remedy: "Restart it.".to_string(),
            },
            ..ready_report()
        },
        SettingsSection::Advanced,
    );
    assert!(rig.has_label("Needs attention"));
    let before = rig.label_count("An older daemon is running. Restart it.");
    rig.harness
        .query_all_by_label("Details")
        .last()
        .expect("the task runner's details")
        .click_accesskit();
    rig.harness.run();
    assert_eq!(
        rig.label_count("An older daemon is running. Restart it."),
        before + 1
    );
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
    assert!(rig.has_label_containing("No frame times yet."));
    assert!(rig.has_label("Open a project to see the task runner’s details."));
    assert!(!rig.has_label(RUNNER));
}

#[test]
fn the_default_level_is_explained_sent_and_shown_saved_once_the_report_says_so() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report(), SettingsSection::Decisions);
    assert!(rig.has_label(INTRO));
    assert!(rig.has_label("In effect: Balanced (your default)"));
    assert!(chosen(&rig, "Your default: Balanced"));
    assert!(!chosen(&rig, "Your default: Guide me"));
    assert!(rig.has_label_containing("Asks before every decision"));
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
        default_autonomy: AutonomyLevel::GuideMe,
        ..ready_report()
    }));
    rig.harness.run();
    assert!(!rig.has_label("Saving…"));
    assert!(rig.has_label("Saved"));
    assert!(chosen(&rig, "Your default: Guide me"));
}

#[test]
fn a_project_with_its_own_level_says_so_and_links_to_it() {
    let _trace = tracing_guard();
    let mut rig = settings_with(
        own_level(AutonomyLevel::Autonomous),
        SettingsSection::Decisions,
    );
    assert!(rig.has_label("In effect: Autonomous (set for this project)"));
    assert!(rig.has_label_containing("This project has its own level, Autonomous."));
    // The user's default still shows chosen: it applies to other projects.
    assert!(chosen(&rig, "Your default: Balanced"));
    assert!(!chosen(&rig, "Your default: Autonomous"));
    rig.reveal_and_click(PROJECT_LINK);
    rig.harness.run();
    assert_eq!(rig.app().settings_section(), Some(SettingsSection::Project));
}

#[test]
fn a_refused_setting_says_why_and_is_not_shown_saved() {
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
    assert!(!rig.has_label("Saved"));
    assert!(rig.has_label("Could not save your settings: disk full."));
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
    rig.reveal_and_click("Shared with specialists");
    assert!(rig.commands().is_empty(), "already the source");
    rig.reveal_and_click("PolyWright only");
    assert_eq!(
        rig.commands(),
        [Command::SetCredentialSource(CredentialSource::PolyWright)]
    );
    assert!(rig.has_label("Saving…"));
}

#[test]
fn a_missing_key_is_asked_for_saved_masked_and_shared_only_when_ticked() {
    let _trace = tracing_guard();
    let mut rig = settings_with(set_up_but_missing(), SettingsSection::Model);
    assert!(rig.has_label("Not connected"));
    assert!(!rig.has_label(REPLACE_KEY), "the form is already open");
    rig.click("Details");
    assert!(rig.has_label("No key found"));
    assert!(rig.has_label("Store a key in Settings."));
    assert!(!rig.has_label("Cancel"), "nothing to go back to");
    assert!(
        rig.control("Save key").accesskit_node().is_disabled(),
        "no key yet"
    );
    rig.type_into(Role::PasswordInput, "API key", " sk-secret ");
    assert!(!rig.has_label_containing("sk-secret"), "masked");
    rig.reveal_and_click("Also use this key for specialists");
    rig.harness
        .query_all_by_label("Details")
        .last()
        .expect("the sharing details")
        .click();
    rig.harness.run();
    assert!(rig.has_label(SHARE_NOTE));
    rig.reveal_and_click("Save key");
    assert_eq!(
        rig.commands(),
        [Command::StoreApiKey {
            key: Secret::new("sk-secret".to_string()),
            share_with_leviath: true,
        }]
    );
    assert!(rig.project_screen().ui_state.api_key.is_empty());
    assert!(!rig.project_screen().ui_state.share_key);
    assert!(rig.has_label("Saving…"));

    rig.emit(Event::Setup(ready_report()));
    rig.harness.run();
    assert!(rig.has_label("Saved"));
    assert!(rig.has_label("Connected"));
}

#[test]
fn a_connected_key_is_replaced_from_a_form_that_can_be_cancelled() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report(), SettingsSection::Model);
    assert!(!rig.has_label("Save key"));
    rig.click(REPLACE_KEY);
    rig.harness.run();
    rig.type_into(Role::PasswordInput, "API key", "sk-new");
    rig.reveal_and_click("Cancel");
    rig.harness.run();
    assert!(!rig.has_label("Save key"));
    assert!(rig.project_screen().ui_state.api_key.is_empty());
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
    assert!(rig.has_label("Saved"));
}

#[test]
fn a_model_that_trains_on_your_data_is_used_only_after_a_confirmation() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report(), SettingsSection::Model);
    rig.type_into(Role::TextInput, "Model", "-contributor");
    assert!(rig.has_label("trains on your data"));
    rig.reveal_and_click("Save model");
    rig.harness.run();
    assert!(rig.commands().is_empty(), "not before the confirmation");
    assert!(rig.has_label(DATA_SHARING_NOTE));
    rig.reveal_and_click("Cancel");
    rig.harness.run();
    assert!(rig.commands().is_empty());
    assert!(!rig.has_label(DATA_SHARING_NOTE));
    assert_eq!(rig.project_screen().ui_state.confirm, None);

    rig.reveal_and_click("Save model");
    rig.harness.run();
    rig.reveal_and_click(SHARE_DATA);
    assert_eq!(
        rig.commands(),
        [Command::SetModel {
            model: "muse-spark-1.3-contributor".to_string(),
            allow_data_sharing: true,
        }]
    );
    rig.harness.run();
    assert!(!rig.has_label(DATA_SHARING_NOTE));
}

#[test]
fn this_project_s_configuration_is_edited_and_saved_with_its_own_level() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report(), SettingsSection::Project);
    assert!(
        rig.control("Save").accesskit_node().is_disabled(),
        "nothing changed"
    );
    assert!(rig.has_label("Using your default (Balanced)"));
    assert!(chosen(&rig, FOLLOW_DEFAULT));
    assert!(rig.has_label("Separate with commas."));
    rig.type_into(
        Role::MultilineTextInput,
        "Project description",
        "A todo app.",
    );
    rig.type_into(Role::TextInput, "Project kind", "web app");
    rig.type_into(Role::TextInput, "Project tools", "html, , js");
    assert!(rig.has_label("html"), "the tools as tags");
    rig.reveal_and_click("Guide me");
    assert!(rig.has_label("Set for this project"));
    rig.reveal_and_click("Save");
    let mut saved = ProjectManifest {
        description: "A todo app.".to_string(),
        kind: Some("web app".to_string()),
        tools: vec!["html".to_string(), "js".to_string()],
        ..ProjectManifest::named("todo-web")
    };
    saved.preferences.autonomy = Some(AutonomyLevel::GuideMe);
    assert_eq!(rig.commands(), [Command::SaveProjectConfig(saved.clone())]);
    rig.emit(Event::Refused {
        subject: Subject::Settings,
        message: "The project folder is read-only.".to_string(),
    });
    rig.harness.run();
    assert!(rig.has_label("The project folder is read-only."));
    rig.reveal_and_click("Save");
    rig.commands();
    rig.emit(Event::ProjectConfig(Some(saved)));
    rig.emit(Event::Setup(own_level(AutonomyLevel::GuideMe)));
    rig.harness.run();
    assert!(rig.has_label("Saved with the project"));
    assert!(rig.has_label("Saved"));
    assert!(rig.has_label("web app · html, js"), "the toolbar shows it");
    assert!(chosen(&rig, "Guide me"));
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
fn a_field_settles_saved_or_refused_and_saved_fades() {
    let mut ui = SettingsUi::default();
    let mut setup = crate::model::setup::SetupState::default();
    ui.settle(&setup, 0.0);
    assert_eq!(ui.status(Field::Model, 0.0), FieldStatus::Idle);
    ui.sent(Field::Model);
    setup.saving = true;
    ui.settle(&setup, 1.0);
    assert_eq!(ui.status(Field::Model, 1.0), FieldStatus::Saving);
    setup.saving = false;
    ui.settle(&setup, 2.0);
    assert_eq!(ui.status(Field::Model, 2.0), FieldStatus::Saved);
    assert_eq!(ui.status(Field::Key, 2.0), FieldStatus::Idle);
    assert_eq!(ui.status(Field::Model, 9.0), FieldStatus::Idle, "faded");
    ui.sent(Field::Key);
    setup.refusal = Some("No.".to_string());
    ui.settle(&setup, 3.0);
    assert_eq!(ui.status(Field::Key, 3.0), FieldStatus::Idle);
}

#[test]
fn words_for_levels_layers_keys_runners_and_places() {
    assert_eq!(level_name(AutonomyLevel::Autonomous), "Autonomous");
    assert_eq!(
        effective_text(&own_level(AutonomyLevel::GuideMe)),
        "In effect: Guide me (set for this project)"
    );
    assert_eq!(layer_hint(None, None), "Using your default");
    assert_eq!(
        layer_hint(Some(AutonomyLevel::GuideMe), Some(AutonomyLevel::Balanced)),
        "Set for this project"
    );
    assert_eq!(
        origin_text(Some(&KeyOrigin::LeviathFile)),
        "Found in Leviath's credentials file"
    );
    assert_eq!(
        origin_text(Some(&KeyOrigin::PolyWrightKeychain)),
        "Found in PolyWright's credential store item"
    );
    assert_eq!(
        origin_text(Some(&KeyOrigin::Environment("META_AI_API_KEY".to_string()))),
        "Found in the environment variable META_AI_API_KEY"
    );
    assert!(shares_data("muse-spark-1.3-contributor"));
    assert!(!shares_data("muse-spark-1.3"));
    assert_eq!(runner_text(&BackendStatus::Unknown).2, Tone::Neutral);
    assert_eq!(
        runner_text(&BackendStatus::NotInstalled {
            hint: "brew install lev".to_string()
        }),
        (
            "Not installed".to_string(),
            Some("brew install lev".to_string()),
            Tone::Warning
        )
    );
    assert_eq!(location_text(None), "Not available on this system");
    assert_eq!(location_text(Some(std::path::Path::new("/a/b"))), "/a/b");
}

#[test]
fn committing_landed_tasks_is_offered_with_its_repository_and_off_by_default() {
    use crate::views::settings_view::workspace::{COMMIT_LANDED, COMMIT_LANDED_NOTE};
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report(), SettingsSection::Workspace);
    assert!(rig.has_label(COMMIT_LANDED_NOTE));
    assert_eq!(
        rig.control(COMMIT_LANDED).accesskit_node().toggled(),
        Some(Toggled::False)
    );
    rig.click(COMMIT_LANDED);
    assert_eq!(rig.commands(), [Command::SetCommitLanded(true)]);
    assert!(rig.has_label("Saving…"));

    let on = SetupReport {
        commit_landed: true,
        ..ready_report()
    };
    let mut rig = settings_with(on, SettingsSection::Workspace);
    rig.click(COMMIT_LANDED);
    assert_eq!(rig.commands(), [Command::SetCommitLanded(false)]);

    let plain_folder = SetupReport {
        git_repo: false,
        show_version_control: true,
        ..ready_report()
    };
    let rig = settings_with(plain_folder, SettingsSection::Workspace);
    assert!(!rig.has_label(COMMIT_LANDED), "only with version control");
}
