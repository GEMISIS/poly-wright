//! The Changes page: the task list, the diff, and confirmed Apply and
//! Discard.

use eframe::egui;
use polywright_core::task::{ChangedFile, FileChange, TaskDisposition, TaskRecord, TaskResult};
use polywright_core::worker::NoticeLevel;
use polywright_core::{Command, Event, TaskId, TaskStatus};
use polywright_testkit::tracing_guard;

use super::Rig;
use crate::tests::fixtures::{finished_task, task, task_at};
use crate::views::changes::{
    APPLY, DISCARD, NO_TASKS, NOT_APPLICABLE, PICK_TASK, can_apply, changed_file, line_colors,
    ordered,
};

fn id(name: &str) -> TaskId {
    TaskId(name.to_string())
}

const DIFF: &str = "diff --git a/app.js b/app.js\n--- a/app.js\n+++ b/app.js\n@@ -1,2 +1,2 @@\n same line\n-old line\n+new line\n";

/// A loaded rig on the Changes page with `tasks`, the drawer closed.
fn changes_with(tasks: Vec<TaskRecord>) -> Rig {
    let mut rig = Rig::new().loaded();
    rig.emit(Event::Tasks(tasks));
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.show("Changes");
    rig
}

fn applied(mut record: TaskRecord) -> TaskRecord {
    record.disposition = TaskDisposition::Applied;
    record
}

#[test]
fn the_list_puts_work_waiting_for_review_first() {
    let _trace = tracing_guard();
    let mut discarded = task_at("d", "Discarded", TaskStatus::Succeeded, 9);
    discarded.disposition = TaskDisposition::Discarded;
    let records = vec![
        applied(task_at("a", "Applied", TaskStatus::Succeeded, 8)),
        task_at("r", "Running", TaskStatus::Running { stage: None }, 7),
        task_at("w1", "Older review", TaskStatus::Succeeded, 1),
        discarded,
        task_at("w2", "Newer review", TaskStatus::Succeeded, 2),
    ];
    let titles: Vec<&str> = ordered(&records)
        .iter()
        .map(|record| record.title.as_str())
        .collect();
    assert_eq!(
        titles,
        [
            "Newer review",
            "Older review",
            "Running",
            "Discarded",
            "Applied"
        ]
    );
    let rig = changes_with(records);
    assert_eq!(rig.label_count("Waiting for your review"), 2);
    assert!(rig.has_label("Working"));
    assert!(rig.has_label("Applied"));
    assert!(rig.has_label("Discarded"));
    assert!(rig.has_label(PICK_TASK));
    assert_eq!(rig.nav_value("Changes"), "2", "work waiting for review");
}

#[test]
fn an_empty_list_says_what_will_appear() {
    let _trace = tracing_guard();
    let rig = changes_with(Vec::new());
    assert!(rig.has_label("No changes to review"));
    assert!(rig.has_label(NO_TASKS));

    let mut loading = Rig::new();
    loading.show("Changes");
    assert!(loading.has_label("Loading tasks…"));
}

#[test]
fn selecting_a_task_loads_and_tints_its_diff() {
    let _trace = tracing_guard();
    let mut record = finished_task("t1", "Add a footer");
    record.result = Some(TaskResult {
        summary: "Added the footer.".to_string(),
        changed_files: vec![ChangedFile {
            path: "app.js".to_string(),
            change: FileChange::Modified,
        }],
        artifacts: Vec::new(),
        cost_micros: None,
        notes: Vec::new(),
    });
    let mut rig = changes_with(vec![record]);
    rig.click("Add a footer");
    assert_eq!(rig.commands(), [Command::LoadDiff(id("t1"))]);
    assert!(rig.has_label("Loading the changes…"));
    assert!(rig.has_label("Added the footer."));
    assert!(rig.has_label("M app.js"));

    rig.emit(Event::Diff {
        task: id("t1"),
        diff: Ok(DIFF.to_string()),
    });
    rig.harness.run();
    assert!(rig.has_label("1 file changed"));
    assert!(rig.has_label("+1"));
    assert!(rig.has_label("−1"));
    for line in [
        "app.js",
        "@@ -1,2 +1,2 @@",
        " same line",
        "-old line",
        "+new line",
    ] {
        assert!(rig.has_label(line), "{line}");
    }
    assert!(!rig.has_label("--- a/app.js"), "folded into the file's bar");
    let p = &crate::theme::DARK;
    use crate::diff::LineKind;
    assert_eq!(line_colors(p, LineKind::Added).0, Some(p.success_subtle));
    assert_eq!(line_colors(p, LineKind::Removed).0, Some(p.danger_subtle));
    assert_eq!(line_colors(p, LineKind::Context).0, None);
    assert_eq!(line_colors(p, LineKind::Removed).1, p.danger);
    assert_eq!(line_colors(p, LineKind::Context).2, p.text_secondary);
}

