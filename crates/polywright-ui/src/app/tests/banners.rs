//! The consent and setup banners at the top of the conversation.

use polywright_core::setup::{BackendStatus, SetupReport};
use polywright_core::{Command, Event};
use polywright_testkit::tracing_guard;

use super::{Rig, startup_commands, summary};
use crate::model::setup::CHECKING_LEVIATH;
use crate::tests::fixtures::{missing_report, ready_report};
use crate::views::ViewId;
use crate::views::banners::{CONSENT_NOTE, CONSENT_TEXT};

/// A rig whose setup report says everything is missing.
fn missing_rig() -> Rig {
    let mut rig = Rig::new();
    assert_eq!(rig.commands(), startup_commands(false));
    rig.answer_startup(missing_report(), Vec::new());
    rig.emit(Event::SummaryLoaded(Ok(summary(Vec::new(), false))));
    rig.harness.run();
    rig
}

#[test]
fn a_ready_project_shows_no_banners() {
    let _trace = tracing_guard();
    let rig = Rig::new().loaded();
    assert!(!rig.has_label(CONSENT_TEXT));
    assert!(!rig.has_label("Setup needed"));
}

#[test]
fn the_setup_banner_lists_what_is_missing_and_opens_settings() {
    let _trace = tracing_guard();
    let mut rig = missing_rig();
    assert!(rig.has_label("Setup needed"));
    assert!(rig.has_label("- No API key: Store a key in Settings."));
    assert!(rig.has_label("- Leviath is not installed: Install lev."));
    assert!(rig.has_label_containing("- Not a git repository:"));
    rig.click("Open Settings");
    assert_eq!(rig.app().ui_state.view, ViewId::Settings);
}

#[test]
fn consent_keeps_state_here_and_the_banner_goes() {
    let _trace = tracing_guard();
    let mut rig = missing_rig();
    assert!(rig.has_label(CONSENT_TEXT));
    assert!(rig.has_label(CONSENT_NOTE));
    rig.click("Keep state here");
    assert_eq!(rig.commands(), [Command::InitProjectState]);
    assert!(rig.has_label("Setting up .polywright/..."));
    assert!(!rig.has_label("Keep state here"));

    rig.emit(Event::ProjectStateReady);
    rig.harness.run();
    assert!(!rig.has_label(CONSENT_TEXT));
    assert_eq!(
        rig.commands(),
        [Command::LoadSummary],
        "the Overview reads the folder again"
    );
    rig.click("Overview");
    assert!(rig.has_label("Reading the project folder..."));
    let mut marked = summary(Vec::new(), false);
    marked.polywright_dir = true;
    rig.emit(Event::SummaryLoaded(Ok(marked)));
    rig.harness.run();
    assert!(rig.has_label("Present"));
}

#[test]
fn leviath_being_checked_is_not_a_problem() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.commands();
    rig.answer_startup(
        SetupReport {
            backend: BackendStatus::Unknown,
            ..ready_report()
        },
        Vec::new(),
    );
    rig.harness.run();
    assert!(rig.has_label(CHECKING_LEVIATH));
    assert!(!rig.has_label("Setup needed"));

    rig.emit(Event::Setup(ready_report()));
    rig.harness.run();
    assert!(!rig.has_label(CHECKING_LEVIATH));
}

#[test]
fn not_now_dismisses_consent_for_the_session() {
    let _trace = tracing_guard();
    let mut rig = missing_rig();
    rig.click("Not now");
    assert!(!rig.has_label(CONSENT_TEXT));
    assert!(rig.app().ui_state.consent_dismissed);
    assert!(rig.commands().is_empty());
}
