//! Controlling the loop: queued messages, the step cap, stopping a turn,
//! cancelling activities, and shutting down.

use std::sync::Arc;

use polywright_backend::fake::{FakeBackendCall, FakeTaskScript};
use polywright_backend::tools::{ASK_USER, DISPATCH_SPECIALIST, LIST_DIR, READ_FILE};
use polywright_backend::{ReasonerError, StopReason, TaskEvent, TurnItem};
use polywright_core::conversation::{Answer, MessageContent};
use polywright_core::setup::BackendStatus;
use polywright_core::store::{StateStore, TranscriptRecord};
use polywright_core::task::TaskStatus;
use polywright_core::{
    ActivityId, ActivityOutcome, Command, ConversationId, Event, Subject, TaskAnswer, TaskId,
    channel,
};
use polywright_testkit::wait_until;
use serde_json::json;

use super::support::*;
use crate::budget::HAND_OFF_NOW;
use crate::run_service;
use crate::tasks::{NOT_RUNNING, STOP_FAILED};
use crate::turn::{CAP_NOTICE, MAX_TOOL_ROUNDS, NOTHING_TO_STOP, STOPPED};

fn thinking(h: &mut Harness) -> ActivityId {
    match h.next(
        "the thinking activity",
        &|e| matches!(e, Event::ActivityStarted { label, .. } if label.ends_with("thinking")),
    ) {
        Event::ActivityStarted { id, .. } => id,
        other => unreachable!("{other:?}"),
    }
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
            TurnItem::user("one".to_string()),
            TurnItem::Agent {
                text: "First.".to_string()
            },
            TurnItem::user("two".to_string()),
        ]
    );
    // Every turn that started finished.
    let started = h.count(&|e| matches!(e, Event::TurnStarted { .. }));
    assert_eq!(started, 2);
    assert_eq!(
        h.count(&|e| matches!(e, Event::TurnFinished { .. })),
        started
    );
    h.stop();
}

/// Replaces `a_message_sent_while_a_task_runs_waits_for_it`: the owner's
/// case, where a second request sat queued behind a running task. Now the
/// task runs on its own, and a message sent meanwhile gets its own turn and
/// answer before the task ends; the task's end posts its card, with no turn.
#[test]
fn a_message_sent_while_a_task_runs_is_answered_before_it_ends() {
    let mut h = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, dispatch_args("coder"))]),
        reply("I started the app preview panel."),
        reply("That one is separate, so here is a plan for it."),
    ])
    .start();
    let conversation = h.open();
    h.say(&conversation, "Make an app preview panel");
    let task = h.task_started();
    h.message("the news", &|c| {
        *c == MessageContent::Text {
            text: "I started the app preview panel.".to_string(),
        }
    });
    h.turn_finished();
    h.say(
        &conversation,
        "Make a panel that lets me deploy to an AWS account",
    );
    h.message("the answer, while the task still runs", &|c| {
        *c == MessageContent::Text {
            text: "That one is separate, so here is a plan for it.".to_string(),
        }
    });
    h.turn_finished();
    let saved = h.rig.store.inner.load_tasks().unwrap();
    assert_eq!(saved[0].id, task);
    assert!(!saved[0].status.is_terminal(), "the task is still running");
    let answering = &h.requests(3)[2];
    assert_eq!(
        answering.history.last(),
        Some(&TurnItem::user(
            "Make a panel that lets me deploy to an AWS account".to_string()
        ))
    );
    assert_eq!(
        result_of(answering, "d"),
        (format!("Started “Make it blue” (task {})", task.0), false)
    );
    // It knows the task is still going.
    assert!(
        block(answering, "tasks").contains(&format!("Make it blue [{}] (coder, queued", task.0)),
        "{}",
        block(answering, "tasks")
    );
    h.rig.backend.emit(
        &task,
        TaskEvent::Finished {
            task: task.clone(),
            status: TaskStatus::Succeeded,
            result: None,
        },
    );
    h.message("the task's card", &|c| {
        matches!(
            c,
            MessageContent::TaskFinished {
                status: TaskStatus::Succeeded,
                ..
            }
        )
    });
    h.sync();
    assert_eq!(h.rig.reasoner.request_count(), 3, "no turn of its own");
    h.stop();
}

