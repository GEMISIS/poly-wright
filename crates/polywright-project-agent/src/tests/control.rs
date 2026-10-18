//! Controlling the loop: queued messages, the step cap, stopping a turn,
//! cancelling activities, and shutting down.

use std::sync::Arc;

use polywright_backend::fake::FakeBackendCall;
use polywright_backend::tools::{ASK_USER, DISPATCH_SPECIALIST, LIST_DIR, READ_FILE};
use polywright_backend::{ReasonerError, StopReason, TaskEvent, TurnItem};
use polywright_core::conversation::{Answer, MessageContent};
use polywright_core::setup::BackendStatus;
use polywright_core::task::TaskStatus;
use polywright_core::{
    ActivityId, ActivityOutcome, Command, ConversationId, Event, TaskId, channel,
};
use polywright_testkit::wait_until;
use serde_json::json;

use super::support::*;
use crate::turn::{CAP_NOTICE, MAX_TOOL_ROUNDS, STOPPED};
use crate::{run_service, spawn_service};

fn count(h: &mut Harness, want: &dyn Fn(&Event) -> bool) -> usize {
    h.all().iter().filter(|e| want(e)).count()
}

fn thinking(h: &mut Harness) -> ActivityId {
    match h.next(
        "the thinking activity",
        &|e| matches!(e, Event::ActivityStarted { label, .. } if label.ends_with("thinking")),
    ) {
        Event::ActivityStarted { id, .. } => id,
        other => unreachable!("{other:?}"),
    }
}

/// Wait until every command sent so far has been handled.
fn sync(h: &mut Harness) {
    h.send(Command::LoadWorkspace);
    h.next("the dispatcher to catch up", &|e| {
        matches!(e, Event::Workspace(_))
    });
}

#[test]
fn a_message_sent_during_a_turn_waits_for_it() {
    let mut h = Rig::new(vec![gated(reply("First.")), reply("Second.")]).start();
    let conversation = h.open();
    h.say(&conversation, "one");
    h.next("the turn", &|e| matches!(e, Event::TurnStarted { .. }));
    h.say(&conversation, "two");
    h.message("the queued message", &|c| {
        *c == MessageContent::Text {
            text: "two".to_string(),
        }
    });
    assert_eq!(h.requests(1).len(), 1);
    h.rig.reasoner.release();
    h.message("the first reply", &|c| {
        *c == MessageContent::Text {
            text: "First.".to_string(),
        }
    });
    h.message("the second reply", &|c| {
        *c == MessageContent::Text {
            text: "Second.".to_string(),
        }
    });
    h.turn_finished();
    let history = &h.requests(2)[1].history;
    assert_eq!(
        history,
        &vec![
            TurnItem::User {
                text: "one".to_string()
            },
            TurnItem::Agent {
                text: "First.".to_string()
            },
            TurnItem::User {
                text: "two".to_string()
            },
        ]
    );
    // Every turn that started finished.
    let started = count(&mut h, &|e| matches!(e, Event::TurnStarted { .. }));
    assert_eq!(started, 2);
    assert_eq!(
        count(&mut h, &|e| matches!(e, Event::TurnFinished { .. })),
        started
    );
    h.stop();
}

#[test]
fn a_message_sent_while_a_task_runs_waits_for_it() {
    let mut h = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, dispatch_args("coder"))]),
        reply("The task is done."),
        reply("About your message."),
    ])
    .start();
    let conversation = h.open();
    h.say(&conversation, "Do it");
    let task = h.task_started();
    h.turn_finished();
    h.say(&conversation, "Also this");
    h.message("the queued message", &|c| {
        *c == MessageContent::Text {
            text: "Also this".to_string(),
        }
    });
    sync(&mut h);
    assert_eq!(h.rig.reasoner.request_count(), 1);
    h.rig.backend.emit(
        &task,
        TaskEvent::Finished {
            task: task.clone(),
            status: TaskStatus::Succeeded,
            result: None,
        },
    );
    h.message("the report", &|c| {
        *c == MessageContent::Text {
            text: "The task is done.".to_string(),
        }
    });
    h.message("the answer", &|c| {
        *c == MessageContent::Text {
            text: "About your message.".to_string(),
        }
    });
    let history = &h.requests(3)[2].history;
    assert_eq!(
        history.last(),
        Some(&TurnItem::User {
            text: "Also this".to_string()
        })
    );
    h.stop();
}

