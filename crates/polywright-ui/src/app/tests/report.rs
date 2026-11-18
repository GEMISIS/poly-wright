//! Report a problem, end to end through the shell: opening it, choosing
//! what goes in, confirming a conversation, making the report and what
//! follows, and the prompt after a crash.

use eframe::egui::accesskit::Role;
use eframe::egui::os::OperatingSystem;
use eframe::egui::{Key, OutputCommand};
use polywright_core::Event;
use polywright_core::TaskId;
use polywright_core::clock::{Duration, Timestamp};
use polywright_core::diagnostics::{BugDraft, BundleItemKind, CrashReport, ISSUES_URL};
use polywright_core::launcher::{LauncherCommand, LauncherEvent};
use polywright_testkit::tracing_guard;

use super::about::rig_on;
use super::{LaunchConfig, Rig, Setup, config, project};
use crate::screens::report::crash;
use crate::screens::report::tests::{items, result};
use crate::screens::report::view::{
    CONFIRM_TITLE, INCLUDE, PRIVATE_NOTE, REDACTION_NOTE, file_manager,
};
use crate::screens::report::{CLOSE, COPIED, COPY_SUMMARY, CREATE, OPEN_ISSUE, Stage, TITLE};

/// A loaded project window with Report a problem open and its list in.
fn opened() -> Rig {
    let mut rig = Rig::new().loaded();
    rig.harness.state_mut().open_report();
    rig.harness.run();
    rig.launched_by_screen();
    rig.launcher.emit(LauncherEvent::BundleItems(items()));
    rig.harness.run();
    rig
}

/// What the dialog holds.
fn report(rig: &Rig) -> &crate::screens::report::Report {
    rig.app().shell.report.as_ref().expect("the dialog is open")
}

/// Whether the checkbox named `label` is ticked.
fn ticked(rig: &Rig, label: &str) -> bool {
    report(rig)
        .rows
        .iter()
        .flatten()
        .find(|row| row.item.label == label)
        .map(|row| row.chosen)
        .expect("a row")
}

/// The URL the last frame asked to open, if any.
fn opened_url(rig: &Rig) -> Option<String> {
    rig.harness
        .output()
        .platform_output
        .commands
        .iter()
        .find_map(|command| match command {
            OutputCommand::OpenUrl(open) => Some(open.url.clone()),
            _ => None,
        })
}

/// Move the pointer off the dialog, as a hand on a mouse does between
/// clicks: a click where the pointer already rests, on a control that
/// changed under it, is not one egui counts.
fn rest(rig: &mut Rig) {
    rig.harness.hover_at(eframe::egui::pos2(5.0, 5.0));
    rig.harness.run();
}

