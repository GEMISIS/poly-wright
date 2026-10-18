//! The Settings view: autonomy, the API key, the model, Leviath, git and
//! `.polywright/`.

use eframe::egui::accesskit::{Role, Toggled};
use egui_kittest::kittest::{NodeT, Queryable};
use polywright_audio::Cue;
use polywright_core::decision::AutonomyLevel;
use polywright_core::settings::CredentialSource;
use polywright_core::setup::{BackendStatus, KeyOrigin, SetupReport};
use polywright_core::{Command, Event, Secret, Subject};
use polywright_testkit::tracing_guard;

use super::{Rig, startup_commands, summary};
use crate::activity::Tone;
use crate::model::setup::CHECKING_LEVIATH;
use crate::tests::fixtures::{missing_report, ready_report};
use crate::views::settings_view::{
    DATA_SHARING_NOTE, DEFAULT_HIDDEN, NOT_A_REPO, PROJECT_LEVEL_NEEDS_STATE, SHARE_DATA,
    SHARE_NOTE, WAITING, backend_text, effective_text, level_name, origin_text, shares_data,
};

/// A rig on the Settings view whose setup report is `report`.
fn settings_with(report: SetupReport) -> Rig {
    let mut rig = Rig::new();
    assert_eq!(rig.commands(), startup_commands(false));
    rig.answer_startup(report, Vec::new());
    rig.emit(Event::SummaryLoaded(Ok(summary(Vec::new(), false))));
    rig.harness.run();
    rig.show("Settings");
    rig.cues.take();
    rig
}

/// Whether the choice `name` shows as the current one.
fn chosen(rig: &Rig, name: &str) -> bool {
    rig.harness.get_by_label(name).accesskit_node().toggled() == Some(Toggled::True)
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
fn settings_wait_for_the_report() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.commands();
    rig.click("Settings");
    assert!(rig.has_label(WAITING));
    assert!(!rig.has_label("Autonomy"), "nothing to show yet");
}

#[test]
fn autonomy_shows_the_level_in_effect_from_the_report() {
    let _trace = tracing_guard();
    let rig = settings_with(ready_report());
    assert!(rig.has_label("In effect: Balanced (your default)"));
    assert!(chosen(&rig, "This project: Use my default"));
    assert!(chosen(&rig, "Your default: Balanced"));
    assert!(!chosen(&rig, "Your default: Guide me"));
    assert!(!rig.has_label(DEFAULT_HIDDEN));
    assert!(rig.has_label_containing("Guide me: Asks before every decision"));
    assert!(rig.has_label_containing("Balanced: Asks about decisions that matter"));
    assert!(rig.has_label_containing("Decisions that are hard to undo are always yours."));

    let own = settings_with(own_level(AutonomyLevel::Autonomous));
    assert!(own.has_label("In effect: Autonomous (this project's own level)"));
    assert!(chosen(&own, "This project: Autonomous"));
    assert!(!chosen(&own, "This project: Use my default"));
    for level in ["Guide me", "Balanced", "Autonomous"] {
        assert!(!chosen(&own, &format!("Your default: {level}")), "unknown");
    }
    assert!(own.has_label(DEFAULT_HIDDEN));
}

#[test]
fn the_default_level_is_sent_and_shown_once_the_report_says_so() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report());
    rig.click("Your default: Balanced");
    assert!(rig.commands().is_empty(), "already the default");
    rig.click("Your default: Guide me");
    assert_eq!(
        rig.commands(),
        [Command::SetAutonomy(AutonomyLevel::GuideMe)]
    );
    assert!(rig.has_label("Saving..."));
    assert!(chosen(&rig, "Your default: Balanced"), "the report decides");

    rig.emit(Event::Setup(SetupReport {
        autonomy: AutonomyLevel::GuideMe,
        ..ready_report()
    }));
    rig.harness.run();
    assert!(!rig.has_label("Saving..."));
    assert!(chosen(&rig, "Your default: Guide me"));
    assert!(rig.has_label("In effect: Guide me (your default)"));
}

#[test]
fn the_project_s_own_level_is_set_and_cleared() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report());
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
    rig.click("Your default: Guide me");
    assert_eq!(
        rig.commands(),
        [Command::SetAutonomy(AutonomyLevel::GuideMe)],
        "a hidden default can still be set"
    );
    rig.click("This project: Use my default");
    assert_eq!(rig.commands(), [Command::SetProjectAutonomy(None)]);
}

