//! The Changes view's commands: the task list, a task's diff, and applying or
//! discarding its changes.

use std::path::PathBuf;

use chrono::Utc;
use polywright_core::decision::{DecidedBy, DecisionCategory, DecisionStatus, Door};
use polywright_core::store::StateStore;
use polywright_core::task::{TaskDisposition, TaskRecord, TaskResult, TaskStatus};
use polywright_core::worker::NoticeLevel;
use polywright_core::{Command, Event, Subject, TaskId};

use super::support::*;
use crate::tasks::{DISCARDED, NOT_PENDING};

fn record(id: &str, status: TaskStatus, disposition: TaskDisposition) -> TaskRecord {
    TaskRecord {
        id: TaskId(id.to_string()),
        conversation: None,
        specialist: "coder".to_string(),
        title: format!("Task {id}"),
        instructions: "Do it".to_string(),
        constraints: Vec::new(),
        workdir: PathBuf::from(format!("/work/{id}")),
        branch: Some(format!("polywright/{id}")),
        base: Some(BASE.to_string()),
        created_at: Utc::now(),
        status,
        run_id: None,
        result: None,
        disposition,
        sub_agents: 0,
        auto_approved: Vec::new(),
    }
}

fn rig() -> Rig {
    let rig = Rig::new(Vec::new());
    let mut unsaved = record("unsaved", TaskStatus::Succeeded, TaskDisposition::Pending);
    unsaved.result = Some(TaskResult {
        notes: vec!["PolyWright could not commit the task's changes: disk full".to_string()],
        ..TaskResult::default()
    });
    let mut old = record("old", TaskStatus::Succeeded, TaskDisposition::Pending);
    old.base = None;
    for task in [
        record("done", TaskStatus::Succeeded, TaskDisposition::Pending),
        record(
            "failed",
            TaskStatus::Failed {
                message: "x".to_string(),
            },
            TaskDisposition::Pending,
        ),
        record(
            "running",
            TaskStatus::Running { stage: None },
            TaskDisposition::Pending,
        ),
        record("applied", TaskStatus::Succeeded, TaskDisposition::Applied),
        record("thrown", TaskStatus::Succeeded, TaskDisposition::Discarded),
        unsaved,
        old,
    ] {
        rig.store.inner.save_task(&task).unwrap();
    }
    rig
}

fn id(name: &str) -> TaskId {
    TaskId(name.to_string())
}

fn subject(name: &str) -> Subject {
    Subject::Task(id(name))
}

#[test]
fn the_task_list_and_a_diff_come_from_the_store_and_git() {
    let mut h = rig().start();
    h.send(Command::LoadTasks);
    match h.next("the tasks", &|e| matches!(e, Event::Tasks(_))) {
        Event::Tasks(tasks) => assert_eq!(tasks.len(), 7),
        other => unreachable!("{other:?}"),
    }
    // The diff runs from the commit the task started from.
    h.send(Command::LoadDiff(id("done")));
    assert_eq!(
        h.next("the diff", &|e| matches!(e, Event::Diff { .. })),
        Event::Diff {
            task: id("done"),
            diff: Ok(format!("diff of polywright/done since {BASE}"))
        }
    );
    // An old record without a base compares with where the branch diverged.
    h.send(Command::LoadDiff(id("old")));
    assert_eq!(
        h.next("the old diff", &|e| matches!(e, Event::Diff { .. })),
        Event::Diff {
            task: id("old"),
            diff: Ok("diff of polywright/old since -".to_string())
        }
    );
    h.send(Command::LoadDiff(id("nope")));
    assert_eq!(
        h.next("no diff", &|e| matches!(e, Event::Diff { .. })),
        Event::Diff {
            task: id("nope"),
            diff: Err("There are no changes to show for task nope.".to_string())
        }
    );
    h.rig.vcs.fail.set("diff");
    h.send(Command::LoadDiff(id("done")));
    assert_eq!(
        h.next("a failed diff", &|e| matches!(e, Event::Diff { .. })),
        Event::Diff {
            task: id("done"),
            diff: Err("git diff failed: a test failure".to_string())
        }
    );
    h.rig.store.fail.set("load_tasks");
    h.send(Command::LoadTasks);
    assert!(h.notice().starts_with("Could not read the task records: "));
    h.stop();
}

#[test]
fn discarded_changes_have_no_diff() {
    let mut h = rig().start();
    h.send(Command::LoadDiff(id("thrown")));
    assert_eq!(
        h.next("the notice", &|e| matches!(e, Event::Notice { .. })),
        Event::Notice {
            level: NoticeLevel::Info,
            text: DISCARDED.to_string(),
        }
    );
    assert_eq!(h.refused(&subject("thrown")), DISCARDED);
    h.sync();
    assert_eq!(h.count(&|e| matches!(e, Event::Diff { .. })), 0);
    h.stop();
}

