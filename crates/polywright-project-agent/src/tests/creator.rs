//! The Project Creator: interview, proposal, setup and scaffolding.

use std::sync::atomic::Ordering;

use polywright_backend::tools::{ASK_USER, PROPOSE_PROJECT};
use polywright_backend::{TaskEvent, TurnItem};
use polywright_core::conversation::{Answer, MessageContent, Role};
use polywright_core::decision::{
    AutonomyLevel, DecidedBy, DecisionCategory, DecisionStatus, Door, Impact,
};
use polywright_core::setup::BackendStatus;
use polywright_core::store::{StateStore, TranscriptRecord};
use polywright_core::task::{TaskResult, TaskStatus};
use polywright_core::{ActivityKind, ActivityOutcome, Command, ConversationId, Event};
use serde_json::{Value, json};

use super::support::*;

fn proposal() -> Value {
    json!({
        "name": "Todo",
        "description": "A tiny todo list.",
        "kind": "static web app",
        "stack": ["html", "javascript"],
        "rationale": "Plain files agents can read and test.",
        "autonomy": "autonomous",
        "scaffold": "Create index.html, app.js and a node:test test."
    })
}

fn creator_rig(steps: Vec<Step>) -> Rig {
    let rig = Rig::new(steps).without_state();
    rig.vcs.repo.store(false, Ordering::SeqCst);
    rig
}

fn start_creator(h: &mut Harness) -> ConversationId {
    h.send(Command::StartCreator);
    match h.next("the creator", &|e| {
        matches!(e, Event::ConversationOpened { .. })
    }) {
        Event::ConversationOpened {
            conversation,
            messages,
            creator,
        } => {
            assert!(creator);
            assert!(messages.is_empty());
            conversation
        }
        other => unreachable!("{other:?}"),
    }
}

