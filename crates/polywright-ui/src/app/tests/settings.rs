//! The Settings view: autonomy, the API key, the model, Leviath, git and
//! `.polywright/`.

use eframe::egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use polywright_audio::Cue;
use polywright_core::decision::AutonomyLevel;
use polywright_core::settings::CredentialSource;
use polywright_core::setup::{BackendStatus, KeyOrigin, SetupReport};
use polywright_core::{Command, Event, Secret};
use polywright_testkit::tracing_guard;

use super::{Rig, startup_commands, summary};
use crate::tests::fixtures::{missing_report, ready_report};
use crate::views::settings_view::{SHARE_NOTE, WAITING, backend_text, origin_text};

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

#[test]
fn autonomy_is_explained_and_its_choice_is_sent_and_remembered() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.commands();
    rig.click("Settings");
    assert!(rig.has_label(WAITING));
    assert!(rig.has_label_containing("Asks before every decision"));
    assert!(rig.has_label_containing("Asks about decisions that matter"));
    assert!(rig.has_label_containing("Decisions that are hard to undo are always yours."));
    rig.click("Guide me");
    assert_eq!(
        rig.commands(),
        [Command::SetAutonomy(AutonomyLevel::GuideMe)]
    );
    assert_eq!(rig.app().settings.autonomy, Some(AutonomyLevel::GuideMe));
    assert!(rig.has_label("Saving..."));

    rig.emit(Event::Setup(ready_report()));
    rig.harness.step();
    rig.harness.step();
    assert!(!rig.has_label("Saving..."));
}

#[test]
fn the_key_source_switches_only_when_it_changes() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report());
    assert!(rig.has_label("Found in Leviath's credential store item"));
    rig.click("Shared with Leviath (default)");
    assert!(rig.commands().is_empty(), "already the source");
    rig.click("Separate PolyWright key");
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
        .click();
    rig.harness.run();
    rig.click("Save key");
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
fn the_model_is_edited_and_saved() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report());
    rig.type_into(Role::TextInput, "Model", "-pro");
    rig.click("Save model");
    assert_eq!(
        rig.commands(),
        [Command::SetModel("muse-spark-1.3-pro".to_string())]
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
fn leviath_s_state_is_shown_with_its_remedy_and_can_be_checked_again() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report());
    assert!(rig.has_label("Ready (lev 0.6.4)"));
    rig.click("Check again");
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

    assert_eq!(
        backend_text(&BackendStatus::Unknown),
        ("Not checked yet".to_string(), None, false)
    );
    assert_eq!(
        backend_text(&BackendStatus::NotInstalled {
            hint: "brew install lev".to_string()
        }),
        (
            "Not installed".to_string(),
            Some("brew install lev".to_string()),
            false
        )
    );
}

#[test]
fn git_is_initialized_only_after_a_confirmation() {
    let _trace = tracing_guard();
    let mut rig = settings_with(missing_report());
    assert!(rig.has_label_containing("Not a git repository."));
    rig.reveal_and_click("Initialize git...");
    assert!(rig.has_label("Runs git init here and commits everything in the folder."));
    rig.reveal_and_click("Cancel");
    assert!(rig.has_label("Initialize git..."));
    rig.reveal_and_click("Initialize git...");
    rig.reveal_and_click("Confirm");
    assert_eq!(rig.commands(), [Command::InitGit]);
    assert!(rig.has_label("Initializing git..."));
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