#[test]
fn a_message_sent_while_a_question_waits_answers_it() {
    let mut h = Rig::new(vec![
        calls(vec![call("q", ASK_USER, ask_args("Which colour?"))]),
        reply("I'll pick blue."),
        reply("Blue it is."),
    ])
    .start();
    let conversation = h.open();
    h.say(&conversation, "Make it pretty");
    let question = h.question();
    h.turn_finished();
    h.say(&conversation, "just pick one");
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: "I'll pick blue.".to_string(),
        }
    });
    assert_eq!(
        result_of(&h.requests(2)[1], "q"),
        (
            "The user did not pick an answer and wrote instead: just pick one".to_string(),
            false
        )
    );
    // Answering it afterwards tells the agent, as a message.
    h.send(Command::AnswerQuestion {
        conversation: conversation.clone(),
        question: question.id,
        answer: Answer::Option(0),
    });
    h.message("the answer", &|c| {
        matches!(c, MessageContent::Answer { .. })
    });
    h.message("the last reply", &|c| {
        *c == MessageContent::Text {
            text: "Blue it is.".to_string(),
        }
    });
    assert_eq!(
        last_item(&h.requests(3)[2]),
        TurnItem::User {
            text: "About your earlier question \"Which colour?\": Blue".to_string()
        }
    );
    h.stop();
}

#[test]
fn two_questions_in_one_round_both_need_answers() {
    let mut h = Rig::new(vec![
        calls(vec![
            call("a", ASK_USER, ask_args("First?")),
            call("b", ASK_USER, ask_args("Second?")),
        ]),
        reply("Thanks for both."),
    ])
    .start();
    let conversation = h.open();
    h.say(&conversation, "Ask me things");
    let first = h.question();
    let second = h.question();
    h.turn_finished();
    h.send(Command::AnswerQuestion {
        conversation: conversation.clone(),
        question: first.id,
        answer: Answer::Option(1),
    });
    h.message("the first answer", &|c| {
        matches!(c, MessageContent::Answer { .. })
    });
    sync(&mut h);
    assert_eq!(h.rig.reasoner.request_count(), 1);
    h.send(Command::AnswerQuestion {
        conversation: conversation.clone(),
        question: second.id,
        answer: Answer::Text("mine".to_string()),
    });
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: "Thanks for both.".to_string(),
        }
    });
    let request = &h.requests(2)[1];
    assert_eq!(result_of(request, "a").0, "The user answered: Red");
    assert_eq!(result_of(request, "b").0, "The user answered: mine");
    h.stop();
}

#[test]
fn a_turn_stops_after_the_step_cap() {
    let mut steps: Vec<Step> = (0..MAX_TOOL_ROUNDS)
        .map(|n| calls(vec![call(&format!("c{n}"), LIST_DIR, json!({}))]))
        .collect();
    steps.push(reply("Continuing."));
    let mut h = Rig::new(steps).start();
    let conversation = h.open();
    h.say(&conversation, "Explore everything");
    assert_eq!(h.notice_message(), CAP_NOTICE);
    h.turn_finished();
    assert_eq!(h.rig.reasoner.request_count(), MAX_TOOL_ROUNDS as usize);
    h.say(&conversation, "continue");
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: "Continuing.".to_string(),
        }
    });
    let last = &h.requests(25)[24];
    assert_eq!(result_of(last, "c23").0, "src/\nindex.html");
    assert_eq!(
        last_item(last),
        TurnItem::User {
            text: "continue".to_string()
        }
    );
    h.stop();
}