#[test]
fn a_big_diff_lays_out_only_what_is_in_view() {
    let _trace = tracing_guard();
    let mut rig = changes_with(vec![finished_task("t1", "Big")]);
    rig.click("Big");
    let mut diff = String::from("@@ -1 +1,5000 @@\n");
    for n in 0..5000 {
        diff.push_str(&format!("+line {n}\n"));
    }
    rig.emit(Event::Diff {
        task: id("t1"),
        diff: Ok(diff),
    });
    rig.harness.run();
    assert!(rig.has_label("+line 0"));
    assert!(!rig.has_label("+line 4999"));
}

#[test]
fn an_empty_or_failed_diff_says_so() {
    let _trace = tracing_guard();
    let mut rig = changes_with(vec![finished_task("t1", "Add a footer")]);
    rig.click("Add a footer");
    rig.emit(Event::Diff {
        task: id("t1"),
        diff: Ok(String::new()),
    });
    rig.harness.run();
    assert!(rig.has_label("This task changed no files."));

    rig.emit(Event::Diff {
        task: id("t1"),
        diff: Err("the branch is gone".to_string()),
    });
    rig.harness.run();
    assert!(rig.has_label("Could not read the changes: the branch is gone"));
    assert!(rig.played().is_empty(), "errors are silent");
    rig.commands();
    rig.click("Try again");
    assert_eq!(rig.commands(), [Command::LoadDiff(id("t1"))]);
}

#[test]
fn apply_takes_a_confirmation_and_shows_its_progress() {
    let _trace = tracing_guard();
    let mut rig = changes_with(vec![finished_task("t1", "Add a footer")]);
    rig.click("Add a footer");
    rig.commands();

    rig.click("Apply changes");
    assert!(rig.has_label(APPLY.title));
    assert!(rig.has_label(APPLY.body));
    rig.click("Cancel");
    assert!(!rig.has_label(APPLY.title));
    assert!(rig.commands().is_empty());

    rig.click("Apply changes");
    rig.click("Apply");
    assert_eq!(rig.commands(), [Command::ApplyTask(id("t1"))]);
    assert!(rig.has_label("Applying the changes…"));

    rig.emit(Event::TaskUpdated(Box::new(applied(finished_task(
        "t1",
        "Add a footer",
    )))));
    rig.harness.run();
    assert!(!rig.has_label("Applying the changes…"));
    assert!(!rig.has_label("Apply changes"));
    assert!(rig.has_label("Applied"));
}

#[test]
fn a_confirmation_closed_by_escape_sends_nothing() {
    let _trace = tracing_guard();
    let mut rig = changes_with(vec![finished_task("t1", "Add a footer")]);
    rig.click("Add a footer");
    rig.commands();
    rig.click("Discard");
    assert!(rig.has_label(DISCARD.title));
    rig.harness.key_press(egui::Key::Escape);
    rig.harness.run();
    assert!(!rig.has_label(DISCARD.title));
    assert_eq!(rig.project_screen().ui_state.confirm, None);
    assert!(rig.commands().is_empty());
}

