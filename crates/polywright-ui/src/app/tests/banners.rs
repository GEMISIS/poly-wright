//! The setup notice at the top of the conversation.

use polywright_core::Event;
use polywright_core::setup::{BackendStatus, SetupReport};
use polywright_testkit::tracing_guard;

use super::{Rig, startup_commands, summary};
use crate::model::setup::CHECKING_BACKEND;
use crate::screens::settings::SettingsSection;
use crate::tests::fixtures::{missing_report, ready_report};
use crate::views::banners::SETUP_TITLE;

/// A report of a set-up project missing its key, task runner and git.
pub(crate) fn set_up_but_missing() -> SetupReport {
    SetupReport {
        project_state: true,
        ..missing_report()
    }
}

/// A rig whose setup report says everything is missing but the project is
/// set up.
fn missing_rig() -> Rig {
    let mut rig = Rig::new();
    assert_eq!(rig.commands(), startup_commands(false));
    rig.answer_startup(set_up_but_missing(), Vec::new());
    rig.emit(Event::SummaryLoaded(Ok(summary(Vec::new(), false))));
    rig.harness.run();
    rig
}

#[test]
fn a_ready_project_shows_no_notice() {
    let _trace = tracing_guard();
    let rig = Rig::new().loaded();
    assert!(!rig.has_label(SETUP_TITLE));
}

#[test]
fn the_notice_lists_what_is_missing_in_plain_words_and_opens_settings() {
    let _trace = tracing_guard();
    let mut rig = missing_rig();
    assert!(rig.has_label(SETUP_TITLE));
    assert!(rig.has_label("Connect a model so the Project Agent can talk with you."));
    assert!(rig.has_label("Install the task runner so specialists can make changes."));
    assert!(
        !rig.has_label("Install lev."),
        "technical text waits behind Details"
    );
    rig.click("Details");
    assert!(rig.has_label("Install lev."));
    assert!(rig.has_label("Needs setup"), "the toolbar says so too");
    rig.click("Open Settings");
    rig.harness.run();
    assert_eq!(rig.app().settings_section(), Some(SettingsSection::Setup));
    assert!(rig.has_label("Not installed"));
}

#[test]
fn the_task_runner_being_checked_is_not_a_problem() {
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
    assert!(rig.has_label(CHECKING_BACKEND));
    assert!(!rig.has_label(SETUP_TITLE));

    rig.emit(Event::Setup(ready_report()));
    rig.harness.run();
    assert!(!rig.has_label(CHECKING_BACKEND));
}
