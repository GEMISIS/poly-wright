//! Letting agents run commands without asking: set by the hands-on
//! question, flagged wherever it is on, switched in Settings > Decisions &
//! autonomy (on only once confirmed), and shown with every other setting
//! by the onboarding summary's View all settings.

use eframe::egui::Key;
use eframe::egui::accesskit::Toggled;
use egui_kittest::kittest::{NodeT, Queryable};
use polywright_core::decision::AutonomyLevel;
use polywright_core::launcher::{LauncherCommand, LauncherEvent, UserSetup};
use polywright_core::settings::ONBOARDING_VERSION;
use polywright_core::setup::SetupReport;
use polywright_core::{Command, Event};

use super::Rig;
use super::settings::settings_with;
use super::welcome::{to_summary, window};
use crate::detail::DetailLevel;
use crate::screens::settings::{CLOSE, SettingsSection};
use crate::tests::fixtures::{new_user, ready_report, ready_user};
use crate::theme::Appearance;
use crate::views::settings_view::autonomy::{
    LOADING, RISKY, UNATTENDED, UNATTENDED_CONFIRM, UNATTENDED_NOTE,
};
use crate::views::settings_view::general::SETUP_AGAIN;
use crate::welcome::Stage;
use crate::welcome::onboarding::{Step, VIEW_ALL};
use crate::welcome::steps::{RISKY_LINE, RUNS_WITHOUT_ASKING};

/// Whether the control `name` shows as on, or chosen.
fn on(rig: &Rig, name: &str) -> bool {
    rig.control(name).accesskit_node().toggled() == Some(Toggled::True)
}

/// Open Settings at `section` and draw it.
fn open(rig: &mut Rig, section: SettingsSection) {
    rig.harness.state_mut().open_settings(Some(section));
    rig.harness.run();
    rig.harness.step();
}

#[test]
fn the_autonomous_answer_warns_and_turns_it_on_and_the_others_leave_it_off() {
    let mut rig = window(Some(new_user()));
    rig.click("Get started");
    rig.click("Clean and simple");
    rig.click("Continue");
    assert_eq!(rig.step(), Step::Hands);
    assert!(
        rig.has_label(RUNS_WITHOUT_ASKING),
        "said before it is chosen"
    );
    rig.click("Just get it done, and show me what changed");
    let Stage::Onboarding(flow) = rig.stage() else {
        panic!("not onboarding");
    };
    assert_eq!(flow.answers.run_without_asking, Some(true));
    rig.click("Ask about big decisions only");
    let Stage::Onboarding(flow) = rig.stage() else {
        panic!("not onboarding");
    };
    assert_eq!(flow.answers.hands, Some(AutonomyLevel::Balanced));
    assert_eq!(flow.answers.run_without_asking, Some(false));
    for answer in [
        "Continue",
        "Just the results",
        "Continue",
        "Dark",
        "Continue",
        "No, keep it silent",
        "Continue",
    ] {
        rig.click(answer);
    }
    assert_eq!(rig.step(), Step::Summary);
    assert!(!rig.has_label(RISKY_LINE), "nothing risky to flag");
    rig.launched_all();
    rig.click("Keep these settings");
    assert_eq!(
        rig.launched_all(),
        [
            LauncherCommand::SetAutonomy(AutonomyLevel::Balanced),
            LauncherCommand::SetRunWithoutAsking(false),
            LauncherCommand::SetOnboarding(ONBOARDING_VERSION),
        ]
    );
}

#[test]
fn the_risky_line_s_change_goes_back_to_the_hands_on_question() {
    let mut rig = window(Some(new_user()));
    to_summary(&mut rig);
    rig.harness
        .query_all_by_label("Change")
        .nth(2)
        .expect("the risky line's Change")
        .click();
    rig.harness.step();
    rig.harness.step();
    assert_eq!(rig.step(), Step::Hands);
}