#[test]
fn an_accepted_proposal_creates_and_scaffolds_the_project() {
    let mut h = creator_rig(vec![
        calls(vec![call(
            "q",
            ASK_USER,
            json!({
                "question": "What are you building?", "door": "two_way",
                "category": "product", "impact": "high"
            }),
        )]),
        calls(vec![call("p", PROPOSE_PROJECT, proposal())]),
        reply("Hello from the Project Agent."),
    ])
    .start();
    let creator = start_creator(&mut h);
    h.say(&creator, "I want an app");
    let started = h.next("the thinking", &|e| {
        matches!(e, Event::ActivityStarted { .. })
    });
    assert!(
        matches!(started, Event::ActivityStarted { label, .. } if label == "Project Creator: thinking")
    );
    let interview = h.question();
    assert!(interview.allow_free_text);
    h.send(Command::AnswerQuestion {
        conversation: creator.clone(),
        question: interview.id,
        answer: Answer::Text("A todo list".to_string()),
    });
    let question = h.question();
    assert_eq!(
        (
            question.door,
            question.category,
            question.impact,
            question.recommended
        ),
        (
            Door::OneWay,
            DecisionCategory::Architecture,
            Impact::High,
            None
        )
    );
    assert_eq!(
        question.prompt,
        "Create \"Todo\"?\n\nA tiny todo list.\n\nKind: static web app\nStack: html, javascript\n\
         Why: Plain files agents can read and test.\n\nThis creates .polywright/ to keep the \
         project's state, makes this folder a git repository if it is not one yet, and starts \
         the scaffolder specialist to set it up."
    );
    let labels: Vec<&str> = question.options.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(labels, ["Create it", "Change something"]);
    let first = &h.requests(1)[0];
    assert!(
        first
            .instructions
            .starts_with("You are the Project Creator.")
    );
    assert_eq!(first.tools, h.rig.catalog.project_creator.tools);
    assert_eq!(block(first, "project"), "demo (no manifest yet)");

    h.send(Command::AnswerQuestion {
        conversation: creator.clone(),
        question: question.id,
        answer: Answer::Option(0),
    });
    let setting_up = match h.next(
        "the setup activity",
        &|e| matches!(e, Event::ActivityStarted { label, .. } if label == "Setting up Todo"),
    ) {
        Event::ActivityStarted {
            id,
            kind,
            cancellable,
            ..
        } => {
            assert_eq!((kind, cancellable), (ActivityKind::Background, false));
            id
        }
        other => unreachable!("{other:?}"),
    };
    h.next("the state", &|e| *e == Event::ProjectStateReady);
    let decision = loop {
        match h.next("the decision", &|e| matches!(e, Event::DecisionRecorded(_))) {
            Event::DecisionRecorded(record) if record.door == Door::OneWay => break record,
            _ => continue,
        }
    };
    assert_eq!(decision.choice, "Todo: static web app (html, javascript)");
    assert_eq!(
        (decision.decided_by, decision.status),
        (DecidedBy::User, DecisionStatus::Accepted)
    );
    assert_eq!(decision.summary, "Create \"Todo\"?");
    assert_eq!(decision.revert, None);
    let task = h.task_started();
    h.until("the setup to finish", &|seen| {
        seen.contains(&Event::ActivityFinished {
            id: setting_up,
            outcome: ActivityOutcome::Succeeded,
        })
    });
    let manifest = h.rig.store.inner.load_manifest().unwrap().unwrap();
    assert_eq!(manifest.name, "Todo");
    assert_eq!(manifest.description, "A tiny todo list.");
    assert_eq!(manifest.kind.as_deref(), Some("static web app"));
    assert_eq!(manifest.stack, ["html", "javascript"]);
    assert_eq!(
        manifest.preferences.autonomy,
        Some(AutonomyLevel::Autonomous)
    );
    assert!(h.rig.vcs.repo.load(Ordering::SeqCst));
    let request = &h.rig.backend.wait_started(1)[0];
    assert_eq!(
        (
            request.specialist.as_str(),
            request.title.as_str(),
            request.instructions.as_str()
        ),
        (
            "scaffolder",
            "Scaffold Todo",
            "Create index.html, app.js and a node:test test."
        )
    );
    // The interview so far was saved once .polywright/ existed.
    let saved = h.rig.store.inner.load_transcript(&creator).unwrap();
    assert!(crate::context::messages(&saved).len() >= 4, "{saved:#?}");

    // A message sent while scaffolding is carried into the new conversation.
    h.say(&creator, "Also add dark mode");
    h.message(
        "the queued message",
        &|c| matches!(c, MessageContent::Text { text } if text == "Also add dark mode"),
    );
    h.rig.backend.emit(
        &task,
        TaskEvent::Finished {
            task: task.clone(),
            status: TaskStatus::Succeeded,
            result: Some(TaskResult {
                summary: "Scaffolded.".to_string(),
                ..TaskResult::default()
            }),
        },
    );
    let (fresh, messages) = match h.next("the Project Agent's conversation", &|e| {
        matches!(e, Event::ConversationOpened { creator: false, .. })
    }) {
        Event::ConversationOpened {
            conversation,
            messages,
            ..
        } => (conversation, messages),
        other => unreachable!("{other:?}"),
    };
    assert_ne!(fresh, creator);
    assert_eq!(messages.len(), 2);
    assert_eq!(
        h.rig.store.transcript(&fresh)[0],
        TranscriptRecord::Opened { creator: false }
    );
    assert_eq!(
        h.rig.store.transcript(&creator)[0],
        TranscriptRecord::Opened { creator: true }
    );
    assert_eq!(
        messages[0].content,
        MessageContent::Notice {
            text: "Todo is set up; the scaffolder succeeded. Tell the Project Agent what to work \
                   on next."
                .to_string(),
        }
    );
    assert_eq!(
        (messages[1].role, &messages[1].content),
        (
            Role::User,
            &MessageContent::Text {
                text: "Also add dark mode".to_string()
            }
        )
    );
    h.message(
        "the Project Agent's reply",
        &|c| matches!(c, MessageContent::Text { text } if text.starts_with("Hello from")),
    );
    h.turn_finished();
    let requests = h.requests(3);
    assert_eq!(requests.len(), 3);
    assert!(
        requests[2]
            .instructions
            .starts_with("You are the Project Agent.")
    );
    assert_eq!(
        requests[2].history,
        vec![TurnItem::User {
            text: "Also add dark mode".to_string()
        }]
    );
    assert!(block(&requests[2], "project").contains("name = \"Todo\""));
    // The creator's call got its result, and the creator did not run again.
    let history = crate::context::history(&h.rig.store.inner.load_transcript(&creator).unwrap());
    assert!(history.iter().any(|item| matches!(item, TurnItem::ToolResult { id, output, is_error: false } if id == "p" && output.contains("Scaffolded."))));
    h.stop();
}

