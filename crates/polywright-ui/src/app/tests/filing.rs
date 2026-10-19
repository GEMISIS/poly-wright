//! Report a problem with GitHub in reach: a draft's conversation and its
//! way out, the review of exactly what will be filed, filing, a filed
//! issue, and the fall back to the browser.

use eframe::egui::OutputCommand;
use polywright_core::diagnostics::{BugDraft, BundleFile, issue_body};
use polywright_core::launcher::{LauncherCommand, LauncherEvent};
use polywright_core::{Command, Event, Subject};
use polywright_testkit::tracing_guard;

use super::Rig;
use crate::screens::report::filing::{
    EXCLUDE, EXCLUDED, IN_BROWSER, INCLUDED, NOT_FILED, OPEN_FILED, REVIEW,
};
use crate::screens::report::tests::{items, result};
use crate::screens::report::{FILE_ON_GITHUB, OPEN_ISSUE, Stage};

/// Move the pointer off the dialog between clicks (see `report::rest`).
fn rest(rig: &mut Rig) {
    rig.harness.hover_at(eframe::egui::pos2(5.0, 5.0));
    rig.harness.run();
}

/// A project window whose task runner reaches GitHub, with Report a problem
/// open, its list in, and the report asked for.
fn asked() -> Rig {
    let mut rig = Rig::new().loaded();
    rig.emit(Event::Integrations { github_mcp: true });
    rig.harness.run();
    rig.harness.state_mut().open_report();
    rig.harness.run();
    rig.launcher.emit(LauncherEvent::BundleItems(items()));
    rig.harness.run();
    rig.type_into(
        eframe::egui::accesskit::Role::MultilineTextInput,
        "What happened?",
        "It broke.",
    );
    rig.launched_by_screen();
    rig.commands();
    rig.click(FILE_ON_GITHUB);
    rig.harness.run();
    rig
}

fn files() -> Vec<BundleFile> {
    vec![BundleFile {
        name: "system.md".to_string(),
        text: "- Version: 0.1.0".to_string(),
    }]
}

/// The report built and read back: the review shows.
fn reviewing() -> Rig {
    let mut rig = asked();
    rig.launcher.emit(LauncherEvent::BundleBuilt(Ok(result())));
    rig.harness.run();
    rig.launcher.emit(LauncherEvent::BundleFiles {
        path: result().path,
        files: files(),
    });
    rig.harness.run();
    rest(&mut rig);
    rig
}

fn state(rig: &Rig) -> &crate::screens::report::Report {
    rig.app().shell.report.as_ref().expect("the dialog is open")
}

#[test]
fn nothing_is_filed_before_the_user_sees_it_word_for_word() {
    let _trace = tracing_guard();
    let mut rig = asked();
    let built = rig.launched_by_screen();
    assert!(matches!(
        built.as_slice(),
        [LauncherCommand::BuildBundle(_)]
    ));
    rig.launcher.emit(LauncherEvent::BundleBuilt(Ok(result())));
    rig.harness.run();
    assert!(rig.has_label("Reading the report…"));
    rest(&mut rig);
    rig.click(FILE_ON_GITHUB);
    assert!(rig.commands().is_empty(), "not before the body is shown");

    rig.launcher.emit(LauncherEvent::BundleFiles {
        path: result().path,
        files: files(),
    });
    rig.harness.run();
    assert!(rig.has_label(REVIEW));
    let draft = state(&rig).draft.clone().expect("a draft");
    let body = issue_body(&draft, &result(), &files());
    assert!(rig.has_label(&body), "the exact body");
    assert!(rig.has_label("It broke."), "the exact title");

    rest(&mut rig);
    rig.click(FILE_ON_GITHUB);
    rig.harness.run();
    let sent = rig.commands();
    assert_eq!(
        sent,
        [Command::FileBugReport {
            draft,
            bundle: result()
        }]
    );
    assert!(rig.has_label("Filing it on GitHub…"));

    let url = "https://github.com/GEMISIS/poly-wright/issues/7".to_string();
    rig.emit(Event::BugReportFiled { url: url.clone() });
    rig.harness.run();
    assert!(rig.has_label("Filed on GitHub"));
    assert!(rig.has_label(&url));
    rest(&mut rig);
    rig.control(OPEN_FILED).click();
    rig.harness.step();
    let opened = rig
        .harness
        .output()
        .platform_output
        .commands
        .iter()
        .find_map(|command| match command {
            OutputCommand::OpenUrl(open) => Some(open.url.clone()),
            _ => None,
        });
    assert_eq!(opened, Some(url));
    rig.harness.run();
    rig.click("Done");
    rig.harness.run();
    assert!(!rig.app().report_open());
}

#[test]
fn a_refused_filing_falls_back_to_the_browser_and_says_why() {
    let _trace = tracing_guard();
    let mut rig = reviewing();
    rig.click(FILE_ON_GITHUB);
    rig.harness.run();
    rig.commands();
    rig.emit(Event::Refused {
        subject: Subject::BugReport,
        message: "The task runner has no GitHub server set up.".to_string(),
    });
    rig.harness.run();
    assert!(matches!(state(&rig).stage, Stage::Done(_)));
    assert!(rig.has_label(NOT_FILED));
    assert!(rig.has_label("The task runner has no GitHub server set up."));
    assert!(rig.has_label(OPEN_ISSUE));
}

#[test]
fn the_browser_can_be_chosen_instead_while_reviewing() {
    let _trace = tracing_guard();
    let mut rig = reviewing();
    rig.click(IN_BROWSER);
    rig.harness.run();
    assert!(matches!(state(&rig).stage, Stage::Done(_)));
    assert!(!rig.has_label(NOT_FILED));
    rest(&mut rig);
    rig.click("Done");
    rig.harness.run();

    let mut rig = reviewing();
    rig.click("Cancel");
    rig.harness.run();
    assert!(!rig.app().report_open());
}

#[test]
fn a_drafted_conversation_shows_a_warning_and_one_click_out() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.emit(Event::BugReportDraft(BugDraft {
        title: "Login spins".to_string(),
        description: "It never finishes.".to_string(),
        include_conversation: true,
        runs: Vec::new(),
    }));
    rig.harness.run();
    rig.launcher.emit(LauncherEvent::BundleItems(items()));
    rig.harness.run();
    assert!(rig.has_label(INCLUDED));
    assert!(state(&rig).conversation_included());
    rig.reveal_and_click(EXCLUDE);
    rig.harness.run();
    assert!(rig.has_label(EXCLUDED));
    assert!(!state(&rig).conversation_included());
    rest(&mut rig);
    rig.reveal_and_click(EXCLUDE);
    rig.harness.run();
    assert!(rig.has_label(INCLUDED));
    assert!(state(&rig).conversation_included());
}
