//! Following specialist tasks: their events, their answers, and the ways they
//! end.

use polywright_backend::fake::{FakeBackendCall, FakeTaskScript};
use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_backend::{
    BackendError, Interaction, InteractionAnswer, InteractionKind, TaskEvent,
};
use polywright_core::conversation::MessageContent;
use polywright_core::setup::BackendStatus;
use polywright_core::store::StateStore;
use polywright_core::task::{TaskResult, TaskStatus};
use polywright_core::{ActivityOutcome, Command, Event, Subject, TaskAnswer, TaskId};
use polywright_testkit::wait_until;

use super::support::*;
use crate::live_view::{LIVE_VIEW_PROTOCOL, protocol};
use crate::tasks::{LOST_CONTACT, task_report};

fn ready() -> BackendStatus {
    BackendStatus::Ready {
        version: "lev 1.0".to_string(),
    }
}

fn dispatching(scripts: Vec<FakeTaskScript>) -> Rig {
    Rig::with(
        vec![
            calls(vec![call("d", DISPATCH_SPECIALIST, dispatch_args("coder"))]),
            reply("Started it."),
            reply("It didn't work."),
        ],
        scripts,
        ready(),
    )
}

/// Dispatch a task and return the harness and its id.
fn started(rig: Rig) -> (Harness, TaskId) {
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Do it");
    let task = h.task_started();
    (h, task)
}

/// What the Project Agent can learn of the task once it has ended (its
/// report, as task_status gives it), and whether it failed. The dispatch
/// itself was answered when the task started, and the task's end posts its
/// card: a task that succeeded starts no turn, and one that failed gives the
/// Project Agent one, on the news of it ([`crate::task_news`]).
fn report(h: &mut Harness) -> (String, bool) {
    let shown = |seen: &[Event], want: &dyn Fn(&MessageContent) -> bool| {
        seen.iter()
            .any(|e| matches!(e, Event::MessageAdded { message, .. } if want(&message.content)))
    };
    h.until("the dispatch's answer and the task's card", &|seen| {
        let said = |c: &MessageContent| matches!(c, MessageContent::Text { text } if text == "Started it.");
        let card = |c: &MessageContent| matches!(c, MessageContent::TaskFinished { .. });
        shown(seen, &said) && shown(seen, &card)
    });
    let (started, is_error) = result_of(&h.requests(2)[1], "d");
    assert!(
        started.starts_with("Started “Make it blue” (task "),
        "{started}"
    );
    assert!(!is_error);
    let tasks = h.rig.store.inner.load_tasks().unwrap();
    let record = tasks
        .into_iter()
        .find(|task| task.status.is_terminal())
        .unwrap();
    match &record.status {
        TaskStatus::Failed { .. } => {
            let told = format!("{:?}", h.requests(3)[2].history);
            assert!(told.contains(crate::task_news::FAILED_LEAD), "{told}");
        }
        _ => {
            h.sync();
            assert_eq!(h.rig.reasoner.request_count(), 2, "no turn of its own");
        }
    }
    let result = record.result.clone().unwrap_or_default();
    (
        task_report(&record, &result),
        record.status != TaskStatus::Succeeded,
    )
}

fn finish(h: &Harness, task: &TaskId, status: TaskStatus) {
    h.rig.backend.emit(
        task,
        TaskEvent::Finished {
            task: task.clone(),
            status,
            result: None,
        },
    );
}

#[test]
fn a_task_the_backend_refuses_fails_at_once() {
    let rig = dispatching(vec![FakeTaskScript::Refuse(BackendError::Rejected(
        "bad graph".to_string(),
    ))]);
    let (mut h, _task) = started(rig);
    h.message("the end", &|c| {
        matches!(c, MessageContent::TaskFinished { .. })
    });
    h.next("the failed activity", &|e| {
        matches!(e, Event::ActivityFinished { outcome: ActivityOutcome::Failed { message }, .. } if message == "failed: the backend refused the request: bad graph")
    });
    let (text, is_error) = report(&mut h);
    assert!(is_error);
    assert!(
        text.starts_with(
            "The coder task \"Make it blue\" failed: the backend refused the request: bad graph."
        ),
        "{text}"
    );
    h.stop();
}

