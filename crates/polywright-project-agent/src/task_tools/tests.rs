//! The task tools' pure parts: what a dispatch hears, task_status's report,
//! and what a follow-up's specialist is told.

use std::path::PathBuf;

use polywright_core::clock::Duration;
use polywright_core::task::{TaskDisposition, TaskResult, TaskStatus};

use super::*;

#[test]
fn a_dispatch_that_began_says_whether_it_started_or_is_held() {
    let task = TaskId("task_7".to_string());
    let started = Began::Started(task.clone());
    assert_eq!(started.words("Fix"), "Started “Fix” (task task_7)");
    assert_eq!(started.task(), Some(task.clone()));
    assert_eq!(Began::Held.words("Fix"), crate::capabilities::held("Fix"));
    assert_eq!(Began::Held.task(), None);
    // Started on a model PolyWright can't vouch for: said after.
    let noted = Began::Noted(task.clone(), "It may not edit.".to_string());
    assert_eq!(
        noted.words("Fix"),
        "Started “Fix” (task task_7) It may not edit."
    );
    assert_eq!(noted.task(), Some(task));
    // Nothing started: the words are all.
    let unmet = Began::Unmet("Nothing ran.".to_string());
    assert_eq!(unmet.words("Fix"), "Nothing ran.");
    assert_eq!(unmet.task(), None);
}

fn record(status: TaskStatus, result: Option<TaskResult>) -> TaskRecord {
    TaskRecord {
        id: TaskId("task_7".to_string()),
        conversation: None,
        specialist: "coder".to_string(),
        title: "App preview panel".to_string(),
        instructions: "Show the app in a panel.".to_string(),
        constraints: Vec::new(),
        workdir: PathBuf::from("w"),
        branch: None,
        base: None,
        created_at: Timestamp::now(),
        status,
        run_id: None,
        result,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
    }
}

fn done() -> TaskResult {
    TaskResult {
        summary: "Added the panel.".to_string(),
        ..TaskResult::default()
    }
}

#[test]
fn a_dispatch_hears_its_task_started() {
    assert_eq!(
        started("App preview panel", &TaskId("task_7".to_string())),
        "Started “App preview panel” (task task_7)"
    );
}

#[test]
fn ages_read_as_words() {
    let cases = [
        (-3, "just now"),
        (0, "just now"),
        (1, "a minute ago"),
        (2, "2 minutes ago"),
        (59, "59 minutes ago"),
        (60, "an hour ago"),
        (119, "an hour ago"),
        (120, "2 hours ago"),
        (300, "5 hours ago"),
    ];
    for (minutes, words) in cases {
        assert_eq!(ago(minutes), words, "{minutes}");
    }
}

#[test]
fn a_running_task_s_report_says_where_it_stands_and_what_it_was_asked() {
    let mut running = record(
        TaskStatus::Running {
            stage: Some("build".to_string()),
        },
        None,
    );
    let now = running.created_at + Duration::minutes(4);
    assert_eq!(
        status_report(&running, now),
        "Task [task_7]: “App preview panel”, by the coder specialist, started 4 minutes ago.\n\
         Status: running: build.\nIt was asked: Show the app in a panel."
    );
    running.sub_agents = 2;
    assert!(
        status_report(&running, now)
            .contains("Status: running: build.\nSub-agents running: 2.\nIt was asked:")
    );
    // Ended with no result to show: where it stands is all there is.
    let bare = record(TaskStatus::Cancelled, None);
    assert!(status_report(&bare, bare.created_at).ends_with(
        "started just now.\nStatus: cancelled.\nIt was asked: Show the app in a panel."
    ));
}

#[test]
fn a_finished_task_s_report_is_its_result() {
    let finished = record(TaskStatus::Succeeded, Some(done()));
    let report = status_report(&finished, finished.created_at + Duration::minutes(1));
    assert_eq!(
        report,
        format!(
            "Task [task_7]: “App preview panel”, by the coder specialist, started a minute ago.\n{}",
            task_report(&finished, &done())
        )
    );
    assert!(
        report.contains("succeeded.\nSummary: Added the panel.\n"),
        "{report}"
    );
}

#[test]
fn a_follow_up_is_told_what_the_earlier_task_did() {
    let finished = record(TaskStatus::Succeeded, Some(done()));
    assert_eq!(
        seed(&finished),
        format!(
            "This follows up on an earlier task [task_7]. What it did:\n{}",
            task_report(&finished, &done())
        )
    );
    // One with no result is reported as giving no summary.
    let failed = record(
        TaskStatus::Failed {
            message: "boom".to_string(),
        },
        None,
    );
    assert!(
        seed(&failed).contains("failed: boom.\nSummary: (the specialist gave no summary)"),
        "{}",
        seed(&failed)
    );
}

#[test]
fn a_task_is_found_by_its_id() {
    let tasks = vec![record(TaskStatus::Succeeded, None)];
    assert_eq!(
        find(&tasks, "task_7").map(|task| &task.title),
        Ok(&tasks[0].title)
    );
    assert_eq!(
        find(&tasks, "task_8"),
        Err(
            "There is no task [task_8]. The `tasks` context shows each task's id in brackets, \
             and task_status without a task lists them all."
                .to_string()
        )
    );
}