#[test]
fn turns_stay_one_at_a_time_while_tasks_run() {
    // A message written during a turn waits for that turn, even while a
    // task runs: turns never overlap.
    let mut h = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, dispatch_args("coder"))]),
        gated(reply("Started.")),
        reply("Next."),
    ])
    .start();
    let conversation = h.open();
    h.say(&conversation, "Do it");
    h.task_started();
    h.requests(2);
    h.say(&conversation, "And this");
    h.message("the message", &|c| {
        *c == MessageContent::Text {
            text: "And this".to_string(),
        }
    });
    h.sync();
    assert_eq!(h.rig.reasoner.request_count(), 2, "it waits for the turn");
    h.rig.reasoner.release();
    h.message("the answer", &|c| {
        *c == MessageContent::Text {
            text: "Next.".to_string(),
        }
    });
    let started = h.count(&|e| matches!(e, Event::TurnStarted { .. }));
    assert_eq!(started, 2);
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
        TurnItem::user("About your earlier question \"Which colour?\": Blue".to_string())
    );
    h.stop();
}

#[test]
fn a_message_from_the_panel_a_question_was_asked_from_answers_it() {
    let mut h = Rig::new(vec![
        calls(vec![call("q", ASK_USER, ask_args("Which colour?"))]),
        reply("I'll pick blue."),
    ])
    .start();
    let conversation = h.open();
    h.say_from(&conversation, "Make it pretty", "todos");
    h.question();
    h.turn_finished();
    h.say_from(&conversation, "just pick one", "todos");
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: "I'll pick blue.".to_string(),
        }
    });
    assert_eq!(
        result_of(&h.requests(2)[1], "q").0,
        "The user did not pick an answer and wrote instead: [from panel todos] just pick one"
    );
    h.stop();
}

#[test]
fn a_message_from_another_panel_is_its_own_and_the_question_stays_open() {
    // Asked about one panel, then written in another panel's ask bar: the
    // message is not the answer.
    let mut h = Rig::new(vec![
        calls(vec![call("q", ASK_USER, ask_args("Live or mock?"))]),
        reply("Adding a Run button."),
        reply("Red it is."),
    ])
    .start();
    let conversation = h.open();
    h.say_from(&conversation, "Redo the preview", "app-preview");
    let question = h.question();
    h.turn_finished();
    h.say_from(&conversation, "add a run button", "build");
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: "Adding a Run button.".to_string(),
        }
    });
    let second = &h.requests(2)[1];
    assert_eq!(
        result_of(second, "q"),
        (crate::turn::STILL_OPEN.to_string(), false)
    );
    assert_eq!(
        last_item(second),
        TurnItem::user("[from panel build] add a run button".to_string())
    );
    // The question is still there to answer, and its answer comes as a
    // message of its own.
    h.turn_finished();
    h.send(Command::AnswerQuestion {
        conversation: conversation.clone(),
        question: question.id,
        answer: Answer::Option(1),
    });
    h.message("the last reply", &|c| {
        *c == MessageContent::Text {
            text: "Red it is.".to_string(),
        }
    });
    assert_eq!(
        last_item(&h.requests(3)[2]),
        TurnItem::user("About your earlier question \"Live or mock?\": Red".to_string())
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
    h.sync();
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
    // Past the inline budget, every round's result says to hand off.
    assert_eq!(result_of(last, "c6").0, "src/\nindex.html");
    let handed = format!("src/\nindex.html{HAND_OFF_NOW}");
    assert_eq!(result_of(last, "c7").0, handed);
    assert_eq!(result_of(last, "c23").0, handed);
    assert_eq!(last_item(last), TurnItem::user("continue".to_string()));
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
    // Stop once the model has the request, not before the turn reaches it.
    h.requests(1);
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
            outcome: Err(ReasonerError::Transport("aborted".to_string()).into()),
        },
    ])
    .start();
    let conversation = h.open();
    h.say(&conversation, "Look");
    let activity = thinking(&mut h);
    // Cancel once the model has the request, not before the turn reaches it.
    h.requests(1);
    h.send(Command::Cancel(activity));
    h.sync();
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
    h.requests(2);
    h.send(Command::StopTurn(conversation.clone()));
    h.next("the second cancelled activity", &|e| {
        *e == Event::ActivityFinished {
            id: second,
            outcome: ActivityOutcome::Cancelled,
        }
    });
    assert_eq!(
        h.count(
            &|e| matches!(e, Event::MessageAdded { message, .. } if matches!(message.content, MessageContent::Notice { .. }))
        ),
        0
    );
    assert_eq!(
        result_of(&h.requests(2)[1], "c1"),
        (STOPPED.to_string(), true)
    );
    // The turn is over: a late cancel of its activity is ignored, quietly.
    h.send(Command::Cancel(second));
    h.sync();
    assert_eq!(h.count(&|e| matches!(e, Event::Refused { .. })), 0);
    h.stop();
}

