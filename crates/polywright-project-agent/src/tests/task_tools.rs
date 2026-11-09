//! The Project Agent's tools for the tasks it runs, end to end: asking where
//! a task stands, stopping one (from the tool and from its card's command),
//! and following one up with a new task.

use polywright_backend::TaskEvent;
use polywright_backend::fake::FakeBackendCall;
use polywright_backend::tools::{DISPATCH_SPECIALIST, FOLLOW_UP_TASK, STOP_TASK, TASK_STATUS};
use polywright_core::conversation::MessageContent;
use polywright_core::decision::AutonomyLevel;
use polywright_core::settings::UserSettings;
use polywright_core::store::StateStore;
use polywright_core::task::{TaskResult, TaskStatus};
use polywright_core::{Command, Event, Subject, TaskId};
use polywright_testkit::wait_until;
use serde_json::json;

use super::support::*;
use crate::tasks::{NOT_RUNNING, task_report};

/// A harness whose Project Agent has dispatched the coder on "Make it
/// blue", said "Started.", and gone idle while the task runs.
pub(crate) fn running(rig: Rig) -> (Harness, TaskId) {
    rig.reasoner.push(calls(vec![call(
        "d",
        DISPATCH_SPECIALIST,
        dispatch_args("coder"),
    )]));
    rig.reasoner.push(reply("Started."));
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Make it blue");
    let task = h.task_started();
    h.turn_finished();
    (h, task)
}

/// Have the Project Agent make `items` when the user next writes, then say
/// "Here.", and return each call's result.
pub(crate) fn ask(
    h: &mut Harness,
    items: Vec<polywright_backend::TurnItem>,
) -> Vec<(String, bool)> {
    let ids: Vec<String> = items
        .iter()
        .filter_map(|item| match item {
            polywright_backend::TurnItem::ToolCall { id, .. } => Some(id.clone()),
            _ => None,
        })
        .collect();
    let before = h.rig.reasoner.request_count();
    h.rig.reasoner.push(calls(items));
    h.rig.reasoner.push(reply("Here."));
    let conversation = h.open();
    h.say(&conversation, "What about my tasks?");
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: "Here.".to_string(),
        }
    });
    h.turn_finished();
    let request = h.requests(before + 2)[before + 1].clone();
    ids.iter().map(|id| result_of(&request, id)).collect()
}

pub(crate) fn finish(h: &Harness, task: &TaskId, status: TaskStatus, summary: &str) {
    h.rig.backend.emit(
        task,
        TaskEvent::Finished {
            task: task.clone(),
            status,
            result: Some(TaskResult {
                summary: summary.to_string(),
                ..TaskResult::default()
            }),
        },
    );
}

/// Wait for `task`'s card.
pub(crate) fn card(h: &mut Harness, task: &TaskId) {
    h.message(
        "the task's card",
        &|c| matches!(c, MessageContent::TaskFinished { task: t, .. } if t == task),
    );
}

#[test]
fn task_status_reports_one_task_or_all_of_them() {
    let (mut h, task) = running(Rig::new(Vec::new()));
    h.rig.backend.emit(
        &task,
        TaskEvent::SubAgents {
            task: task.clone(),
            running: 2,
        },
    );
    h.next(
        "its sub-agents",
        &|e| matches!(e, Event::TaskUpdated(r) if r.sub_agents == 2),
    );
    let got = ask(
        &mut h,
        vec![
            call("one", TASK_STATUS, json!({"task": task.0})),
            call("all", TASK_STATUS, json!({})),
            call("gone", TASK_STATUS, json!({"task": "task_gone"})),
        ],
    );
    assert_eq!(
        got[0],
        (
            format!(
                "Task [{}]: “Make it blue”, by the coder specialist, started just now.\n\
                 Status: queued.\nSub-agents running: 2.\nIt was asked: Change the accent \
                 colour to blue",
                task.0
            ),
            false
        )
    );
    // Every task is listed in the `tasks` region, which the result points at.
    assert_eq!(
        got[1],
        (
            "[The tasks are in your context under [tasks], as they are now.]".to_string(),
            false
        )
    );
    assert!(got[2].1);
    assert!(
        got[2].0.starts_with("There is no task [task_gone]."),
        "{}",
        got[2].0
    );

    // Finished: its whole report.
    finish(&h, &task, TaskStatus::Succeeded, "The accent is blue.");
    card(&mut h, &task);
    let got = ask(
        &mut h,
        vec![call("one-done", TASK_STATUS, json!({"task": task.0}))],
    );
    let saved = h.rig.store.inner.load_tasks().unwrap();
    let result = saved[0].result.clone().unwrap();
    assert!(
        got[0].0.ends_with(&task_report(&saved[0], &result)),
        "{}",
        got[0].0
    );

    // The records cannot be read.
    h.rig.store.fail.set("load_tasks");
    let got = ask(&mut h, vec![call("all-unread", TASK_STATUS, json!({}))]);
    assert!(got[0].1);
    assert!(
        got[0].0.starts_with("Could not read the task records: "),
        "{}",
        got[0].0
    );
    h.stop();
}