#[test]
fn stopping_a_turn_closes_its_tool_calls() {
    let stopped = Step {
        gate: Gate::Cancel,
        events: Vec::new(),
        outcome: outcome(
            vec![
                TurnItem::Agent {
                    text: "Let me look".to_string(),
                },
                call("c1", READ_FILE, json!({"path": "index.html"})),
            ],
            StopReason::Cancelled,
        ),
    };
    let mut h = Rig::new(vec![stopped, reply("Okay.")]).start();
    let conversation = h.open();
    h.say(&conversation, "Look around");
    let activity = thinking(&mut h);
    h.send(Command::StopTurn(conversation.clone()));
    h.turn_finished();
    h.next("the cancelled activity", &|e| {
        *e == Event::ActivityFinished {
            id: activity,
            outcome: ActivityOutcome::Cancelled,
        }
    });
    h.say(&conversation, "Never mind");
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: "Okay.".to_string(),
        }
    });
    assert_eq!(
        result_of(&h.requests(2)[1], "c1"),
        (STOPPED.to_string(), true)
    );
    h.stop();
}

#[test]
fn cancelling_the_thinking_activity_stops_the_turn() {
    // The model answers normally, but the turn was cancelled meanwhile.
    let mut h = Rig::new(vec![
        gated(calls(vec![call("c1", LIST_DIR, json!({}))])),
        Step {
            gate: Gate::Cancel,
            events: Vec::new(),
            outcome: Err(ReasonerError::Transport("aborted".to_string())),
        },
    ])
    .start();
    let conversation = h.open();
    h.say(&conversation, "Look");
    let activity = thinking(&mut h);
    h.send(Command::Cancel(activity));
    sync(&mut h);
    h.rig.reasoner.release();
    h.next("the cancelled activity", &|e| {
        *e == Event::ActivityFinished {
            id: activity,
            outcome: ActivityOutcome::Cancelled,
        }
    });
    // A model call that fails because it was stopped is not reported.
    h.say(&conversation, "Again");
    let second = thinking(&mut h);
    h.send(Command::StopTurn(conversation.clone()));
    h.next("the second cancelled activity", &|e| {
        *e == Event::ActivityFinished {
            id: second,
            outcome: ActivityOutcome::Cancelled,
        }
    });
    assert_eq!(
        count(
            &mut h,
            &|e| matches!(e, Event::MessageAdded { message, .. } if matches!(message.content, MessageContent::Notice { .. }))
        ),
        0
    );
    assert_eq!(
        result_of(&h.requests(2)[1], "c1"),
        (STOPPED.to_string(), true)
    );
    h.stop();
}

#[test]
fn a_stop_during_a_tool_round_ends_the_turn_before_the_next_call() {
    let rig = Rig::with(
        vec![calls(vec![call(
            "d",
            DISPATCH_SPECIALIST,
            dispatch_args("coder"),
        )])],
        Vec::new(),
        BackendStatus::NotInstalled {
            hint: "install it".to_string(),
        },
    );
    rig.backend.fail.set("gate_probe");
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Do it");
    let activity = thinking(&mut h);
    // The dispatch check is probing the backend: the tool round is under way.
    let backend = h.rig.backend.clone();
    wait_until("the probe", &mut || {
        backend.calls().contains(&FakeBackendCall::Probe)
    });
    h.send(Command::StopTurn(conversation.clone()));
    sync(&mut h);
    h.rig.backend.probes.add_permits(1);
    h.next("the cancelled activity", &|e| {
        *e == Event::ActivityFinished {
            id: activity,
            outcome: ActivityOutcome::Cancelled,
        }
    });
    assert_eq!(h.rig.reasoner.request_count(), 1);
    h.stop();
}

