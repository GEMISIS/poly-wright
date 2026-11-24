//! The whole loop, end to end: clarify, answer, dispatch and say so, follow
//! the task (status, a request for input, the answer, the result and its
//! card), and report when the user asks.

use polywright_backend::fake::{FakeBackendCall, FakeTaskScript};
use polywright_backend::tools::{ASK_USER, DISPATCH_SPECIALIST};
use polywright_backend::{Interaction, InteractionAnswer, InteractionKind, TaskEvent, TurnItem};
use polywright_core::conversation::{
    Answer, ConversationKind, MessageContent, QuestionOption, Role,
};
use polywright_core::decision::{DecidedBy, DecisionCategory, DecisionStatus, Door, Impact};
use polywright_core::landing::Lander;
use polywright_core::settings::DEFAULT_MODEL;
use polywright_core::setup::BackendStatus;
use polywright_core::store::TranscriptRecord;
use polywright_core::task::{TaskResult, TaskStatus};
use polywright_core::{ActivityKind, ActivityOutcome, Command, Event, TaskAnswer, TaskId};
use polywright_testkit::wait_until;

use super::support::*;

/// What the Project Agent says once the task has started.
const STARTED: &str = "I started it: the coder is making the accent blue.";

/// What it says when the user asks how it went.
const DONE: &str = "Done: the accent is blue. Review it in Changes.";

fn accepted() -> FakeTaskScript {
    FakeTaskScript::Events(vec![TaskEvent::Accepted {
        task: TaskId("ignored".to_string()),
        run_id: "run-7".to_string(),
    }])
}