#[test]
fn a_task_the_backend_loses_track_of_fails() {
    let rig = dispatching(Vec::new());
    rig.backend.fail.set("lose");
    let (mut h, _task) = started(rig);
    let (text, is_error) = report(&mut h);
    assert!(is_error);
    assert!(text.contains(LOST_CONTACT), "{text}");
    h.stop();
}

/// A bug in following a task fails just the task, and stops its run in
/// Leviath, so it doesn't go on spending; one whose run can't be stopped
/// says so.
#[test]
fn a_bug_in_following_a_task_fails_just_the_task_and_stops_its_run() {
    for (refuses, said) in [
        (false, "so it failed and its run was stopped."),
        (true, "but its run couldn't be stopped"),
    ] {
        let rig = dispatching(Vec::new());
        rig.backend.fail.set("panic:start");
        if refuses {
            rig.backend.fail.set("cancel");
        }
        let (mut h, task) = started(rig);
        let (text, is_error) = report(&mut h);
        assert!(is_error);
        assert!(text.contains(crate::task_bug::BUG_IN_TASK), "{text}");
        assert!(text.contains(said), "{text}");
        let cancelled = h
            .rig
            .backend
            .calls()
            .contains(&FakeBackendCall::Cancel(task));
        assert!(cancelled, "its run is stopped through the backend's cancel");
        h.stop();
    }
}

#[test]
fn changes_that_cannot_be_listed_are_noted_in_its_result_and_report() {
    let rig = dispatching(Vec::new());
    rig.lander.fail("changes");
    let (mut h, task) = started(rig);
    finish(&h, &task, TaskStatus::Succeeded);
    let changed = "PolyWright couldn't list the files the task changed: couldn't changes a test path: a \
         test failure";
    let record = match h.next(
        "the finished record",
        &|e| matches!(e, Event::TaskUpdated(r) if r.status.is_terminal()),
    ) {
        Event::TaskUpdated(record) => *record,
        other => unreachable!("{other:?}"),
    };
    assert_eq!(record.result.unwrap().notes, vec![changed.to_string()]);
    let (text, is_error) = report(&mut h);
    assert!(!is_error);
    assert!(
        text.contains(&format!("Changed files: none\nNote: {changed}\n")),
        "{text}"
    );
    h.stop();
}

#[test]
fn notes_from_the_backend_are_kept() {
    let (mut h, task) = started(dispatching(Vec::new()));
    h.rig.backend.emit(
        &task,
        TaskEvent::Finished {
            task: task.clone(),
            status: TaskStatus::Succeeded,
            result: Some(TaskResult {
                summary: "Done.".to_string(),
                notes: vec!["from the backend".to_string()],
                ..TaskResult::default()
            }),
        },
    );
    let (text, _) = report(&mut h);
    assert!(text.contains("Note: from the backend\n"), "{text}");
    // Only PolyWright's own problems are warned about.
    assert_eq!(h.count(&|e| matches!(e, Event::Notice { .. })), 0);
    h.stop();
}