#[test]
fn a_stop_during_a_tool_round_closes_the_calls_not_yet_run() {
    let rig = Rig::with(
        vec![
            calls(vec![
                call("d1", DISPATCH_SPECIALIST, dispatch_args("coder")),
                call("d2", DISPATCH_SPECIALIST, dispatch_args("coder")),
                call("q", ASK_USER, ask_args("Which?")),
            ]),
            reply("Stopped, then."),
        ],
        Vec::new(),
        BackendStatus::Ready {
            version: "lev 1.0".to_string(),
        },
    );
    rig.backend.fail.set("gate_probe");
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Do it");
    let activity = thinking(&mut h);
    // The first dispatch's check is probing the backend: the round is under way.
    let backend = h.rig.backend.clone();
    wait_until("the probe", &mut || {
        backend.calls().contains(&FakeBackendCall::Probe)
    });
    h.send(Command::StopTurn(conversation.clone()));
    h.sync();
    h.rig.backend.probes.add_permits(1);
    h.next("the cancelled activity", &|e| {
        *e == Event::ActivityFinished {
            id: activity,
            outcome: ActivityOutcome::Cancelled,
        }
    });
    // Nothing started: not the dispatch being checked when the stop came,
    // nor anything after it.
    h.sync();
    assert!(h.rig.backend.started().is_empty());
    assert_eq!(h.rig.reasoner.request_count(), 1);
    assert_eq!(
        h.count(&|e| question_of(e).is_some()),
        0,
        "the question was never asked"
    );
    h.say(&conversation, "Never mind");
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: "Stopped, then.".to_string(),
        }
    });
    let request = &h.requests(2)[1];
    for call in ["d1", "d2", "q"] {
        assert_eq!(result_of(request, call), (STOPPED.to_string(), true));
    }
    let probes = h
        .rig
        .backend
        .calls()
        .iter()
        .filter(|c| **c == FakeBackendCall::Probe)
        .count();
    assert_eq!(probes, 1);
    h.stop();
}

#[test]
fn a_stop_after_a_question_in_the_round_cancels_the_turn_and_keeps_the_question() {
    let rig = Rig::with(
        vec![
            calls(vec![
                call("q", ASK_USER, ask_args("Which?")),
                call("d", DISPATCH_SPECIALIST, dispatch_args("coder")),
            ]),
            reply("Blue, then."),
        ],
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
    let question = h.question();
    let backend = h.rig.backend.clone();
    wait_until("the probe", &mut || {
        backend.calls().contains(&FakeBackendCall::Probe)
    });
    h.send(Command::StopTurn(conversation.clone()));
    h.sync();
    h.rig.backend.probes.add_permits(1);
    h.next("the cancelled activity", &|e| {
        *e == Event::ActivityFinished {
            id: activity,
            outcome: ActivityOutcome::Cancelled,
        }
    });
    // The question still waits for its answer, which resumes the loop.
    h.send(Command::AnswerQuestion {
        conversation,
        question: question.id,
        answer: Answer::Option(0),
    });
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: "Blue, then.".to_string(),
        }
    });
    let request = &h.requests(2)[1];
    assert_eq!(result_of(request, "q").0, "The user answered: Blue");
    assert!(result_of(request, "d").1);
    h.stop();
}