#[test]
fn a_refused_apply_is_explained_by_a_notice_and_can_be_tried_again() {
    let _trace = tracing_guard();
    let mut rig = changes_with(vec![finished_task("t1", "Add a footer")]);
    rig.click("Add a footer");
    rig.click("Apply changes");
    rig.click("Apply");
    rig.emit(Event::Notice {
        level: NoticeLevel::Warning,
        text: "Your working tree has conflicting changes.".to_string(),
    });
    rig.emit(Event::Notice {
        level: NoticeLevel::Info,
        text: "For your information.".to_string(),
    });
    rig.emit(Event::Notice {
        level: NoticeLevel::Error,
        text: "That failed.".to_string(),
    });
    rig.harness.run();
    assert!(rig.has_label("Your working tree has conflicting changes."));
    assert!(rig.has_label("Apply changes"));
    rig.click("Dismiss notice 1");
    assert!(!rig.has_label("Your working tree has conflicting changes."));
    assert!(rig.has_label("That failed."));
}

#[test]
fn changes_with_problems_list_them_and_can_only_be_discarded() {
    let _trace = tracing_guard();
    let mut record = finished_task("t1", "Add a footer");
    if let Some(result) = record.result.as_mut() {
        result.notes = vec!["Could not commit the task's changes: disk full".to_string()];
    }
    let mut rig = changes_with(vec![record]);
    rig.click("Add a footer");
    assert!(rig.has_label("Could not commit the task's changes: disk full"));
    assert!(rig.has_label(NOT_APPLICABLE));
    assert!(!rig.has_label("Apply changes"));
    assert!(rig.has_label("Discard"));

    let mut no_result = finished_task("t2", "No result");
    no_result.result = None;
    assert!(can_apply(&no_result));
    assert!(can_apply(&finished_task("t3", "Clean")));
}

#[test]
fn discard_takes_a_confirmation_too() {
    let _trace = tracing_guard();
    let mut rig = changes_with(vec![finished_task("t1", "Add a footer")]);
    rig.click("Add a footer");
    rig.commands();
    rig.click("Discard");
    rig.click("Discard changes");
    assert_eq!(rig.commands(), [Command::DiscardTask(id("t1"))]);
    assert!(rig.has_label("Discarding the changes…"));
}

#[test]
fn running_and_decided_tasks_offer_no_actions() {
    let _trace = tracing_guard();
    let mut rig = changes_with(vec![
        task("r", "Running", TaskStatus::Running { stage: None }),
        applied(finished_task("a", "Done before")),
    ]);
    rig.click("Running");
    assert!(!rig.has_label("Apply changes"));
    rig.click("Done before");
    assert!(!rig.has_label("Apply changes"));
}

#[test]
fn a_selected_task_that_disappears_says_so() {
    let _trace = tracing_guard();
    let mut rig = changes_with(vec![finished_task("t1", "Add a footer")]);
    rig.click("Add a footer");
    rig.emit(Event::Tasks(vec![finished_task("t2", "Another")]));
    rig.harness.run();
    assert!(rig.has_label(PICK_TASK));
}

#[test]
fn without_a_worker_the_diff_can_be_asked_for_again() {
    let _trace = tracing_guard();
    let mut rig = changes_with(vec![finished_task("t1", "Add a footer")]);
    rig.endpoint().clear();
    rig.click("Add a footer");
    assert!(rig.has_label("Load changes"));
    rig.click("Load changes");
    assert!(rig.has_label("Load changes"));
}

#[test]
fn every_kind_of_change_has_a_letter() {
    let file = |change| ChangedFile {
        path: "a".to_string(),
        change,
    };
    assert_eq!(changed_file(&file(FileChange::Added)), "A a");
    assert_eq!(changed_file(&file(FileChange::Modified)), "M a");
    assert_eq!(changed_file(&file(FileChange::Deleted)), "D a");
    assert_eq!(changed_file(&file(FileChange::Other)), "R a");
}