#[test]
fn progress_requests_and_answers_are_shown_and_passed_on() {
    let (mut h, task) = started(dispatching(Vec::new()));
    h.rig.backend.emit(
        &task,
        TaskEvent::Activity {
            task: task.clone(),
            detail: "editing app.js".to_string(),
        },
    );
    h.next(
        "the activity",
        &|e| matches!(e, Event::ActivityUpdated { detail, .. } if detail == "editing app.js"),
    );
    let choice = Interaction {
        id: "pick".to_string(),
        kind: InteractionKind::Choice,
        prompt: "Which file?".to_string(),
        options: vec!["a.js".to_string(), "b.js".to_string()],
        tool: None,
        answer_options: Vec::new(),
        call: None,
    };
    h.rig.backend.emit(
        &task,
        TaskEvent::NeedsInput {
            task: task.clone(),
            interaction: choice,
        },
    );
    h.next(
        "the request",
        &|e| matches!(e, Event::TaskNeedsInput { prompt, .. } if prompt == "Which file?\nOptions:\n- a.js\n- b.js\nApprove chooses \"a.js\""),
    );
    h.next(
        "the waiting record",
        &|e| matches!(e, Event::TaskUpdated(r) if r.status == TaskStatus::NeedsAttention { reason: "Which file?".to_string() }),
    );
    h.send(Command::AnswerTask {
        task: task.clone(),
        interaction: "pick".to_string(),
        answer: TaskAnswer::Allow { note: None },
    });
    // Answered: the task is running again.
    h.next(
        "the running task",
        &|e| matches!(e, Event::TaskUpdated(r) if r.status == TaskStatus::Running { stage: None }),
    );
    h.send(Command::AnswerTask {
        task: task.clone(),
        interaction: "other".to_string(),
        answer: TaskAnswer::Deny {
            note: Some("no".to_string()),
        },
    });
    let backend = h.rig.backend.clone();
    let (picked, denied) = (
        FakeBackendCall::Answer {
            task: task.clone(),
            interaction: "pick".to_string(),
            answer: InteractionAnswer::Choice("a.js".to_string()),
        },
        FakeBackendCall::Answer {
            task: task.clone(),
            interaction: "other".to_string(),
            answer: InteractionAnswer::Deny {
                feedback: Some("no".to_string()),
            },
        },
    );
    wait_until("both answers", &mut || {
        let calls = backend.calls();
        calls.contains(&picked) && calls.contains(&denied)
    });
    h.rig.backend.fail.set("answer");
    h.send(Command::AnswerTask {
        task: task.clone(),
        interaction: "pick".to_string(),
        answer: TaskAnswer::Allow { note: None },
    });
    assert_eq!(
        h.notice(),
        "Could not pass your answer to the task: not found: interaction"
    );
    assert_eq!(
        h.refused(&Subject::Task(task.clone())),
        "Could not pass your answer to the task: not found: interaction"
    );
    finish(
        &h,
        &task,
        TaskStatus::Failed {
            message: "tests fail".to_string(),
        },
    );
    let (text, is_error) = report(&mut h);
    assert!(is_error);
    assert!(text.starts_with("The coder task \"Make it blue\" failed: tests fail."));
    h.stop();
}

#[test]
fn task_records_that_cannot_be_saved_are_reported() {
    let (mut h, task) = started(dispatching(Vec::new()));
    h.rig.store.fail.set("save_task");
    h.rig.backend.emit(
        &task,
        TaskEvent::Accepted {
            task: task.clone(),
            run_id: "r".to_string(),
        },
    );
    assert!(h.notice().starts_with("Could not save to .polywright/: "));
    finish(&h, &task, TaskStatus::Succeeded);
    assert!(h.notice().starts_with("Could not save to .polywright/: "));
    // Its end is still shown, though its record could not be saved.
    h.message("the task's card", &|c| {
        matches!(
            c,
            MessageContent::TaskFinished {
                status: TaskStatus::Succeeded,
                ..
            }
        )
    });
    h.stop();
}