#[test]
fn changing_the_proposal_continues_the_interview() {
    let mut h = creator_rig(vec![
        calls(vec![call("p", PROPOSE_PROJECT, proposal())]),
        reply("What should change?"),
    ])
    .start();
    let creator = start_creator(&mut h);
    h.say(&creator, "A todo app");
    let question = h.question();
    h.send(Command::AnswerQuestion {
        conversation: creator.clone(),
        question: question.id,
        answer: Answer::Option(1),
    });
    match h.next("the decision", &|e| matches!(e, Event::DecisionRecorded(_))) {
        Event::DecisionRecorded(record) => assert_eq!(record.status, DecisionStatus::Rejected),
        other => unreachable!("{other:?}"),
    }
    h.message(
        "the follow-up",
        &|c| matches!(c, MessageContent::Text { text } if text == "What should change?"),
    );
    assert_eq!(
        result_of(&h.requests(2)[1], "p"),
        (
            "The user wants to change something: Change something".to_string(),
            false
        )
    );
    assert!(!h.rig.store.inner.exists());
    h.stop();
}

/// What the rig's last run saw, kept by [`accept`].
struct Accepted {
    rig: Rig,
    events: Vec<Event>,
}

impl std::ops::Deref for Accepted {
    type Target = Rig;
    fn deref(&self) -> &Rig {
        &self.rig
    }
}

/// How the "Setting up Todo" activity ended, once it has.
fn setup_end(events: &[Event]) -> Option<ActivityOutcome> {
    let id = events.iter().find_map(|e| match e {
        Event::ActivityStarted { id, label, .. } if label == "Setting up Todo" => Some(*id),
        _ => None,
    })?;
    events.iter().find_map(|e| match e {
        Event::ActivityFinished { id: done, outcome } if *done == id => Some(outcome.clone()),
        _ => None,
    })
}

/// How the "Setting up Todo" activity ended.
fn setup_outcome(accepted: &Accepted) -> ActivityOutcome {
    setup_end(&accepted.events).unwrap()
}

/// Accept a proposal under `rig` and return the proposal call's result.
fn accept(rig: Rig) -> (String, bool, Accepted) {
    let mut h = rig.start();
    let creator = start_creator(&mut h);
    h.say(&creator, "A todo app");
    let question = h.question();
    h.send(Command::AnswerQuestion {
        conversation: creator,
        question: question.id,
        answer: Answer::Option(0),
    });
    h.turn_finished();
    h.turn_finished();
    let (text, is_error) = result_of(&h.requests(2)[1], "p");
    h.until("the setup to end", &|seen| setup_end(seen).is_some());
    let events = h.all();
    let rig = h.stop();
    (text, is_error, Accepted { rig, events })
}

fn proposing() -> Vec<Step> {
    vec![
        calls(vec![call("p", PROPOSE_PROJECT, proposal())]),
        reply("Sorry about that."),
    ]
}

#[test]
fn a_project_that_cannot_be_created_says_why() {
    let rig = creator_rig(proposing());
    rig.store.fail.set("init");
    let (text, is_error, rig) = accept(rig);
    assert!(is_error);
    assert!(
        text.starts_with("Could not create .polywright/: "),
        "{text}"
    );
    assert!(rig.vcs.calls().is_empty());
    assert_eq!(
        setup_outcome(&rig),
        ActivityOutcome::Failed {
            message: text.clone()
        }
    );

    let rig = creator_rig(proposing());
    rig.store.fail.set("save_manifest");
    let (text, _, _) = accept(rig);
    assert!(
        text.starts_with("Could not create .polywright/: "),
        "{text}"
    );
}

#[test]
fn git_that_cannot_be_initialized_says_why() {
    let rig = creator_rig(proposing());
    rig.vcs.fail.set("init");
    let (text, is_error, rig) = accept(rig);
    assert!(is_error);
    assert_eq!(
        text,
        "Created .polywright/, but could not make the folder a git repository: git init failed: \
         a test failure"
    );
    assert!(rig.store.inner.exists());
}

#[test]
fn a_scaffolder_that_cannot_start_says_why() {
    let rig = Rig::with(
        proposing(),
        Vec::new(),
        BackendStatus::NotInstalled {
            hint: "brew install leviath".to_string(),
        },
    )
    .without_state();
    let (text, is_error, rig) = accept(rig);
    assert!(is_error);
    assert_eq!(
        text,
        "The project is set up (.polywright/ and git), but the scaffolder could not start: \
         Leviath, which runs specialists, is not installed: brew install leviath. Ask the user \
         to install it, then try again."
    );
    // It was already a repository: git was left alone.
    assert!(rig.vcs.calls().is_empty());

    let rig = creator_rig(proposing());
    rig.vcs.fail.set("worktree");
    let (text, _, _) = accept(rig);
    assert!(
        text.ends_with(
            "Could not create a git worktree for the task: git worktree failed: a test failure"
        ),
        "{text}"
    );
}