#[test]
fn a_stop_reaches_the_turn_while_the_dispatcher_is_busy() {
    let rig = Rig::new(vec![Step {
        gate: Gate::Cancel,
        events: Vec::new(),
        outcome: outcome(Vec::new(), StopReason::Cancelled),
    }]);
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Think");
    let activity = thinking(&mut h);
    // The turn has read the ledger, and waits on the model.
    let reasoner = Arc::clone(&h.rig.reasoner);
    wait_until("the model call", &mut || reasoner.request_count() == 1);
    // Reading the ledger now holds the dispatcher.
    h.rig.store.fail.set("gate_decisions");
    h.send(Command::LoadDecisions);
    h.rig.store.gate.wait_for_waiter();
    h.send(Command::StopTurn(conversation.clone()));
    h.next("the cancelled turn", &|e| {
        *e == Event::ActivityFinished {
            id: activity,
            outcome: ActivityOutcome::Cancelled,
        }
    });
    h.rig.store.gate.open();
    h.next("the ledger", &|e| matches!(e, Event::Decisions(_)));
    h.stop();
}

#[test]
fn stopping_or_cancelling_what_is_not_running_is_refused_but_an_unknown_activity_is_not() {
    let mut h = Rig::new(Vec::new()).start();
    let conversation = h.open();
    h.send(Command::StopTurn(conversation.clone()));
    assert_eq!(
        h.refused(&Subject::Conversation(conversation.clone())),
        NOTHING_TO_STOP
    );
    let gone = ConversationId("conv_gone".to_string());
    h.send(Command::StopTurn(gone.clone()));
    assert_eq!(h.refused(&Subject::Conversation(gone)), NOTHING_TO_STOP);
    // Headless clients probe liveness with Cancel(ActivityId(0)).
    for _ in 0..3 {
        h.send(Command::Cancel(ActivityId(0)));
    }
    let task = TaskId("task_gone".to_string());
    h.send(Command::CancelTask(task.clone()));
    assert_eq!(h.notice(), NOT_RUNNING);
    assert_eq!(h.refused(&Subject::Task(task.clone())), NOT_RUNNING);
    h.send(Command::AnswerTask {
        task: task.clone(),
        interaction: "i".to_string(),
        answer: TaskAnswer::Allow { note: None },
    });
    assert_eq!(h.notice(), NOT_RUNNING);
    assert_eq!(h.refused(&Subject::Task(task)), NOT_RUNNING);
    h.sync();
    assert_eq!(h.count(&|e| matches!(e, Event::Notice { .. })), 2);
    assert_eq!(h.count(&|e| matches!(e, Event::Refused { .. })), 4);
    // Besides the refusals, only what opening and syncing say: the
    // conversation with what the project's own calls cost, and the
    // workspace with its panels and surfaces (which come when they come).
    assert_eq!(
        h.count(&|e| !matches!(
            e,
            Event::Notice { .. }
                | Event::Refused { .. }
                | Event::Workspace(_)
                | Event::Panel(_)
                | Event::ConversationOpened { .. }
                // That no interview is planning the project.
                | Event::Planning(false)
                | Event::CallsSpent(_)
                // The panel proposals it keeps, listed: none here.
                | Event::Proposal(_)
        )),
        0
    );
    h.stop();
}