/// The text the last frame put on the clipboard, if any.
fn copied(rig: &Rig) -> Option<String> {
    rig.harness
        .output()
        .platform_output
        .commands
        .iter()
        .find_map(|command| match command {
            OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
}

fn crash_at(id: &str, at: Timestamp) -> CrashReport {
    CrashReport {
        id: id.to_string(),
        at,
        version: "0.1.0 (development build)".to_string(),
        os: "linux x86_64".to_string(),
        message: "boom".to_string(),
        backtrace: String::new(),
        unclean_exit: false,
        contained: false,
        thread: None,
        location: None,
        log_tail: Vec::new(),
    }
}

#[test]
fn the_dialog_lists_what_can_go_in_and_makes_the_report() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.launched_by_screen();
    rig.harness.state_mut().open_report();
    rig.harness.run();
    assert!(rig.app().report_open());
    assert!(rig.has_label(TITLE));
    assert_eq!(
        rig.launched_by_screen(),
        [LauncherCommand::ListBundleItems {
            project: Some(project().root)
        }]
    );
    assert!(
        rig.has_label("WHAT TO INCLUDE"),
        "the list waits in skeletons"
    );

    rig.launcher.emit(LauncherEvent::BundleItems(items()));
    rig.harness.run();
    assert!(rig.has_label("About 200 bytes"));
    assert!(rig.has_label("RECENT TASKS"));
    assert!(rig.has_label("CONVERSATIONS"));
    rig.type_into(Role::MultilineTextInput, "What happened?", "It broke.");
    rig.type_into(Role::TextInput, "Title", "Broken");
    rig.reveal_and_click("Task runner diagnostics");
    assert!(ticked(&rig, "Task runner diagnostics"));
    rig.reveal_and_click("Task runner diagnostics");
    assert!(!ticked(&rig, "Task runner diagnostics"));
    rig.click(CREATE);
    rig.harness.run();
    let built = rig.launched_by_screen();
    let [LauncherCommand::BuildBundle(request)] = built.as_slice() else {
        panic!("{built:?}");
    };
    assert_eq!(request.items, [BundleItemKind::SystemInfo]);
    assert_eq!(request.title, "Broken");
    assert_eq!(request.description, "It broke.");
    assert!(request.display_scale.is_some());
    assert!(rig.has_label("Creating your report…"));
    assert!(rig.has_label("Gathering 1 item. The task runner’s diagnostics can take a minute."));

    rig.launcher.emit(LauncherEvent::BundleBuilt(Ok(result())));
    rig.harness.run();
    assert!(rig.has_label("Your report is ready"));
    assert!(rig.has_label("polywright-report-1.zip"));
    assert!(rig.has_label("Saved to Downloads as"));
    rest(&mut rig);
    rig.control(OPEN_ISSUE).click();
    rig.harness.step();
    let url = opened_url(&rig).expect("the issue page");
    assert!(
        url.starts_with(&format!("{ISSUES_URL}?title=Broken&body=")),
        "{url}"
    );
    rig.harness.run();
    assert_eq!(
        rig.launched_by_screen(),
        [LauncherCommand::Reveal(result().path)],
        "the zip is shown, to drag in"
    );
    rig.click(file_manager(OperatingSystem::Nix));
    assert_eq!(
        rig.launched_by_screen(),
        [LauncherCommand::Reveal(result().path)]
    );
    rig.control(COPY_SUMMARY).click();
    rig.harness.step();
    assert_eq!(copied(&rig), Some(result().summary_markdown));
    rig.harness.run();
    assert!(rig.has_label(COPIED));
    rig.click("Done");
    rig.harness.run();
    assert!(!rig.app().report_open());
}

#[test]
fn a_conversation_goes_in_only_once_confirmed() {
    let _trace = tracing_guard();
    let mut rig = opened();
    assert!(!ticked(&rig, "Planning"), "never on by default");
    rig.reveal_and_click("Planning");
    rig.harness.run();
    assert!(!ticked(&rig, "Planning"), "not before the confirmation");
    assert!(rig.has_label(CONFIRM_TITLE));
    rig.click("Cancel");
    rig.harness.run();
    assert!(!ticked(&rig, "Planning"));
    assert!(!rig.has_label(CONFIRM_TITLE));
    assert_eq!(report(&rig).confirming, None);

    rig.reveal_and_click("Planning");
    rig.harness.run();
    rig.click(INCLUDE);
    rig.harness.run();
    assert!(ticked(&rig, "Planning"));
    assert!(rig.has_label("Included: what you and the Project Agent wrote goes in the report."));
    // Leaving it out again needs no confirmation.
    rig.reveal_and_click("Planning");
    rig.harness.run();
    assert!(!ticked(&rig, "Planning"));
    assert!(!rig.has_label(CONFIRM_TITLE));
}

#[test]
fn a_report_that_fails_says_why_and_can_be_tried_again() {
    let _trace = tracing_guard();
    let mut rig = opened();
    rig.click(CREATE);
    rig.harness.run();
    rig.launched_by_screen();
    rig.launcher.emit(LauncherEvent::BundleBuilt(Err(
        "PolyWright can’t write to your Downloads folder.".to_string(),
    )));
    rig.harness.run();
    assert!(rig.has_label("Couldn’t create the report"));
    assert!(rig.has_label("PolyWright can’t write to your Downloads folder."));
    rest(&mut rig);
    rig.click("Try again");
    rig.harness.run();
    let again = rig.launched_by_screen();
    assert!(
        matches!(again.as_slice(), [LauncherCommand::BuildBundle(_)]),
        "{again:?} {:?}",
        report(&rig).stage
    );
    assert_eq!(report(&rig).stage, Stage::Building);
}

#[test]
fn with_nothing_chosen_there_is_nothing_to_create() {
    let _trace = tracing_guard();
    let mut rig = opened();
    rig.reveal_and_click("System info");
    rig.harness.run();
    rig.click(CREATE);
    rig.harness.run();
    assert!(rig.launched_by_screen().is_empty());
    assert!(rig.has_label("About 0 bytes"));
}

#[test]
fn the_dialog_closes_with_cancel_its_control_or_escape() {
    let _trace = tracing_guard();
    let mut rig = opened();
    rig.click("Cancel");
    rig.harness.run();
    assert!(!rig.app().report_open());

    for os in super::about::PLATFORMS {
        let mut rig = rig_on(os);
        rig.harness.state_mut().open_report();
        rig.harness.run();
        rig.click(CLOSE);
        rig.harness.run();
        assert!(!rig.app().report_open(), "{os:?}");
    }

    let mut rig = opened();
    rig.harness.key_press(Key::Escape);
    rig.harness.run();
    assert!(!rig.app().report_open());
}

#[test]
fn answers_with_no_dialog_open_are_ignored() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.launched_by_screen();
    rig.launcher.emit(LauncherEvent::BundleItems(items()));
    rig.launcher.emit(LauncherEvent::BundleBuilt(Ok(result())));
    rig.launcher.emit(LauncherEvent::BundleFiles {
        path: result().path,
        files: Vec::new(),
    });
    rig.harness.run();
    assert!(!rig.app().report_open());
    assert!(rig.launched_by_screen().is_empty());
}

