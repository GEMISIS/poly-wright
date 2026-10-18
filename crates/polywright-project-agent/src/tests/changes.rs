//! The Changes view's commands: the task list, a task's diff, and applying or
//! discarding its changes.

use std::path::PathBuf;

use chrono::Utc;
use polywright_core::decision::{DecidedBy, DecisionCategory, DecisionStatus, Door};
use polywright_core::store::StateStore;
use polywright_core::task::{TaskDisposition, TaskRecord, TaskStatus};
use polywright_core::worker::NoticeLevel;
use polywright_core::{Command, Event, TaskId};

use super::support::*;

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
        created_at: Utc::now(),
        status,
        run_id: None,
        result: None,
        disposition,
    }
}

fn rig() -> Rig {
    let rig = Rig::new(Vec::new());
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
    ] {
        rig.store.inner.save_task(&task).unwrap();
    }
    rig
}

fn id(name: &str) -> TaskId {
    TaskId(name.to_string())
}

#[test]
fn the_task_list_and_a_diff_come_from_the_store_and_git() {
    let mut h = rig().start();
    h.send(Command::LoadTasks);
    match h.next("the tasks", &|e| matches!(e, Event::Tasks(_))) {
        Event::Tasks(tasks) => assert_eq!(tasks.len(), 4),
        other => unreachable!("{other:?}"),
    }
    h.send(Command::LoadDiff(id("done")));
    assert_eq!(
        h.next("the diff", &|e| matches!(e, Event::Diff { .. })),
        Event::Diff {
            task: id("done"),
            diff: Ok("diff of polywright/done".to_string())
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
fn applying_merges_the_branch_and_records_the_decision() {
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
    assert_eq!(h.rig.vcs.calls(), vec!["apply polywright/done".to_string()]);
    let saved = h.rig.store.inner.load_tasks().unwrap();
    assert_eq!(saved[0].disposition, TaskDisposition::Applied);

    // Only finished tasks whose changes are pending.
    for task in ["done", "running", "applied", "nope"] {
        h.send(Command::ApplyTask(id(task)));
        assert_eq!(
            h.notice(),
            "Only a finished task whose changes are still pending can be applied or discarded."
        );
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
    assert_eq!(
        h.next("the failure", &|e| matches!(e, Event::Notice { .. })),
        Event::Notice {
            level: NoticeLevel::Error,
            text: "Could not apply \"Task done\": git apply failed: a test failure".to_string(),
        }
    );
    h.rig.vcs.fail.set("discard");
    h.send(Command::DiscardTask(id("done")));
    assert_eq!(
        h.notice(),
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