#[test]
fn stop_task_stops_a_running_task_and_refuses_one_that_has_ended() {
    let (mut h, task) = running(Rig::new(Vec::new()));
    let got = ask(
        &mut h,
        vec![call("stop", STOP_TASK, json!({"task": task.0}))],
    );
    assert_eq!(
        got[0],
        (
            format!(
                "Stopping “Make it blue” [{}]. What it did so far is discarded. Its card in the \
                 conversation shows when it has stopped.",
                task.0
            ),
            false
        )
    );
    let backend = h.rig.backend.clone();
    let cancelled = FakeBackendCall::Cancel(task.clone());
    wait_until("the stop to reach the backend", &mut || {
        backend.calls().contains(&cancelled)
    });
    finish(&h, &task, TaskStatus::Cancelled, "");
    card(&mut h, &task);

    let got = ask(
        &mut h,
        vec![
            call("again", STOP_TASK, json!({"task": task.0})),
            call("gone", STOP_TASK, json!({"task": "task_gone"})),
        ],
    );
    assert_eq!(
        got[0],
        (
            format!(
                "“Make it blue” [{}] is not running: it cancelled. Nothing was stopped.",
                task.0
            ),
            true
        )
    );
    assert!(
        got[1].0.starts_with("There is no task [task_gone]."),
        "{}",
        got[1].0
    );
    h.rig.store.fail.set("load_tasks");
    let got = ask(
        &mut h,
        vec![call("unread", STOP_TASK, json!({"task": task.0}))],
    );
    assert!(
        got[0].0.starts_with("Could not read the task records: "),
        "{}",
        got[0].0
    );
    let stops = h
        .rig
        .backend
        .calls()
        .iter()
        .filter(|c| **c == cancelled)
        .count();
    assert_eq!(stops, 1, "only the running task was stopped");
    h.stop();
}

#[test]
fn a_task_card_s_stop_reaches_its_run() {
    let (mut h, task) = running(Rig::new(Vec::new()));
    h.send(Command::StopTask(task.clone()));
    let backend = h.rig.backend.clone();
    let cancelled = FakeBackendCall::Cancel(task.clone());
    wait_until("the stop to reach the backend", &mut || {
        backend.calls().contains(&cancelled)
    });
    finish(&h, &task, TaskStatus::Cancelled, "");
    card(&mut h, &task);
    // Once it has ended there is nothing left to stop.
    h.send(Command::StopTask(task.clone()));
    assert_eq!(h.refused(&Subject::Task(task.clone())), NOT_RUNNING);
    h.stop();
}

#[test]
fn a_task_just_stopped_reads_as_cancelled_before_its_run_reports_it() {
    let (mut h, task) = running(Rig::new(Vec::new()));
    h.send(Command::StopTask(task.clone()));
    let backend = h.rig.backend.clone();
    let cancelled = FakeBackendCall::Cancel(task.clone());
    wait_until("the stop to reach the backend", &mut || {
        backend.calls().contains(&cancelled)
    });
    // Its run has not ended: the saved record still says it works.
    assert!(
        !h.rig.store.inner.load_tasks().unwrap()[0]
            .status
            .is_terminal()
    );
    let got = ask(
        &mut h,
        vec![call(
            "after",
            FOLLOW_UP_TASK,
            json!({"from": task.0, "title": "Fix it", "task": "Fix it"}),
        )],
    );
    assert!(!got[0].0.contains("is still"), "{}", got[0].0);
    h.stop();
}

