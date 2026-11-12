//! The conflict sheet: a file only the user can decide how to land, with
//! Keep mine, Use the task's and Compare, one file at a time.

use eframe::egui::Key;
use polywright_core::task::{ConflictChoice, OpenConflict, TaskDisposition, TaskLanding};
use polywright_core::{Command, Event, Subject, TaskId};
use polywright_testkit::tracing_guard;

use egui_kittest::kittest::NodeT;

use super::Rig;
use crate::tests::fixtures::{conflicted_task, open_conflict};
use crate::views::asks_text::{BINARY, KEEP_MINE, NO_REASON, UNDO_ANYWAY, USE_THEIRS};
use crate::views::conflict::{CLOSE, COMPARE, HIDE_COMPARE};
use crate::views::landing::DECIDE;

fn id() -> TaskId {
    TaskId("t1".to_string())
}

/// A loaded rig on History with task `t1` waiting on `conflicts`, its
/// sheet open.
fn sheet_on(conflicts: Vec<OpenConflict>) -> Rig {
    let mut rig = Rig::new().loaded();
    let record = conflicted_task("t1", "Add auth", TaskDisposition::NeedsYou, conflicts);
    rig.emit(Event::Tasks(vec![record]));
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.show("History");
    rig.click("Add auth");
    rig.click(DECIDE);
    rig.commands();
    rig
}

#[test]
fn the_sheet_says_whose_file_it_is_and_why_it_waits() {
    let _trace = tracing_guard();
    let rig = sheet_on(vec![open_conflict(
        "src/App.tsx",
        Some("Both rewrote the header, in different ways."),
    )]);
    assert!(rig.has_label("This task and your edits both changed App.tsx"));
    assert!(rig.has_label("From “Add auth”"));
    assert!(rig.has_label("Both rewrote the header, in different ways."));
    assert!(rig.has_label(KEEP_MINE));
    assert!(rig.has_label(USE_THEIRS));
    assert!(!rig.has_label(BINARY));
}

#[test]
fn keep_mine_and_the_task_s_version_settle_the_file() {
    let _trace = tracing_guard();
    let mut rig = sheet_on(vec![
        open_conflict("src/App.tsx", Some("why")),
        open_conflict("src/b.ts", Some("why")),
    ]);
    assert!(rig.has_label("1 of 2 files waiting for you"));
    rig.click(USE_THEIRS);
    assert_eq!(
        rig.commands(),
        [Command::ResolveConflict {
            task: id(),
            path: "src/App.tsx".to_string(),
            choice: ConflictChoice::UseTheirs,
        }]
    );
    assert!(rig.has_label("Settling the file…"));
    assert!(!rig.has_label(KEEP_MINE), "one choice at a time");

    // The worker settles it: the next file shows.
    let rest = conflicted_task(
        "t1",
        "Add auth",
        TaskDisposition::NeedsYou,
        vec![open_conflict("src/b.ts", Some("Both renamed it."))],
    );
    rig.emit(Event::TaskUpdated(Box::new(rest)));
    rig.harness.run();
    assert!(rig.has_label("This task and your edits both changed b.ts"));
    rig.click(KEEP_MINE);
    assert_eq!(
        rig.commands(),
        [Command::ResolveConflict {
            task: id(),
            path: "src/b.ts".to_string(),
            choice: ConflictChoice::KeepMine,
        }]
    );

    // Nothing left to decide: the sheet closes itself.
    let done = conflicted_task("t1", "Add auth", TaskDisposition::Landed, Vec::new());
    rig.emit(Event::TaskUpdated(Box::new(done)));
    rig.harness.run();
    assert_eq!(rig.project_screen().ui_state.conflict, None);
}

#[test]
fn compare_shows_both_versions_in_the_diff_view() {
    let _trace = tracing_guard();
    let mut rig = sheet_on(vec![open_conflict("src/App.tsx", Some("why"))]);
    rig.click(COMPARE);
    rig.harness.run();
    assert!(rig.has_label("-  <Header compact />"));
    assert!(rig.has_label("+  <Header sticky />"));
    assert!(rig.has_label("1 file changed"));
    rig.click(HIDE_COMPARE);
    rig.harness.run();
    assert!(!rig.has_label("+  <Header sticky />"));
    rig.click(COMPARE);
    rig.harness.run();
    rig.click(KEEP_MINE);
    assert_eq!(
        rig.project_screen()
            .ui_state
            .conflict
            .as_ref()
            .and_then(|sheet| sheet.compare.as_ref()),
        None,
        "a choice puts Compare away"
    );
}

#[test]
fn closing_or_escape_decides_nothing() {
    let _trace = tracing_guard();
    let mut rig = sheet_on(vec![open_conflict("src/App.tsx", Some("why"))]);
    rig.click(CLOSE);
    assert_eq!(rig.project_screen().ui_state.conflict, None);
    assert!(rig.commands().is_empty());
    rig.click(DECIDE);
    assert!(rig.has_label(KEEP_MINE));
    rig.harness.key_press(Key::Escape);
    rig.harness.run();
    assert_eq!(rig.project_screen().ui_state.conflict, None);
    assert!(rig.commands().is_empty());
}

#[test]
fn a_binary_file_or_an_undo_says_so() {
    let _trace = tracing_guard();
    let binary = OpenConflict {
        binary: true,
        compare: String::new(),
        unresolved: Some("  ".to_string()),
        ..open_conflict("assets/logo.png", None)
    };
    let mut rig = sheet_on(vec![binary.clone()]);
    assert!(rig.has_label(BINARY));
    assert!(rig.has_label(NO_REASON), "a blank reason is no reason");
    assert!(
        rig.control(COMPARE).accesskit_node().is_disabled(),
        "nothing to compare"
    );

    let mut undoing = conflicted_task("t1", "Add auth", TaskDisposition::NeedsYou, vec![binary]);
    undoing.landing = Some(TaskLanding {
        undoing: true,
        ..undoing.landing.clone().unwrap_or_default()
    });
    rig.emit(Event::TaskUpdated(Box::new(undoing)));
    rig.harness.run();
    assert!(rig.has_label("Undoing “Add auth” and your edits both changed logo.png"));
    rig.click(UNDO_ANYWAY);
    assert_eq!(
        rig.commands(),
        [Command::ResolveConflict {
            task: id(),
            path: "assets/logo.png".to_string(),
            choice: ConflictChoice::UseTheirs,
        }]
    );
}

#[test]
fn a_refused_choice_can_be_made_again() {
    let _trace = tracing_guard();
    let mut rig = sheet_on(vec![open_conflict("src/App.tsx", Some("why"))]);
    rig.click(KEEP_MINE);
    rig.commands();
    rig.emit(Event::Refused {
        subject: Subject::Task(id()),
        message: "The file changed again; it lands again first.".to_string(),
    });
    rig.harness.run();
    assert!(rig.has_label(KEEP_MINE));
}

#[test]
fn a_sheet_on_a_task_that_is_gone_closes() {
    let _trace = tracing_guard();
    let mut rig = sheet_on(vec![open_conflict("src/App.tsx", Some("why"))]);
    rig.emit(Event::Tasks(Vec::new()));
    rig.harness.run();
    assert_eq!(rig.project_screen().ui_state.conflict, None);
}