#[test]
fn the_start_page_reports_without_a_project() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        config: LaunchConfig {
            project: None,
            ..config()
        },
        ..Setup::default()
    }
    .build();
    rig.harness.run();
    rig.launched_by_screen();
    rig.harness.state_mut().open_report();
    rig.harness.run();
    assert_eq!(
        rig.launched_by_screen(),
        [LauncherCommand::ListBundleItems { project: None }]
    );
}

#[test]
fn a_draft_from_the_project_agent_opens_the_dialog_filled_in() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.emit(Event::BugReportDraft(BugDraft {
        title: "Login spins".to_string(),
        description: "It never finishes.".to_string(),
        include_conversation: false,
        runs: vec![TaskId("t1".to_string())],
    }));
    rig.harness.run();
    assert!(rig.app().report_open());
    assert_eq!(report(&rig).title, "Login spins");
    rig.launcher.emit(LauncherEvent::BundleItems(items()));
    rig.harness.run();
    assert!(ticked(&rig, "Add login"));

    // A second draft waits while the first is open.
    rig.emit(Event::BugReportDraft(BugDraft {
        title: "Later".to_string(),
        description: String::new(),
        include_conversation: false,
        runs: Vec::new(),
    }));
    rig.harness.run();
    assert_eq!(report(&rig).title, "Login spins");
}

/// A bug PolyWright caught and went on from is offered too, as the bug it
/// recovered from, not as PolyWright quitting.
#[test]
fn a_bug_polywright_recovered_from_is_offered_as_one() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.launched_by_screen();
    let mut bug = crash_at("c1", Timestamp::now() - Duration::minutes(5));
    bug.contained = true;
    rig.launcher.emit(LauncherEvent::Crashes(vec![bug]));
    rig.harness.run();
    assert!(rig.app().crash_prompt_open());
    assert!(rig.has_label(crash::RECOVERED));
    assert!(!rig.has_label(crash::TITLE));
}

#[test]
fn a_crash_is_offered_once_and_its_report_dismisses_it() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.launched_by_screen();
    let crash = crash_at("c1", Timestamp::now() - Duration::minutes(5));
    rig.launcher
        .emit(LauncherEvent::Crashes(vec![crash.clone()]));
    rig.harness.run();
    assert!(rig.app().crash_prompt_open());
    assert!(rig.has_label(crash::TITLE));
    assert!(rig.has_label("5 min ago"));
    assert!(rig.has_label(crash::DISMISS));
    rig.click(crash::CREATE);
    rig.harness.run();
    assert!(!rig.app().crash_prompt_open());
    assert!(rig.app().report_open());
    rig.launched_by_screen();
    let mut listed = items();
    listed[1].kind = BundleItemKind::CrashReport("c1".to_string());
    rig.launcher.emit(LauncherEvent::BundleItems(listed));
    rig.harness.run();
    assert!(ticked(&rig, "Crash report"), "the crash is chosen");
    rig.click(CREATE);
    rig.harness.run();
    rig.launched_by_screen();
    rig.launcher.emit(LauncherEvent::BundleBuilt(Ok(result())));
    rig.harness.run();
    assert_eq!(
        rig.launched_by_screen(),
        [LauncherCommand::DismissCrash("c1".to_string())]
    );
    rest(&mut rig);
    rig.click("Done");
    rig.harness.run();
    assert!(!rig.app().crash_prompt_open(), "answered for this launch");
}