#[test]
fn applying_merges_the_branch_removes_its_worktree_and_records_the_decision() {
    let mut h = rig().start();
    h.send(Command::ApplyTask(id("done")));
    let decision = match h.next("the decision", &|e| matches!(e, Event::DecisionRecorded(_))) {
        Event::DecisionRecorded(record) => record,
        other => unreachable!("{other:?}"),
    };
    assert_eq!(decision.summary, "Applied \"Task done\"");
    assert_eq!(decision.choice, "Merge polywright/done into the project");
    assert_eq!(
        (
            decision.decided_by,
            decision.category,
            decision.door,
            decision.status
        ),
        (
            DecidedBy::User,
            DecisionCategory::Code,
            Door::TwoWay,
            DecisionStatus::Accepted
        )
    );
    assert_eq!(decision.revert.as_deref(), Some("git revert the merge"));
    assert_eq!(decision.task, Some(id("done")));
    match h.next("the record", &|e| matches!(e, Event::TaskUpdated(_))) {
        Event::TaskUpdated(task) => assert_eq!(task.disposition, TaskDisposition::Applied),
        other => unreachable!("{other:?}"),
    }
    assert_eq!(
        h.rig.vcs.calls(),
        vec![
            "apply polywright/done".to_string(),
            format!("remove {}", PathBuf::from("/work/done").display()),
        ]
    );
    let saved = h.rig.store.inner.load_tasks().unwrap();
    assert_eq!(saved[0].disposition, TaskDisposition::Applied);

    // Only finished tasks whose changes are pending.
    for task in ["done", "running", "applied", "nope"] {
        h.send(Command::ApplyTask(id(task)));
        assert_eq!(h.notice(), NOT_PENDING);
        assert_eq!(h.refused(&subject(task)), NOT_PENDING);
    }
    h.stop();
}

#[test]
fn changes_that_were_not_committed_are_never_applied() {
    let mut h = rig().start();
    h.send(Command::ApplyTask(id("unsaved")));
    let message = h.notice();
    assert_eq!(
        message,
        "This task's changes were not committed: PolyWright could not commit the task's \
         changes: disk full"
    );
    assert_eq!(h.refused(&subject("unsaved")), message);
    // Discarding them is fine.
    h.send(Command::DiscardTask(id("unsaved")));
    match h.next("the record", &|e| matches!(e, Event::TaskUpdated(_))) {
        Event::TaskUpdated(task) => assert_eq!(task.disposition, TaskDisposition::Discarded),
        other => unreachable!("{other:?}"),
    }
    assert_eq!(
        h.rig.vcs.calls(),
        vec!["discard polywright/unsaved".to_string()]
    );
    h.stop();
}

#[test]
fn a_worktree_that_cannot_be_removed_after_applying_is_reported() {
    let mut h = rig().start();
    h.rig.vcs.fail.set("remove");
    h.send(Command::ApplyTask(id("done")));
    assert_eq!(
        h.notice(),
        "Applied \"Task done\", but its worktree could not be removed: git remove failed: a \
         test failure"
    );
    match h.next("the record", &|e| matches!(e, Event::TaskUpdated(_))) {
        Event::TaskUpdated(task) => assert_eq!(task.disposition, TaskDisposition::Applied),
        other => unreachable!("{other:?}"),
    }
    h.stop();
}

#[test]
fn discarding_removes_the_worktree_and_branch() {
    let mut h = rig().start();
    h.send(Command::DiscardTask(id("failed")));
    match h.next("the record", &|e| matches!(e, Event::TaskUpdated(_))) {
        Event::TaskUpdated(task) => assert_eq!(task.disposition, TaskDisposition::Discarded),
        other => unreachable!("{other:?}"),
    }
    assert_eq!(
        h.rig.vcs.calls(),
        vec!["discard polywright/failed".to_string()]
    );
    assert!(
        !h.all()
            .iter()
            .any(|e| matches!(e, Event::DecisionRecorded(_)))
    );
    h.stop();
}

#[test]
fn git_and_store_failures_are_reported() {
    let mut h = rig().start();
    h.rig.vcs.fail.set("apply");
    h.send(Command::ApplyTask(id("done")));
    let text = "Could not apply \"Task done\": git apply failed: a test failure".to_string();
    assert_eq!(
        h.next("the failure", &|e| matches!(e, Event::Notice { .. })),
        Event::Notice {
            level: NoticeLevel::Error,
            text: text.clone(),
        }
    );
    assert_eq!(h.refused(&subject("done")), text);
    h.rig.vcs.fail.set("discard");
    h.send(Command::DiscardTask(id("done")));
    assert_eq!(
        h.refused(&subject("done")),
        "Could not discard \"Task done\": git discard failed: a test failure"
    );
    h.rig.vcs.fail.clear("discard");
    h.rig.store.fail.set("save_task");
    h.send(Command::DiscardTask(id("done")));
    assert!(h.notice().starts_with("Could not save to .polywright/: "));
    match h.next("the record", &|e| matches!(e, Event::TaskUpdated(_))) {
        Event::TaskUpdated(task) => assert_eq!(task.disposition, TaskDisposition::Discarded),
        other => unreachable!("{other:?}"),
    }
    h.stop();
}