#[test]
fn view_all_settings_saves_the_answers_and_shows_them_without_finishing() {
    let mut rig = window(Some(new_user()));
    to_summary(&mut rig);
    rig.launched_all();
    rig.click(VIEW_ALL);
    assert_eq!(
        rig.launched_all(),
        [
            LauncherCommand::SetAutonomy(AutonomyLevel::Autonomous),
            LauncherCommand::SetRunWithoutAsking(true),
        ],
        "saved, but setup is not done"
    );
    assert_eq!(rig.app().settings_section(), Some(SettingsSection::General));
    assert_eq!(rig.step(), Step::Summary, "still in setup, behind it");
    // The user's own sections, as the start page has them, without running
    // setup again from inside it.
    assert!(rig.has_label("Decisions & autonomy"));
    assert!(!rig.has_label("Model"));
    assert!(!rig.has_label(SETUP_AGAIN));
    // The keyboard is Settings', not setup's.
    rig.key(Key::Enter);
    assert_eq!(rig.step(), Step::Summary);

    // Exactly what the answers set, before the launcher replies.
    rig.click("Decisions & autonomy");
    assert!(on(&rig, "Your default: Autonomous"));
    assert!(on(&rig, UNATTENDED));
    assert!(rig.has_label(RISKY));
    assert!(rig.has_label(UNATTENDED_NOTE));

    // Edited there: turning it off needs no confirmation.
    rig.click(UNATTENDED);
    assert_eq!(
        rig.launched_all(),
        [LauncherCommand::SetRunWithoutAsking(false)]
    );
    assert!(!on(&rig, UNATTENDED));
    rig.click("Your default: Balanced");
    assert_eq!(
        rig.launched_all(),
        [LauncherCommand::SetAutonomy(AutonomyLevel::Balanced)]
    );
    rig.click("General");
    rig.reveal_and_click("Everything");
    rig.click(CLOSE);
    assert_eq!(rig.app().settings_section(), None);

    // The summary reads the edits back, and keeps them.
    assert!(!rig.has_label(RISKY_LINE));
    assert!(rig.has_label("Command center"));
    assert!(rig.has_label("Ask about big decisions only"));
    rig.click("Keep these settings");
    assert_eq!(
        rig.launched_all(),
        [
            LauncherCommand::SetAutonomy(AutonomyLevel::Balanced),
            LauncherCommand::SetRunWithoutAsking(false),
            LauncherCommand::SetOnboarding(ONBOARDING_VERSION),
        ]
    );
    assert_eq!(rig.app().prefs.detail, DetailLevel::Everything);
    assert_eq!(rig.app().prefs.appearance, Appearance::Dark);
}

#[test]
fn a_reviewed_summary_follows_the_launcher_until_an_answer_changes() {
    let mut rig = window(Some(new_user()));
    to_summary(&mut rig);
    rig.click(VIEW_ALL);
    rig.harness.run();
    rig.click(CLOSE);
    assert_eq!(rig.app().settings_section(), None);
    rig.launcher_says(LauncherEvent::UserSetup(UserSetup {
        autonomy: AutonomyLevel::GuideMe,
        run_without_asking: false,
        ..new_user()
    }));
    assert!(rig.has_label("Ask me before most changes"));
    // Changing an answer stops reading back, so the answer holds.
    rig.harness
        .query_all_by_label("Change")
        .nth(1)
        .expect("the hands-on Change")
        .click();
    rig.harness.step();
    rig.harness.step();
    assert_eq!(rig.step(), Step::Hands);
    rig.click("Just get it done, and show me what changed");
    rig.click("Continue");
    assert_eq!(rig.step(), Step::Summary);
    assert!(rig.has_label(RISKY_LINE));
}