/// Replaces `a_round_with_two_tasks_waits_for_both`: a round's dispatches no
/// longer hold the turn until every task is done. Each starts, the turn goes
/// on, both run at once, and each posts its own card when it ends, in
/// whatever order: one that succeeded with no turn of its own, one that
/// failed with the Project Agent's turn on the news of it.
#[test]
fn two_independent_tasks_run_at_once() {
    let rig = Rig::with(
        vec![
            calls(vec![
                call("d1", DISPATCH_SPECIALIST, dispatch_args("coder")),
                call("d2", DISPATCH_SPECIALIST, dispatch_args("investigator")),
            ]),
            reply("Both are running."),
            reply("The tests failed."),
        ],
        Vec::new(),
        ready(),
    );
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Do both");
    let first = h.task_started();
    let second = h.task_started();
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: "Both are running.".to_string(),
        }
    });
    h.turn_finished();
    let request = &h.requests(2)[1];
    let started = |task: &TaskId| (format!("Started “Make it blue” (task {})", task.0), false);
    assert_eq!(result_of(request, "d1"), started(&first));
    assert_eq!(result_of(request, "d2"), started(&second));
    // Both are on the backend at once, and neither has ended.
    let requests = h.rig.backend.wait_started(2);
    assert_eq!(requests.len(), 2);
    // The two dispatches start concurrently, so the backend may see either first.
    let investigator = requests
        .iter()
        .find(|r| r.specialist == "investigator")
        .expect("the investigator was dispatched");
    assert!(!investigator.unattended, "the investigator only reads");
    let saved = h.rig.store.inner.load_tasks().unwrap();
    assert_eq!(saved.len(), 2);
    assert!(saved.iter().all(|task| !task.status.is_terminal()));
    // The second ends first and posts its card, and no turn follows.
    finish(&h, &second, TaskStatus::Succeeded);
    h.message(
        "the second card",
        &|c| matches!(c, MessageContent::TaskFinished { task, .. } if *task == second),
    );
    h.sync();
    assert_eq!(h.rig.reasoner.request_count(), 2);
    finish(
        &h,
        &first,
        TaskStatus::Failed {
            message: "tests fail".to_string(),
        },
    );
    h.message(
        "the first card",
        &|c| matches!(c, MessageContent::TaskFinished { task, .. } if *task == first),
    );
    // The first failed: the Project Agent hears of it.
    let told = format!("{:?}", h.requests(3)[2].history);
    assert!(told.contains("tests fail"), "{told}");
    h.stop();
}

/// Every action reported so far, added up.
fn actions(events: &[Event]) -> u32 {
    events
        .iter()
        .map(|event| match event {
            Event::Actions(count) => *count,
            _ => 0,
        })
        .sum()
}

#[test]
fn sub_agents_and_actions_are_reported_and_end_with_the_task() {
    let rig = dispatching(Vec::new());
    let (mut h, task) = started(rig);
    h.rig.backend.emit(
        &task,
        TaskEvent::SubAgents {
            task: task.clone(),
            running: 2,
        },
    );
    h.next(
        "the record with its sub-agents",
        &|e| matches!(e, Event::TaskUpdated(r) if r.sub_agents == 2),
    );
    let saved = h.rig.store.load_tasks().unwrap();
    assert_eq!(saved[0].sub_agents, 2);
    h.rig.backend.emit(
        &task,
        TaskEvent::Actions {
            task: task.clone(),
            count: 3,
        },
    );
    // The Project Agent's dispatch, and the specialist's three.
    h.until("every action reported", &|seen| actions(seen) == 4);
    finish(&h, &task, TaskStatus::Succeeded);
    let record = match h.next(
        "the finished record",
        &|e| matches!(e, Event::TaskUpdated(r) if r.status.is_terminal()),
    ) {
        Event::TaskUpdated(record) => *record,
        other => unreachable!("{other:?}"),
    };
    assert_eq!(record.sub_agents, 0);
    report(&mut h);
    let seen = h.all();
    assert!(
        seen.iter().all(|e| *e != Event::Actions(0)),
        "never a report of nothing"
    );
    h.stop();
}

#[test]
fn an_update_for_a_finished_task_changes_nothing() {
    let unit = Rig::new(Vec::new()).unit();
    unit.service
        .update_task(&TaskId("task_done".to_string()), &mut |_| None);
    assert_eq!(unit.events(), Vec::new());
}