#[test]
fn each_task_says_where_it_stands_failures_first() {
    use crate::theme::Tone;
    use crate::views::changes::row_state;
    let failed = task(
        "f",
        "F",
        TaskStatus::Failed {
            message: "x".to_string(),
        },
    );
    assert_eq!(row_state(&failed), ("Failed", Tone::Danger));
    assert_eq!(
        row_state(&task("c", "C", TaskStatus::Cancelled)),
        ("Cancelled", Tone::Neutral)
    );
    let asking = task(
        "n",
        "N",
        TaskStatus::NeedsAttention {
            reason: "approve".to_string(),
        },
    );
    assert_eq!(row_state(&asking), ("Needs your input", Tone::Warning));
    assert_eq!(
        row_state(&task("q", "Q", TaskStatus::Queued)),
        ("Working", Tone::Info)
    );
}

#[test]
fn a_diff_reads_as_files_hunks_and_numbered_lines() {
    use crate::diff::{LineKind, parse};
    use crate::views::changes::{Row, hunk_starts, rows};
    let diff = "@@ -3 +3 @@\n-lonely\ndiff --git a/new.txt b/new.txt\nnew file mode 100644\n\
        --- /dev/null\n+++ b/new.txt\n@@ -0,0 +1,2 @@\n+one\n+two\n\
        diff --git a/gone.txt b/gone.txt\ndeleted file mode 100644\n@@ -5,2 +4,0 @@\n-a\n kept\n\
        diff --git a/old.txt b/moved.txt\nrename from old.txt\nrename to moved.txt\n";
    let lines = parse(diff);
    let drawn = rows(&lines);
    assert_eq!(drawn[0], Row::Hunk("@@ -3 +3 @@"));
    assert_eq!(
        drawn[1],
        Row::Line {
            kind: LineKind::Removed,
            old: Some(3),
            new: None,
            text: "lonely",
        },
        "a line before any file still counts"
    );
    assert_eq!(
        drawn[2],
        Row::File {
            path: "new.txt",
            note: Some("new"),
            added: 2,
            removed: 0,
        }
    );
    assert_eq!(
        drawn[5],
        Row::Line {
            kind: LineKind::Added,
            old: None,
            new: Some(2),
            text: "two",
        }
    );
    assert_eq!(drawn[6], Row::Gap);
    assert!(matches!(
        drawn[7],
        Row::File {
            note: Some("deleted"),
            removed: 1,
            ..
        }
    ));
    assert_eq!(
        drawn[10],
        Row::Line {
            kind: LineKind::Context,
            old: Some(6),
            new: Some(4),
            text: "kept",
        }
    );
    assert!(matches!(
        drawn[12],
        Row::File {
            path: "moved.txt",
            note: Some("renamed"),
            ..
        }
    ));
    assert_eq!(hunk_starts("@@ nonsense @@"), (1, 1));
    assert_eq!(hunk_starts("@@ -12,4 +40 @@ fn x"), (12, 40));
}

#[test]
fn a_big_diff_draws_every_kind_of_row() {
    let _trace = tracing_guard();
    let mut rig = changes_with(vec![finished_task("t1", "Big")]);
    rig.click("Big");
    let diff = "diff --git a/a.txt b/a.txt\nnew file mode 100644\n@@ -0,0 +1 @@\n+a\n\
        diff --git a/b.txt b/b.txt\n@@ -1 +1 @@\n-b\n+c\n";
    rig.emit(Event::Diff {
        task: id("t1"),
        diff: Ok(diff.to_string()),
    });
    rig.harness.run();
    for label in ["a.txt", "b.txt", "+a", "-b", "+c"] {
        assert!(rig.has_label(label), "{label}");
    }
    assert!(rig.has_label("2 files changed"));
}

#[test]
fn a_failed_or_running_task_says_so_in_the_list_and_its_detail() {
    let _trace = tracing_guard();
    let failed = task(
        "f",
        "Broke",
        TaskStatus::Failed {
            message: "x".to_string(),
        },
    );
    let running = task(
        "r",
        "Busy",
        TaskStatus::Running {
            stage: Some("testing".to_string()),
        },
    );
    let mut rig = changes_with(vec![failed, running]);
    assert!(rig.has_label("Failed"));
    rig.click("Busy");
    assert!(rig.has_label("Running · Checking"), "the stage, in a word");
}