#[test]
fn a_task_is_cancelled_through_its_activity_or_directly() {
    let stop_offline =
        polywright_core::worker::with_details(STOP_FAILED, "could not reach the backend: offline");
    let mut h = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, dispatch_args("coder"))]),
        reply("Cancelled."),
    ])
    .start();
    let conversation = h.open();
    h.say(&conversation, "Do it");
    let activity = match h.next(
        "the task's activity",
        &|e| matches!(e, Event::ActivityStarted { label, .. } if label.starts_with("coder:")),
    ) {
        Event::ActivityStarted { id, .. } => id,
        other => unreachable!("{other:?}"),
    };
    let task = h.task_started();
    h.send(Command::Cancel(activity));
    let backend = h.rig.backend.clone();
    let cancelled = FakeBackendCall::Cancel(task.clone());
    wait_until("the cancel to reach the backend", &mut || {
        backend.calls().contains(&cancelled)
    });
    h.rig.backend.fail.set("cancel");
    h.send(Command::CancelTask(task.clone()));
    assert_eq!(h.notice(), stop_offline);
    assert_eq!(h.refused(&Subject::Task(task.clone())), stop_offline);
    h.send(Command::Cancel(activity));
    assert_eq!(h.refused(&Subject::Activity(activity)), stop_offline);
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
    // The dispatch heard it started; the card says how it ended.
    h.until("the reply and the card", &|seen| {
        let shown = |want: &dyn Fn(&MessageContent) -> bool| {
            seen.iter()
                .any(|e| matches!(e, Event::MessageAdded { message, .. } if want(&message.content)))
        };
        shown(&|c| matches!(c, MessageContent::Text { text } if text == "Cancelled."))
            && shown(&|c| {
                matches!(
                    c,
                    MessageContent::TaskFinished {
                        status: TaskStatus::Cancelled,
                        ..
                    }
                )
            })
    });
    let (report, is_error) = result_of(&h.requests(2)[1], "d");
    assert!(!is_error);
    assert!(report.starts_with("Started “Make it blue”"), "{report}");
    // Its activity is over: a late cancel of it is ignored, quietly.
    h.send(Command::Cancel(activity));
    h.sync();
    assert_eq!(h.count(&|e| matches!(e, Event::Refused { .. })), 2);
    h.stop();
}

#[test]
fn the_service_leaves_running_tasks_to_the_backend_when_the_ui_leaves() {
    let rig = Rig::with(
        vec![
            calls(vec![
                call("d1", DISPATCH_SPECIALIST, dispatch_args("coder")),
                call("d2", DISPATCH_SPECIALIST, dispatch_args("investigator")),
            ]),
            reply("Both started."),
        ],
        vec![FakeTaskScript::Events(vec![TaskEvent::Accepted {
            task: TaskId("ignored".to_string()),
            run_id: "run-7".to_string(),
        }])],
        BackendStatus::Ready {
            version: "lev 1.0".to_string(),
        },
    );
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Do it");
    h.task_started();
    h.task_started();
    h.turn_finished();
    h.until("the run id", &|seen| {
        seen.iter()
            .any(|e| matches!(e, Event::TaskUpdated(r) if r.run_id.is_some()))
    });
    h.rig.backend.wait_started(2);
    h.drop_link();
    let rig = h.join();
    assert_eq!(rig.backend.calls().last(), Some(&FakeBackendCall::Shutdown));
    let notes: Vec<String> = rig
        .store
        .transcript(&conversation)
        .into_iter()
        .filter_map(|record| match record {
            TranscriptRecord::Message { message } => match message.content {
                MessageContent::Notice { text, .. } => Some(text),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert!(
        notes.iter().any(|text| text
            == "PolyWright closed while \"Make it blue\" was running. It continues in Leviath \
                as run run-7, and PolyWright follows it again when this project is reopened."),
        "{notes:?}"
    );
    assert!(
        notes.iter().any(|text| text
            == "PolyWright closed before Leviath confirmed that \"Make it blue\" had started; it \
                is checked when this project is reopened."),
        "{notes:?}"
    );
    // Neither record was marked as failed.
    for record in rig.store.inner.load_tasks().unwrap() {
        assert!(!record.status.is_terminal(), "{record:?}");
    }
}

#[test]
fn run_service_returns_once_the_link_is_gone() {
    let rig = Rig::new(Vec::new());
    let (link, endpoint) = channel(Arc::new(|| {}));
    drop(link);
    run_service(rig.parts(), endpoint);
    assert_eq!(rig.backend.calls(), vec![FakeBackendCall::Shutdown]);
}