#[test]
fn a_live_view_task_is_given_the_live_view_protocol() {
    let mut args = dispatch_args("coder");
    args["live_view"] = serde_json::Value::Bool(true);
    let mut rig = Rig::with(
        vec![
            calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
            reply("Started it."),
        ],
        Vec::new(),
        ready(),
    );
    let coder = rig
        .catalog
        .specialists
        .iter_mut()
        .find(|specialist| specialist.id == "coder")
        .unwrap();
    coder.graph = serde_json::json!({"inputs": [{"name": "task"}, {"name": LIVE_VIEW_PROTOCOL}]});
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Show my game live");
    h.task_started();
    let request = &h.rig.backend.wait_started(1)[0];
    let program = std::env::current_exe().unwrap();
    let given = request
        .context
        .iter()
        .find(|(name, _)| name == LIVE_VIEW_PROTOCOL)
        .map(|(_, text)| text.clone());
    assert_eq!(given, Some(protocol(Some(&program))));
    h.stop();
}

#[test]
fn a_task_whose_workspace_is_gone_when_it_ends_changed_nothing() {
    use polywright_core::landing::Lander;
    let rig = dispatching(Vec::new());
    let (mut h, task) = started(rig);
    let workspace = h.rig.lander.find(&task).expect("the task's workspace");
    h.rig.lander.close(&workspace).unwrap();
    finish(&h, &task, TaskStatus::Succeeded);
    let record = match h.next(
        "the finished record",
        &|e| matches!(e, Event::TaskUpdated(r) if r.status.is_terminal()),
    ) {
        Event::TaskUpdated(record) => *record,
        other => unreachable!("{other:?}"),
    };
    let result = record.result.unwrap_or_default();
    assert!(result.changed_files.is_empty(), "{result:?}");
    assert!(result.notes.is_empty(), "{:?}", result.notes);
    h.stop();
}

/// The failure Leviath gave live run 15's coder after nine refusals.
const EVERY_REFUSED_AS_NOT_JSON: &str = "the run finished without the final output it requires; \
    stage 'summary' submitted 9 times, every submission was refused; last refusal: [error] the \
    final output is not valid json: expected value at line 1 column 1";

/// A coder's task whose every `submit_output` was refused, each call having
/// sent `keys` as arguments, and what its failure said.
fn refused_with(keys: &[&str]) -> String {
    let mut rig = dispatching(Vec::new());
    let real = polywright_agents::catalog()
        .specialists
        .into_iter()
        .find(|specialist| specialist.id == "coder")
        .unwrap();
    let coder = rig
        .catalog
        .specialists
        .iter_mut()
        .find(|specialist| specialist.id == "coder")
        .unwrap();
    coder.graph = real.graph;
    let (mut h, task) = started(rig);
    for _ in 0..2 {
        h.rig.backend.emit(
            &task,
            TaskEvent::SubmissionRefused {
                task: task.clone(),
                keys: keys.iter().map(|key| key.to_string()).collect(),
            },
        );
    }
    // The refusal is kept on its record, with what its output stage
    // declares; the second, naming nothing new, writes nothing more.
    let saved = |h: &Harness| {
        let records = h.rig.store.inner.load_tasks().unwrap();
        records.into_iter().find(|r| r.id == task).unwrap().refused
    };
    wait_until("the refusal to be kept", &mut || !saved(&h).keys.is_empty());
    assert!(saved(&h).fields.contains("files"), "{:?}", saved(&h));
    finish(
        &h,
        &task,
        TaskStatus::Failed {
            message: EVERY_REFUSED_AS_NOT_JSON.to_string(),
        },
    );
    let (said, failed) = report(&mut h);
    assert!(failed);
    h.stop();
    said
}

#[test]
fn refused_submissions_that_sent_the_coder_s_fields_as_arguments_name_the_fix() {
    let said = refused_with(&["beyond_focus", "blocked", "caveats", "content", "files"]);
    assert!(
        said.contains(crate::refusals::FIELDS_AS_ARGUMENTS),
        "{said}"
    );
}