#[test]
fn a_request_is_clarified_dispatched_followed_and_reported() {
    let rig = Rig::with(
        vec![
            calls(vec![call("c1", ASK_USER, ask_args("Which accent colour?"))]),
            calls(vec![call(
                "c2",
                DISPATCH_SPECIALIST,
                dispatch_args("coder"),
            )]),
            reply(STARTED),
            reply(DONE),
        ],
        vec![accepted()],
        BackendStatus::Ready {
            version: "lev 1.0".to_string(),
        },
    );
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Make the accent nicer");

    // The message, the thinking activity and the turn, in that order.
    let mine = h.message("my message", &|c| matches!(c, MessageContent::Text { .. }));
    assert_eq!(mine.role, Role::User);
    let started = h.next("the thinking activity", &|e| {
        matches!(e, Event::ActivityStarted { .. })
    });
    let Event::ActivityStarted {
        id: thinking,
        label,
        kind,
        cancellable,
    } = started
    else {
        unreachable!()
    };
    assert_eq!(
        (label.as_str(), kind, cancellable),
        ("Project Agent: thinking", ActivityKind::Agent, true)
    );
    h.next("the turn", &|e| matches!(e, Event::TurnStarted { .. }));
    // The tool call is shown as what it does, never by its name alone.
    h.next("the tool call shown", &|e| {
        matches!(e, Event::ActivityDoing { id, task: None, doing }
            if *id == thinking && doing.stage.is_none() && doing.tool.as_deref() == Some("ask_user"))
    });

    // The question pauses the loop: the turn finishes without a result.
    let question = h.question();
    assert_eq!(question.prompt, "Which accent colour?");
    assert_eq!(
        question.options,
        vec![
            QuestionOption {
                label: "Blue".to_string(),
                description: "Calm".to_string()
            },
            QuestionOption {
                label: "Red".to_string(),
                description: String::new()
            },
        ]
    );
    assert_eq!(
        (question.recommended, question.allow_free_text),
        (Some(0), true)
    );
    assert_eq!(
        (question.door, question.category, question.impact),
        (Door::TwoWay, DecisionCategory::Design, Impact::High)
    );
    h.turn_finished();
    h.next("the thinking activity to finish", &|e| {
        *e == Event::ActivityFinished {
            id: thinking,
            outcome: ActivityOutcome::Succeeded,
        }
    });

    // The answer is recorded and the loop continues with it.
    h.send(Command::AnswerQuestion {
        conversation: conversation.clone(),
        question: question.id.clone(),
        answer: Answer::Option(0),
    });
    h.message("the answer", &|c| {
        matches!(c, MessageContent::Answer { .. })
    });
    let decision = match h.next("the decision", &|e| matches!(e, Event::DecisionRecorded(_))) {
        Event::DecisionRecorded(record) => record,
        other => unreachable!("{other:?}"),
    };
    assert_eq!(
        (
            decision.summary.as_str(),
            decision.choice.as_str(),
            decision.decided_by,
            decision.status
        ),
        (
            "Which accent colour?",
            "Blue",
            DecidedBy::User,
            DecisionStatus::Accepted
        )
    );
    assert_eq!(
        decision.revert.as_deref(),
        Some("Tell the Project Agent you changed your mind.")
    );

    // The dispatch starts a task in its own workspace and activity, and the
    // turn goes on: the agent says it started it.
    let task = h.task_started();
    let second = h.requests(2)[1].clone();
    assert_eq!(
        result_of(&second, "c1"),
        ("The user answered: Blue".to_string(), false)
    );
    let news = h.message("the news", &|c| {
        *c == MessageContent::Text {
            text: STARTED.to_string(),
        }
    });
    assert_eq!(news.role, Role::Agent);
    assert_eq!(
        result_of(&h.requests(3)[2], "c2"),
        (format!("Started “Make it blue” (task {})", task.0), false)
    );
    let request = &h.rig.backend.wait_started(1)[0];
    assert_eq!(request.task, task);
    assert_eq!(request.specialist, "coder");
    assert_eq!(request.title, "Make it blue");
    assert_eq!(request.instructions, "Change the accent colour to blue");
    assert_eq!(request.constraints, vec!["no new dependencies".to_string()]);
    assert_eq!(request.acceptance, vec!["the tests pass".to_string()]);
    assert_eq!(
        Some(request.workdir.clone()),
        h.rig.lander.find(&task).map(|w| w.dir)
    );
    assert!(request.unattended);
    assert!(
        !request.run_without_asking,
        "off unless the user turns it on"
    );
    assert_eq!(request.graph, serde_json::json!({"stages": ["coder"]}));
    assert_eq!(request.context[0].0, "project");
    assert!(
        request.context[0].1.contains("name = \"demo\""),
        "{}",
        request.context[0].1
    );
    assert_eq!(
        request.context[1],
        ("request".to_string(), "Make the accent nicer".to_string())
    );
    assert_eq!(request.metadata["polywright.project"], "demo");
    assert_eq!(request.metadata["polywright.task"], task.0);
    assert_eq!(request.metadata["polywright.conversation"], conversation.0);
    h.until("the task's activity and run id", &|seen| {
        seen.iter().any(
            |e| matches!(e, Event::ActivityStarted { label, .. } if label == "coder: Make it blue"),
        ) && seen
            .iter()
            .any(|e| matches!(e, Event::TaskUpdated(r) if r.run_id.as_deref() == Some("run-7")))
            && seen
                .iter()
                .filter(|e| matches!(e, Event::TurnFinished { .. }))
                .count()
                == 2
    });

    // Status, a request for input, and the user's answer.
    h.rig.backend.emit(
        &task,
        TaskEvent::Status {
            task: task.clone(),
            status: TaskStatus::Running {
                stage: Some("implement".to_string()),
            },
        },
    );
    h.next("the stage", &|e| {
        matches!(e, Event::ActivityDoing { task: Some(t), doing, .. }
            if *t == task && doing.stage.as_deref() == Some("implement") && doing.tool.is_none())
    });
    h.rig.backend.emit(
        &task,
        TaskEvent::NeedsInput {
            task: task.clone(),
            interaction: Interaction {
                id: "i1".to_string(),
                kind: InteractionKind::ToolApproval,
                prompt: "Run the tests?".to_string(),
                options: Vec::new(),
                tool: Some("shell: npm test".to_string()),
                answer_options: scopes(),
                call: None,
            },
        },
    );
    let needs = h.next("the request for input", &|e| {
        matches!(e, Event::TaskNeedsInput { .. })
    });
    assert_eq!(
        needs,
        Event::TaskNeedsInput {
            task: task.clone(),
            interaction: "i1".to_string(),
            prompt: "Run the tests?\nshell: npm test\nApprove runs \"shell: npm test\" once"
                .to_string(),
            // A test run stays in the workspace: no one-way door.
            door: Door::TwoWay,
            options: scopes(),
            call: None,
        }
    );
    h.next("the waiting status", &|e| {
        matches!(e, Event::TaskUpdated(r) if r.status == TaskStatus::NeedsAttention { reason: "Run the tests?\nshell: npm test".to_string() })
    });
    h.send(Command::AnswerTask {
        task: task.clone(),
        interaction: "i1".to_string(),
        answer: TaskAnswer::Allow { note: None },
    });
    let backend = h.rig.backend.clone();
    let answered = FakeBackendCall::Answer {
        task: task.clone(),
        interaction: "i1".to_string(),
        answer: InteractionAnswer::Option {
            id: "allow".to_string(),
            feedback: None,
        },
    };
    wait_until("the answer to reach the backend", &mut || {
        backend.calls().contains(&answered)
    });
    h.next(
        "the task running again",
        &|e| matches!(e, Event::TaskUpdated(r) if r.status == TaskStatus::Running { stage: None }),
    );

    // The result, with the files its workspace changed.
    h.rig.backend.emit(
        &task,
        TaskEvent::Finished {
            task: task.clone(),
            status: TaskStatus::Succeeded,
            result: Some(TaskResult {
                summary: "The accent is blue.".to_string(),
                ..TaskResult::default()
            }),
        },
    );
    let finished = match h.next(
        "the finished record",
        &|e| matches!(e, Event::TaskUpdated(r) if r.status == TaskStatus::Succeeded),
    ) {
        Event::TaskUpdated(record) => *record,
        other => unreachable!("{other:?}"),
    };
    let result = finished.result.clone().unwrap();
    assert_eq!(result.summary, "The accent is blue.");
    assert_eq!(result.changed_files, default_changes());
    h.message("the task's end", &|c| {
        matches!(c, MessageContent::TaskFinished { status: TaskStatus::Succeeded, summary, .. } if summary == "The accent is blue.")
    });
    h.next("the task's activity to finish", &|e| {
        matches!(
            e,
            Event::ActivityFinished {
                outcome: ActivityOutcome::Succeeded,
                ..
            }
        )
    });
    // The card is the task's whole say: no turn follows it.
    h.sync();
    assert_eq!(h.rig.reasoner.request_count(), 3);

    // The user asks, and the agent reads the result in its context.
    h.say(&conversation, "How did it go?");
    h.next("the reply streaming", &|e| {
        matches!(e, Event::ReplyDelta { .. })
    });
    let reply = h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: DONE.to_string(),
        }
    });
    assert_eq!(reply.role, Role::Agent);
    h.turn_finished();

    let requests = h.requests(4);
    let fourth = &requests[3];
    assert_eq!(
        block(fourth, "tasks"),
        format!(
            "- Make it blue [{}] (coder, succeeded; changes landed): changed dark.css, \
             index.html\n  Result: The accent is blue.",
            task.0
        )
    );
    assert_eq!(
        last_item(fourth),
        TurnItem::user("How did it go?".to_string())
    );
    assert_eq!(block(fourth, "decisions"), "Which accent colour?: Blue");
    // It landed in the project through the lander; git was never asked.
    assert!(h.rig.vcs.calls().is_empty());
    let landed = h.rig.lander.calls();
    assert!(landed.contains(&format!("land {}", task.0)), "{landed:?}");
    assert!(result.notes.is_empty());

    // What the first request carried.
    let first = &requests[0];
    assert_eq!(first.instructions, "You are the Project Agent.");
    let specialists = block(first, "specialists");
    assert!(specialists.contains("- coder: does coder work\n"));
    assert!(specialists.contains("- investigator: does investigator work (read-only)\n"));
    assert!(block(first, "preferences").contains("Autonomy: Balanced."));
    let labels: Vec<&str> = first.context.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(
        labels,
        [
            "project",
            "kinds",
            "specialists",
            "preferences",
            "decisions",
            "files",
            "panels",
            "tasks",
            "file_reads",
            "panel_reads",
            "checks",
        ]
    );
    assert_eq!(block(first, "files"), "src/\n  app.js\nindex.html");
    // Empty regions are left out of what is sent.
    for empty in ["tasks", "decisions", "panels"] {
        assert_eq!(block(first, empty), "", "{empty}");
    }
    assert_eq!(
        first.history,
        vec![TurnItem::user("Make the accent nicer".to_string())]
    );
    // Nothing read of Leviath yet: the chat role's whole list, its head
    // the turn's model.
    let open = polywright_core::capability::roles::table()
        .names(polywright_core::capability::roles::Role::Chat);
    assert_eq!(first.models, open);
    assert_ne!(first.models[0], DEFAULT_MODEL);
    assert_eq!(first.effort.as_deref(), Some("low"));
    assert_eq!(first.max_output_tokens, Some(8192));
    assert_eq!(first.tools, h.rig.catalog.project_agent.tools);

    // Everything was persisted, and the history replays verbatim.
    let transcript = h.rig.store.transcript(&conversation);
    let replayed = crate::context::history(&transcript);
    let mut expected = fourth.history.clone();
    expected.push(TurnItem::Agent {
        text: DONE.to_string(),
    });
    assert_eq!(replayed, expected);
    // The message, the question and its answer, the task's start, the news,
    // its card, the question about it, and the reply.
    let shown = transcript
        .iter()
        .filter(|r| matches!(r, TranscriptRecord::Message { .. }))
        .count();
    assert_eq!(shown, 8, "{transcript:#?}");
    assert_eq!(
        transcript[0],
        TranscriptRecord::opened(ConversationKind::ProjectAgent)
    );

    let rig = h.stop();
    assert_eq!(rig.backend.calls().last(), Some(&FakeBackendCall::Shutdown));
}