#[test]
fn a_project_without_state_cannot_have_its_own_level_yet() {
    let _trace = tracing_guard();
    let mut rig = settings_with(missing_report());
    assert!(rig.has_label(PROJECT_LEVEL_NEEDS_STATE));
    rig.click("This project: Guide me");
    assert!(rig.commands().is_empty(), "disabled");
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
    let mut rig = settings_with(ready_report());
    rig.click("Your default: Autonomous");
    rig.commands();
    rig.cues.take();
    assert!(rig.has_label("Saving..."));
    rig.emit(Event::Refused {
        subject: Subject::Settings,
        message: "Could not save your settings: disk full.".to_string(),
    });
    // The worker refreshes setup after a refusal; the reason stays.
    rig.emit(Event::Setup(ready_report()));
    rig.harness.run();
    assert!(!rig.has_label("Saving..."));
    assert!(rig.has_label("Could not save your settings: disk full."));
    assert_eq!(rig.played(), [Cue::Error]);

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
    let mut rig = settings_with(ready_report());
    assert!(rig.has_label("Found in Leviath's credential store item"));
    rig.reveal_and_click("Shared with Leviath (default)");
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
    let mut rig = settings_with(missing_report());
    assert!(rig.has_label("No key found"));
    assert!(rig.has_label("Store a key in Settings."));
    assert!(rig.has_label(SHARE_NOTE));
    rig.type_into(Role::PasswordInput, "API key", " sk-secret ");
    assert!(!rig.has_label_containing("sk-secret"), "masked");
    rig.harness
        .get_by_role_and_label(Role::Switch, "Also share with Leviath")
        .click_accesskit();
    rig.harness.run();
    rig.reveal_and_click("Save key");
    assert_eq!(
        rig.commands(),
        [Command::StoreApiKey {
            key: Secret::new("sk-secret".to_string()),
            share_with_leviath: true,
        }]
    );
    assert_eq!(rig.played(), [Cue::ToggleOn, Cue::Confirm]);
    assert!(rig.has_label("Saving the key..."));
    assert!(rig.app().ui_state.api_key.is_empty());
    assert!(!rig.app().ui_state.share_key);

    rig.emit(Event::Setup(ready_report()));
    rig.harness.run();
    assert!(!rig.has_label("Saving the key..."));
}

#[test]
fn a_refused_key_stops_saving_it() {
    let _trace = tracing_guard();
    let mut rig = settings_with(missing_report());
    rig.type_into(Role::PasswordInput, "API key", "sk-secret");
    rig.reveal_and_click("Save key");
    rig.commands();
    rig.emit(Event::Refused {
        subject: Subject::Settings,
        message: "The credential store is locked.".to_string(),
    });
    rig.harness.run();
    assert!(!rig.has_label("Saving the key..."));
    assert!(rig.has_label("The credential store is locked."));
    assert!(rig.has_label("Save key"), "the field is back");
}

#[test]
fn the_model_is_edited_and_saved() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report());
    rig.type_into(Role::TextInput, "Model", "-pro");
    rig.reveal_and_click("Save model");
    assert_eq!(
        rig.commands(),
        [Command::SetModel {
            model: "muse-spark-1.3-pro".to_string(),
            allow_data_sharing: false,
        }]
    );
    assert!(
        !rig.has_label(DATA_SHARING_NOTE),
        "no data sharing to confirm"
    );
    assert_eq!(
        rig.app().ui_state.model_draft.as_deref(),
        Some("muse-spark-1.3-pro"),
        "the edit stays until the report catches up"
    );
    let saved = SetupReport {
        model: "muse-spark-1.3-pro".to_string(),
        ..ready_report()
    };
    rig.emit(Event::Setup(saved));
    rig.harness.run();
    assert_eq!(rig.app().ui_state.model_draft, None);
}

#[test]
fn a_model_that_trains_on_your_data_is_used_only_after_a_confirmation() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report());
    rig.type_into(Role::TextInput, "Model", "-contributor");
    rig.reveal_and_click("Save model");
    assert!(rig.commands().is_empty(), "not before the confirmation");
    assert!(rig.has_label(DATA_SHARING_NOTE));
    assert_eq!(rig.label_count("One-way door"), 2, "the key note and this");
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
    assert!(rig.played().contains(&Cue::Confirm));
    assert!(!rig.has_label(DATA_SHARING_NOTE));
    assert!(rig.has_label("Save model"));
}