#[test]
fn view_all_settings_before_the_launcher_answered_says_it_is_loading() {
    let mut rig = window(None);
    for _ in 0..10 {
        rig.harness.step();
    }
    rig.harness.state_mut().run_setup_again();
    rig.harness.step();
    for _ in 0..5 {
        rig.key(Key::Num3);
        rig.click("Continue");
    }
    rig.click(VIEW_ALL);
    rig.click("Decisions & autonomy");
    assert!(rig.has_label(LOADING));
}

#[test]
fn setup_run_again_starts_from_the_setting() {
    let mut rig = window(Some(UserSetup {
        autonomy: AutonomyLevel::Autonomous,
        run_without_asking: true,
        ..ready_user()
    }));
    rig.harness.state_mut().run_setup_again();
    rig.harness.step();
    for _ in 0..5 {
        rig.click("Continue");
    }
    assert!(rig.has_label(RISKY_LINE));
}

#[test]
fn the_start_page_shows_the_user_s_choices_and_confirms_turning_it_on() {
    let mut rig = window(Some(ready_user()));
    rig.launched_all();
    open(&mut rig, SettingsSection::Decisions);
    assert!(on(&rig, "Your default: Balanced"), "the default is shown");
    assert!(!on(&rig, "Your default: Guide me"));
    assert!(!on(&rig, UNATTENDED));
    assert!(!rig.has_label(RISKY));

    // On only once confirmed: Cancel leaves it off.
    rig.click(UNATTENDED);
    assert!(rig.has_label(UNATTENDED_CONFIRM.title));
    assert!(rig.launched_all().is_empty());
    rig.click("Cancel");
    assert!(!rig.has_label(UNATTENDED_CONFIRM.title));
    assert!(!on(&rig, UNATTENDED));
    rig.click(UNATTENDED);
    rig.click(UNATTENDED_CONFIRM.confirm);
    assert_eq!(
        rig.launched_all(),
        [LauncherCommand::SetRunWithoutAsking(true)]
    );
    assert!(on(&rig, UNATTENDED));
    assert!(rig.has_label(RISKY));

    rig.click("Your default: Guide me");
    assert_eq!(
        rig.launched_all(),
        [LauncherCommand::SetAutonomy(AutonomyLevel::GuideMe)]
    );
    assert!(on(&rig, "Your default: Guide me"));
    rig.click("Your default: Guide me");
    assert!(rig.launched_all().is_empty(), "already the default");
}

#[test]
fn a_project_window_shows_and_switches_it_through_the_project() {
    let mut rig = settings_with(ready_report(), SettingsSection::Decisions);
    assert!(!on(&rig, UNATTENDED));
    rig.reveal_and_click(UNATTENDED);
    assert!(rig.commands().is_empty(), "not before it is confirmed");
    rig.click(UNATTENDED_CONFIRM.confirm);
    assert_eq!(rig.commands(), [Command::SetRunWithoutAsking(true)]);
    assert!(rig.has_label("Saving…"));
    rig.emit(Event::Setup(SetupReport {
        run_without_asking: true,
        ..ready_report()
    }));
    rig.harness.run();
    assert!(on(&rig, UNATTENDED));
    assert!(rig.has_label(RISKY));
    assert!(rig.has_label("Saved"));
    rig.reveal_and_click(UNATTENDED);
    assert_eq!(rig.commands(), [Command::SetRunWithoutAsking(false)]);
}

#[test]
fn a_project_with_its_own_level_still_shows_the_user_s_default() {
    let mut rig = settings_with(
        SetupReport {
            autonomy: AutonomyLevel::GuideMe,
            autonomy_from_project: true,
            default_autonomy: AutonomyLevel::Autonomous,
            ..ready_report()
        },
        SettingsSection::Project,
    );
    assert!(
        rig.has_label("Set for this project") || rig.has_label("Using your default (Autonomous)")
    );
    rig.click("Decisions & autonomy");
    assert!(on(&rig, "Your default: Autonomous"));
    assert!(rig.has_label("In effect: Guide me (set for this project)"));
}