#[test]
fn refused_submissions_that_sent_only_content_say_so_plainly() {
    let said = refused_with(&["content"]);
    assert!(
        !said.contains(crate::refusals::FIELDS_AS_ARGUMENTS),
        "{said}"
    );
    assert!(said.contains("every submission was refused"), "{said}");
    assert!(said.contains("not valid json: expected value"), "{said}");
}

/// A start refused by the backend's answer launched no run: its cost is
/// known, nothing. A start whose answer was lost, or that the backend
/// could not take, may have one spending: unknown (the live run of
/// 2026-11-11 read six refused old agent creators as unknown).
#[test]
fn only_a_start_the_backend_refused_is_known_to_cost_nothing() {
    for (error, free) in [
        (BackendError::Rejected("bad graph".to_string()), true),
        (BackendError::Transport("deadline".to_string()), false),
        (BackendError::Unavailable("HTTP 502".to_string()), false),
        (
            BackendError::Unclear("m (SOMETHING_NEW)".to_string()),
            false,
        ),
    ] {
        let rig = dispatching(vec![FakeTaskScript::Refuse(error.clone())]);
        let (mut h, task) = started(rig);
        let ended =
            crate::tests::blueprints::record_when(&mut h, &task, &|r| r.status.is_terminal());
        assert_eq!(ended.run_id, None, "{error}");
        assert_eq!(ended.never_launched, free, "{error}");
        let spend = ended.run_spend();
        assert_eq!((spend.priced_micros, spend.unpriced), (0, !free), "{error}");
        h.stop();
    }
}

/// A task stopped while its start is in flight, before the backend's run
/// id reached it, may have a run spending: its cost is unknown.
#[test]
fn a_task_stopped_before_its_run_id_came_has_an_unknown_cost() {
    let rig = dispatching(vec![FakeTaskScript::Events(Vec::new())]);
    let (mut h, task) = started(rig);
    h.send(Command::StopTask(task.clone()));
    h.sync();
    finish(&h, &task, TaskStatus::Cancelled);
    let ended = crate::tests::blueprints::record_when(&mut h, &task, &|r| r.status.is_terminal());
    assert_eq!(
        (ended.run_id.as_deref(), ended.never_launched),
        (None, false)
    );
    assert!(ended.run_spend().unpriced);
    h.stop();
}

/// The turn a failure's news begins can't start the task again, however
/// the model asks; the next turn the user begins can.
#[test]
fn a_turn_begun_by_failure_news_dispatches_nothing_and_the_user_s_next_turn_does() {
    let rig = Rig::with(
        vec![
            calls(vec![call("d", DISPATCH_SPECIALIST, dispatch_args("coder"))]),
            reply("Started it."),
            calls(vec![call(
                "again",
                DISPATCH_SPECIALIST,
                dispatch_args("coder"),
            )]),
            reply("The tests fail. Shall I try again?"),
            calls(vec![call(
                "retry",
                DISPATCH_SPECIALIST,
                dispatch_args("coder"),
            )]),
            reply("Started it again."),
        ],
        Vec::new(),
        ready(),
    );
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Do it");
    let task = h.task_started();
    finish(
        &h,
        &task,
        TaskStatus::Failed {
            message: "tests fail".to_string(),
        },
    );
    let requests = h.requests(4);
    assert_eq!(
        result_of(&requests[3], "again"),
        (crate::task_news::NOTHING_STARTED.to_string(), true)
    );
    assert_eq!(h.rig.backend.started().len(), 1);
    h.message("the Project Agent's words", &|c| {
        *c == MessageContent::Text {
            text: "The tests fail. Shall I try again?".to_string(),
        }
    });
    h.say(&conversation, "Yes, try again");
    let requests = h.requests(6);
    let (said, is_error) = result_of(&requests[5], "retry");
    assert!(!is_error, "{said}");
    assert!(said.starts_with("Started “Make it blue”"), "{said}");
    assert_eq!(h.rig.backend.wait_started(2).len(), 2);
    h.stop();
}