#[test]
fn editing_the_model_while_confirming_asks_again() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report());
    rig.type_into(Role::TextInput, "Model", "-contributor");
    rig.reveal_and_click("Save model");
    assert!(rig.has_label(DATA_SHARING_NOTE));
    rig.type_into(Role::TextInput, "Model", "x");
    assert!(
        !rig.has_label(DATA_SHARING_NOTE),
        "the confirmation was for another model"
    );
    assert!(rig.has_label("Save model"));
}

#[test]
fn only_contributor_models_share_data() {
    assert!(shares_data("muse-spark-1.3-contributor"));
    assert!(!shares_data("muse-spark-1.3"));
    assert!(!shares_data("contributor-muse"));
}

#[test]
fn leviath_s_state_is_shown_with_its_remedy_and_can_be_checked_again() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report());
    assert!(rig.has_label("Ready (lev 0.6.4)"));
    rig.reveal_and_click("Check again");
    assert_eq!(rig.commands(), [Command::LoadSetup]);

    let attention = SetupReport {
        backend: BackendStatus::NeedsAttention {
            problem: "An older daemon is running.".to_string(),
            remedy: "Restart it with lev daemon restart.".to_string(),
        },
        ..ready_report()
    };
    rig.emit(Event::Setup(attention));
    rig.harness.run();
    assert!(rig.has_label("An older daemon is running."));
    assert!(rig.has_label("Restart it with lev daemon restart."));

    rig.emit(Event::Setup(SetupReport {
        backend: BackendStatus::Unknown,
        ..ready_report()
    }));
    rig.harness.run();
    assert!(rig.has_label(CHECKING_LEVIATH));

    assert_eq!(
        backend_text(&BackendStatus::Unknown),
        (CHECKING_LEVIATH.to_string(), None, Tone::Neutral)
    );
    assert_eq!(
        backend_text(&BackendStatus::NotInstalled {
            hint: "brew install lev".to_string()
        }),
        (
            "Not installed".to_string(),
            Some("brew install lev".to_string()),
            Tone::Warn
        )
    );
}

#[test]
fn git_is_initialized_only_after_a_confirmation() {
    let _trace = tracing_guard();
    let mut rig = settings_with(missing_report());
    assert!(rig.has_label(NOT_A_REPO));
    rig.reveal_and_click("Initialize git...");
    assert!(rig.has_label("Runs git init here and commits everything in the folder."));
    rig.reveal_and_click("Cancel");
    assert!(rig.has_label("Initialize git..."));
    rig.reveal_and_click("Initialize git...");
    rig.reveal_and_click("Confirm");
    assert_eq!(rig.commands(), [Command::InitGit]);
    assert!(rig.has_label("Initializing git..."));

    rig.emit(Event::Refused {
        subject: Subject::Settings,
        message: "git is not installed.".to_string(),
    });
    rig.harness.run();
    assert!(!rig.has_label("Initializing git..."));
    assert!(rig.has_label("git is not installed."));
    assert!(rig.has_label("Initialize git..."));
}

#[test]
fn a_folder_inside_another_repository_says_so() {
    let _trace = tracing_guard();
    let note = "This folder is inside the repository at /code; initialize git here to give it \
        its own.";
    let mut rig = settings_with(SetupReport {
        git_note: Some(note.to_string()),
        ..missing_report()
    });
    assert!(rig.has_label(NOT_A_REPO));
    assert!(rig.has_label(note));
    rig.show("Conversation");
    assert!(rig.has_label(&format!("- Not a git repository: {note}")));
}

#[test]
fn project_state_can_be_kept_from_settings() {
    let _trace = tracing_guard();
    let mut rig = settings_with(missing_report());
    assert!(rig.has_label("No .polywright/ yet: conversations are kept in memory only."));
    rig.reveal_and_click("Keep state here");
    assert_eq!(rig.commands(), [Command::InitProjectState]);
    assert!(rig.has_label("Setting up .polywright/..."));

    let ready = settings_with(ready_report());
    assert!(ready.has_label("This folder is a git repository."));
    assert!(ready.has_label("PolyWright keeps this project's state in .polywright/."));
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