#[test]
fn stop_and_cancel_ignore_what_is_not_running() {
    let mut h = Rig::new(Vec::new()).start();
    let conversation = h.open();
    h.send(Command::StopTurn(conversation.clone()));
    h.send(Command::StopTurn(ConversationId("conv_gone".to_string())));
    // Headless clients probe liveness with Cancel(ActivityId(0)).
    for _ in 0..3 {
        h.send(Command::Cancel(ActivityId(0)));
    }
    h.send(Command::CancelTask(TaskId("task_gone".to_string())));
    assert_eq!(h.notice(), "That task is not running any more.");
    h.send(Command::AnswerTask {
        task: TaskId("task_gone".to_string()),
        interaction: "i".to_string(),
        approve: true,
        note: None,
    });
    assert_eq!(h.notice(), "That task is not running any more.");
    sync(&mut h);
    assert_eq!(count(&mut h, &|e| matches!(e, Event::Notice { .. })), 2);
    assert_eq!(
        count(&mut h, &|e| !matches!(
            e,
            Event::Notice { .. } | Event::Workspace(_) | Event::ConversationOpened { .. }
        )),
        0
    );
    h.stop();
}

#[test]
fn a_task_is_cancelled_through_its_activity_or_directly() {
    let mut h = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, dispatch_args("coder"))]),
        reply("Cancelled."),
    ])
    .start();
    let conversation = h.open();
    h.say(&conversation, "Do it");
    let task = h.task_started();
    let activity = match h.next(
        "the task's activity",
        &|e| matches!(e, Event::ActivityStarted { label, .. } if label.starts_with("coder:")),
    ) {
        Event::ActivityStarted { id, .. } => id,
        other => unreachable!("{other:?}"),
    };
    h.send(Command::Cancel(activity));
    let backend = h.rig.backend.clone();
    let cancelled = FakeBackendCall::Cancel(task.clone());
    wait_until("the cancel to reach the backend", &mut || {
        backend.calls().contains(&cancelled)
    });
    h.rig.backend.fail.set("cancel");
    h.send(Command::CancelTask(task.clone()));
    assert_eq!(
        h.notice(),
        "Could not cancel the task: could not reach the backend: offline"
    );
    h.rig.backend.emit(
        &task,
        TaskEvent::Finished {
            task: task.clone(),
            status: TaskStatus::Cancelled,
            result: None,
        },
    );
    h.next("the cancelled task", &|e| {
        *e == Event::ActivityFinished {
            id: activity,
            outcome: ActivityOutcome::Cancelled,
        }
    });
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: "Cancelled.".to_string(),
        }
    });
    let (report, is_error) = result_of(&h.requests(2)[1], "d");
    assert!(is_error);
    assert!(
        report.starts_with("The coder task \"Make it blue\" cancelled."),
        "{report}"
    );
    h.stop();
}

#[test]
fn the_service_shuts_the_backend_down_when_the_ui_leaves_mid_task() {
    let mut h = Rig::new(vec![calls(vec![call(
        "d",
        DISPATCH_SPECIALIST,
        dispatch_args("coder"),
    )])])
    .start();
    let conversation = h.open();
    h.say(&conversation, "Do it");
    let task = h.task_started();
    h.turn_finished();
    h.drop_link();
    // The next event finds the UI gone.
    h.rig.backend.emit(
        &task,
        TaskEvent::Activity {
            task: task.clone(),
            detail: "editing".to_string(),
        },
    );
    let rig = h.join();
    assert_eq!(rig.backend.calls().last(), Some(&FakeBackendCall::Shutdown));
}

#[test]
fn a_spawned_service_answers_on_its_own_thread() {
    let rig = Rig::new(Vec::new());
    let link = spawn_service(rig.parts(), Arc::new(|| {}));
    assert!(link.send(Command::OpenConversation));
    let mut got = Vec::new();
    wait_until("the conversation", &mut || {
        got.extend(link.drain());
        !got.is_empty()
    });
    assert_eq!(
        format!("{:?}", got[0]).split_whitespace().next(),
        Some("ConversationOpened")
    );
    drop(link);
    let backend = rig.backend.clone();
    wait_until("the shutdown", &mut || {
        backend.calls().contains(&FakeBackendCall::Shutdown)
    });
}

#[test]
fn run_service_returns_once_the_link_is_gone() {
    let rig = Rig::new(Vec::new());
    let (link, endpoint) = channel(Arc::new(|| {}));
    drop(link);
    run_service(rig.parts(), endpoint);
    assert_eq!(rig.backend.calls(), vec![FakeBackendCall::Shutdown]);
}