#[test]
fn not_now_and_dont_ask_answer_the_crash_prompt() {
    let _trace = tracing_guard();
    let crashes = vec![
        crash_at("c1", Timestamp::now() - Duration::minutes(5)),
        crash_at("c0", Timestamp::now() - Duration::days(1)),
    ];
    let mut rig = Rig::new().loaded();
    rig.launched_by_screen();
    rig.launcher.emit(LauncherEvent::Crashes(crashes.clone()));
    rig.harness.run();
    assert!(rig.has_label("2 times, most recently 5 min ago"));
    rig.click(crash::NOT_NOW);
    rig.harness.run();
    assert!(!rig.app().crash_prompt_open());
    assert!(rig.launched_by_screen().is_empty(), "nothing is dismissed");

    let mut rig = Rig::new().loaded();
    rig.launched_by_screen();
    rig.launcher.emit(LauncherEvent::Crashes(crashes.clone()));
    rig.harness.run();
    rig.click(crash::DISMISS_ALL);
    rig.harness.run();
    assert_eq!(
        rig.launched_by_screen(),
        [
            LauncherCommand::DismissCrash("c1".to_string()),
            LauncherCommand::DismissCrash("c0".to_string()),
        ]
    );
    assert!(!rig.app().crash_prompt_open());

    for os in super::about::PLATFORMS {
        let mut rig = rig_on(os);
        rig.launcher.emit(LauncherEvent::Crashes(crashes.clone()));
        rig.harness.run();
        rig.click(crash::CLOSE);
        rig.harness.run();
        assert!(!rig.app().crash_prompt_open(), "{os:?}");
    }

    let mut rig = Rig::new().loaded();
    rig.launcher.emit(LauncherEvent::Crashes(crashes));
    rig.harness.run();
    rig.harness.key_press(Key::Escape);
    rig.harness.run();
    assert!(!rig.app().crash_prompt_open(), "Escape is Not now");
}

#[test]
fn the_crash_prompt_waits_for_other_dialogs() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.harness.state_mut().open_about();
    rig.launcher.emit(LauncherEvent::Crashes(vec![crash_at(
        "c1",
        Timestamp::now(),
    )]));
    rig.harness.run();
    assert!(!rig.app().crash_prompt_open());
    rig.harness.key_press(Key::Escape);
    rig.harness.run();
    rig.harness.state_mut().open_settings(None);
    rig.harness.run();
    assert!(!rig.app().crash_prompt_open());

    // Over the setup sheet, it shows: it is about the last launch.
    let mut user = crate::tests::fixtures::ready_user();
    user.connected = false;
    let mut rig = Setup {
        user: Some(user),
        ..Setup::default()
    }
    .build();
    rig.launcher.emit(LauncherEvent::Crashes(vec![crash_at(
        "c1",
        Timestamp::now(),
    )]));
    rig.harness.run();
    assert!(rig.has_label("Finish setting up"));
    assert!(rig.app().crash_prompt_open());

    // Nor does it show before the launcher says what the user set up, or
    // during first-run setup.
    let mut rig = Setup {
        user: None,
        ..Setup::default()
    }
    .build();
    rig.launcher.emit(LauncherEvent::Crashes(vec![crash_at(
        "c1",
        Timestamp::now(),
    )]));
    rig.harness.run();
    assert!(!rig.app().crash_prompt_open());
}

#[test]
fn the_prompt_says_when_and_each_platform_names_its_file_manager() {
    let now = Timestamp::now();
    let wall = std::time::SystemTime::now();
    assert_eq!(crash::when(&[crash_at("c", now)], wall), "Just now");
    assert_eq!(file_manager(OperatingSystem::Mac), "Show in Finder");
    assert_eq!(file_manager(OperatingSystem::Windows), "Show in Explorer");
    assert_eq!(file_manager(OperatingSystem::Nix), "Show in Files");
}

#[test]
fn details_say_where_issues_go_and_where_the_report_is() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.harness.state_mut().open_report();
    rig.harness.run();
    // No runs, no conversations, and one item with nothing more to say.
    let mut own = items()[..3].to_vec();
    own[2].detail.clear();
    rig.launcher.emit(LauncherEvent::BundleItems(own));
    rig.harness.run();
    assert!(!rig.has_label("RECENT TASKS"));
    assert!(!rig.has_label("CONVERSATIONS"));
    rig.reveal_and_click("Details");
    rig.harness.run();
    assert!(rig.has_label(PRIVATE_NOTE));
    assert!(rig.has_label(REDACTION_NOTE));
    rig.click(CREATE);
    rig.launcher.emit(LauncherEvent::BundleBuilt(Ok(result())));
    rig.harness.run();
    assert!(
        rig.has_label(&result().path.display().to_string()),
        "Details stays open, and now says where the report is"
    );
}