#[test]
fn follow_up_task_starts_from_a_finished_task_s_result() {
    let (mut h, task) = running(Rig::new(Vec::new()));
    // Still running: there is no result to build on.
    let got = ask(
        &mut h,
        vec![call(
            "early",
            FOLLOW_UP_TASK,
            json!({"from": task.0, "title": "Fix it", "task": "Fix it"}),
        )],
    );
    assert!(got[0].1);
    assert!(
        got[0].0.starts_with(&format!(
            "“Make it blue” [{}] is still queued, so it has no result to build on yet.",
            task.0
        )),
        "{}",
        got[0].0
    );
    finish(&h, &task, TaskStatus::Succeeded, "The accent is blue.");
    card(&mut h, &task);
    let got = ask(
        &mut h,
        vec![
            call(
                "next",
                FOLLOW_UP_TASK,
                json!({
                    "from": task.0,
                    "title": "Darken the blue",
                    "task": "Make the accent a darker blue.",
                    "constraints": ["Keep the variable names"],
                    "acceptance": ["The tests pass"]
                }),
            ),
            call(
                "check",
                FOLLOW_UP_TASK,
                json!({
                    "from": task.0,
                    "specialist": "investigator",
                    "title": "Check the contrast",
                    "task": "Is the new blue readable?"
                }),
            ),
            call(
                "gone",
                FOLLOW_UP_TASK,
                json!({"from": "task_gone", "title": "t", "task": "t"}),
            ),
        ],
    );
    let started = h.rig.backend.wait_started(3);
    let next = started
        .iter()
        .find(|r| r.title == "Darken the blue")
        .unwrap();
    let check = started
        .iter()
        .find(|r| r.title == "Check the contrast")
        .unwrap();
    assert_eq!(
        got[0],
        (
            format!("Started “Darken the blue” (task {})", next.task.0),
            false
        )
    );
    assert_eq!(
        got[1],
        (
            format!("Started “Check the contrast” (task {})", check.task.0),
            false
        )
    );
    assert!(
        got[2].0.starts_with("There is no task [task_gone]."),
        "{}",
        got[2].0
    );
    // The earlier task's specialist unless another is named, and what the
    // earlier task did, after the new request.
    assert_eq!(next.specialist, "coder");
    assert_eq!(check.specialist, "investigator");
    let saved = h.rig.store.inner.load_tasks().unwrap();
    let earlier = saved.iter().find(|r| r.id == task).unwrap();
    assert_eq!(
        next.instructions,
        format!(
            "Make the accent a darker blue.\n\nThis follows up on an earlier task [{}]. What it \
             did:\n{}",
            task.0,
            task_report(earlier, earlier.result.as_ref().unwrap())
        )
    );
    assert_eq!(next.constraints, ["Keep the variable names"]);
    assert_eq!(next.acceptance, ["The tests pass"]);
    // The records cannot be read.
    h.rig.store.fail.set("load_tasks");
    let got = ask(
        &mut h,
        vec![call(
            "unread",
            FOLLOW_UP_TASK,
            json!({"from": task.0, "title": "t", "task": "t"}),
        )],
    );
    assert!(
        got[0].0.starts_with("Could not read the task records: "),
        "{}",
        got[0].0
    );
    h.stop();
}

#[test]
fn guide_me_asks_before_a_follow_up_too() {
    let rig = Rig::new(Vec::new()).settings(UserSettings {
        autonomy: AutonomyLevel::GuideMe,
        ..UserSettings::default()
    });
    rig.reasoner.push(calls(vec![call(
        "d",
        DISPATCH_SPECIALIST,
        dispatch_args("coder"),
    )]));
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Make it blue");
    let question = h.question();
    h.rig.reasoner.push(reply("Started."));
    h.send(Command::AnswerQuestion {
        conversation: conversation.clone(),
        question: question.id,
        answer: polywright_core::conversation::Answer::Option(0),
    });
    let task = h.task_started();
    h.turn_finished();
    finish(&h, &task, TaskStatus::Succeeded, "Blue.");
    card(&mut h, &task);
    h.rig.reasoner.push(calls(vec![call(
        "f",
        FOLLOW_UP_TASK,
        json!({"from": task.0, "title": "Darker", "task": "Darker."}),
    )]));
    h.say(&conversation, "Darker, please");
    let question = h.question();
    assert!(
        question
            .prompt
            .starts_with("Run the coder specialist on \"Darker\"?\n\nDarker.\n\nThis follows up"),
        "{}",
        question.prompt
    );
    h.stop();
}

#[test]
fn a_follow_up_on_an_ambiguous_task_is_ambiguous_too() {
    let rig = Rig::new(Vec::new());
    let mut args = dispatch_args("coder");
    args["ambiguous"] = json!(true);
    rig.reasoner
        .push(calls(vec![call("d", DISPATCH_SPECIALIST, args)]));
    rig.reasoner.push(reply("Started."));
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Something is off with the colours");
    let task = h.task_started();
    h.turn_finished();
    finish(&h, &task, TaskStatus::Succeeded, "Found it.");
    card(&mut h, &task);
    let got = ask(
        &mut h,
        vec![call(
            "next",
            FOLLOW_UP_TASK,
            json!({"from": task.0, "title": "Fix it", "task": "Fix what you found."}),
        )],
    );
    assert!(!got[0].1, "{}", got[0].0);
    h.rig.backend.wait_started(2);
    let saved = h.rig.store.inner.load_tasks().unwrap();
    let flags: Vec<(String, bool)> = saved
        .iter()
        .map(|record| (record.title.clone(), record.ambiguous))
        .collect();
    assert!(
        flags.contains(&("Make it blue".to_string(), true)),
        "{flags:?}"
    );
    assert!(flags.contains(&("Fix it".to_string(), true)), "{flags:?}");
    h.stop();
}
