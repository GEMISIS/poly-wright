//! The Project Creator for a new product: interview, proposal, setup,
//! scaffolding and the progress of each step. Shared helpers for the
//! creator's tests live here too.

use std::sync::atomic::Ordering;

use polywright_backend::tools::{
    ASK_USER, CHECK_ENVIRONMENT, PROPOSE_PANEL, PROPOSE_PROJECT, PROPOSE_VERSION_CONTROL,
};
use polywright_backend::{TaskEvent, TurnItem};
use polywright_core::conversation::{
    Answer, ConversationKind, CreatorMode, Message, MessageContent, NoticeTone, Role,
};
use polywright_core::creation::SCAFFOLD_TASK;
use polywright_core::decision::{
    AutonomyLevel, DecidedBy, DecisionCategory, DecisionStatus, Door, Impact,
};
use polywright_core::landing::Lander;
use polywright_core::progress::Doing;
use polywright_core::setup::BackendStatus;
use polywright_core::store::{StateStore, TranscriptRecord};
use polywright_core::task::{TaskDisposition, TaskResult, TaskStatus};
use polywright_core::worker::{CreationProgress, CreationStep, StepState, with_details};
use polywright_core::{ActivityKind, ActivityOutcome, Command, ConversationId, Event};
use serde_json::{Value, json};

use super::support::*;
use crate::creator::{SAVE_FAILED, SCAFFOLD_FAILED, SCAFFOLD_NOT_STARTED};
use crate::evidence::{GIT_SET_UP, VCS_EFFECT, VCS_TITLE};
use crate::generate::{GENERATE, NO_PANELS};
use crate::tasks::NO_COPY;

// ── Helpers ─────────────────────────────────────────────────────────────

pub(crate) fn proposal() -> Value {
    json!({
        "name": "Todo",
        "description": "A tiny todo list.",
        "kind": "static web app",
        "tools": ["html", "javascript"],
        "rationale": "Plain files agents can read and test.",
        "autonomy": "guide_me",
        "starting_setup": "Create index.html, app.js and a node:test test."
    })
}

/// A rig for a folder with no project state, in a git repository the user
/// already made.
pub(crate) fn creator_rig(steps: Vec<Step>) -> Rig {
    Rig::new(steps).without_state()
}

/// Start the creator in `mode`; returns its conversation.
pub(crate) fn start_creator(h: &mut Harness, mode: CreatorMode) -> ConversationId {
    h.send(Command::StartCreator(mode));
    match h.next("the creator", &|e| {
        matches!(e, Event::ConversationOpened { .. })
    }) {
        Event::ConversationOpened {
            conversation,
            messages,
            kind,
        } => {
            assert_eq!(kind, ConversationKind::Creator(mode));
            assert!(messages.is_empty());
            conversation
        }
        other => unreachable!("{other:?}"),
    }
}

/// A propose_panel argument for a small view.
pub(crate) fn view(id: &str) -> Value {
    json!({
        "id": id,
        "title": format!("{id} panel"),
        "description": "Made for this project",
        "pipeui": {"pipeui": 1, "ui": {"kind": "text", "text": "Hi"}}
    })
}

/// One step of progress.
pub(crate) fn step(step: CreationStep, state: StepState, detail: Option<&str>) -> CreationProgress {
    CreationProgress {
        step,
        state,
        detail: detail.map(str::to_string),
    }
}

/// Every progress report among `events`, in order.
pub(crate) fn progress(events: &[Event]) -> Vec<CreationProgress> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::CreationProgress(progress) => Some(progress.clone()),
            _ => None,
        })
        .collect()
}

/// Wait until setting up is over; returns the Project Agent's conversation.
pub(crate) fn finished(h: &mut Harness) -> ConversationId {
    match h.next("setting up to finish", &|e| {
        matches!(e, Event::CreationFinished { .. })
    }) {
        Event::CreationFinished { conversation } => conversation,
        other => unreachable!("{other:?}"),
    }
}

/// The Project Agent's conversation, once the interview ends.
pub(crate) fn project_agent_opened(h: &mut Harness) -> (ConversationId, Vec<Message>) {
    match h.next("the Project Agent's conversation", &|e| {
        matches!(
            e,
            Event::ConversationOpened {
                kind: ConversationKind::ProjectAgent,
                ..
            }
        )
    }) {
        Event::ConversationOpened {
            conversation,
            messages,
            ..
        } => (conversation, messages),
        other => unreachable!("{other:?}"),
    }
}

/// The result the creator's proposal call `call` got, from its saved
/// transcript.
pub(crate) fn saved_result(rig: &Rig, creator: &ConversationId, call: &str) -> (String, bool) {
    crate::context::history(&rig.store.transcript(creator))
        .into_iter()
        .find_map(|item| match item {
            TurnItem::ToolResult {
                id,
                output,
                is_error,
            } if id == call => Some((output, is_error)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no result for {call}"))
}

/// Accept the proposal the creator makes for "A todo app".
pub(crate) fn accept_proposal(h: &mut Harness, creator: &ConversationId) {
    let question = h.question();
    h.send(Command::AnswerQuestion {
        conversation: creator.clone(),
        question: question.id,
        answer: Answer::Option(0),
    });
}

// ── Tests ───────────────────────────────────────────────────────────────

#[test]
fn an_accepted_proposal_creates_and_scaffolds_the_project() {
    let rig = creator_rig(vec![
        calls(vec![call(
            "q",
            ASK_USER,
            json!({
                "question": "What are you building?", "door": "two_way",
                "category": "product", "impact": "high"
            }),
        )]),
        // The evidence says the project needs version control: ask.
        calls(vec![
            call("env", CHECK_ENVIRONMENT, json!({})),
            call(
                "vc",
                PROPOSE_VERSION_CONTROL,
                json!({"reason": "Your other projects use git, and this one is code."}),
            ),
        ]),
        calls(vec![call("p", PROPOSE_PROJECT, proposal())]),
        // The Project Agent's first turn: the message carried over from the
        // interview, which never waits for the panels.
        calls(vec![call("v5", PROPOSE_PANEL, view("dark-mode"))]),
        reply("Proposed a dark mode panel."),
        // Then the workspace generation.
        calls(vec![
            call("v1", PROPOSE_PANEL, view("roadmap")),
            call("v2", PROPOSE_PANEL, view("architecture")),
            call("v3", PROPOSE_PANEL, {
                let mut again = view("roadmap");
                again["base"] = json!(version_of(&view("roadmap")));
                again
            }),
            call("v4", PROPOSE_PANEL, view("tests")),
        ]),
        reply("Hello from the Project Agent: I added three panels."),
    ]);
    // A folder with no repository, beside another project that uses git.
    rig.vcs.repo.store(false, Ordering::SeqCst);
    let other = rig.surroundings().projects.join("api");
    std::fs::create_dir_all(other.join(".git")).unwrap();
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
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
    // Version control is asked about once, as a one-way door, with the
    // evidence beside the reason; nothing made the folder a repository yet.
    let git = h.question();
    assert!(h.rig.vcs.calls().is_empty());
    assert_eq!(
        (git.door, git.category, git.impact, git.recommended),
        (
            Door::OneWay,
            DecisionCategory::Environment,
            Impact::High,
            Some(0)
        )
    );
    assert!(
        git.prompt.starts_with(&format!(
            "{VCS_TITLE}\n\nYour other projects use git, and this one is code.\n\nWhat \
             PolyWright found:\n- This folder isn’t in a repository"
        )),
        "{}",
        git.prompt
    );
    assert!(
        git.prompt
            .contains("- All 1 of your other projects use git.\n"),
        "{}",
        git.prompt
    );
    assert!(git.prompt.ends_with(VCS_EFFECT), "{}", git.prompt);
    h.send(Command::AnswerQuestion {
        conversation: creator.clone(),
        question: git.id,
        answer: Answer::Option(0),
    });
    let question = h.question();
    assert_eq!(h.rig.vcs.calls(), ["init"]);
    let third = &h.requests(3)[2];
    let (report, _) = result_of(third, "env");
    assert!(report.contains("- api: git; tools unknown"), "{report}");
    assert_eq!(result_of(third, "vc"), (GIT_SET_UP.to_string(), false));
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
        "Create \"Todo\"?\n\nA tiny todo list.\n\nKind: static web app\nTools: html, javascript\n\
         Why: Plain files agents can read and test.\n\nThis saves the project's configuration \
         in its folder, and starts setting it up."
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
    assert_eq!(manifest.tools, ["html", "javascript"]);
    assert_eq!(manifest.preferences.autonomy, Some(AutonomyLevel::GuideMe));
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
            "Set up Todo",
            "Create index.html, app.js and a node:test test."
        )
    );
    // The interview so far was saved once .polywright/ existed.
    let saved = h.rig.store.inner.load_transcript(&creator).unwrap();
    assert!(crate::context::messages(&saved).len() >= 4, "{saved:#?}");

    // What the scaffolder is doing shows on its step: its stage and tool as
    // they are named, for the UI to word, and what it says in sentences.
    h.rig.backend.emit(
        &task,
        TaskEvent::Status {
            task: task.clone(),
            status: TaskStatus::Running {
                stage: Some("implement".to_string()),
            },
        },
    );
    h.rig.backend.emit(
        &task,
        TaskEvent::Tool {
            task: task.clone(),
            tool: "write_file".to_string(),
        },
    );
    h.rig.backend.emit(
        &task,
        TaskEvent::Activity {
            task: task.clone(),
            detail: "Writing index.html".to_string(),
        },
    );
    h.until("the scaffolder's stage", &|seen| {
        progress(seen).contains(&step(
            CreationStep::Scaffold,
            StepState::Running,
            Some("Writing index.html"),
        ))
    });
    let building = |tool: Option<&str>| Doing {
        stage: Some("implement".to_string()),
        tool: tool.map(str::to_string),
    };
    let doings: Vec<Event> = h
        .seen
        .iter()
        .filter(|e| matches!(e, Event::CreationDoing { .. }))
        .cloned()
        .collect();
    assert_eq!(
        doings,
        [
            Event::CreationDoing {
                step: CreationStep::Scaffold,
                doing: building(None),
            },
            Event::CreationDoing {
                step: CreationStep::Scaffold,
                doing: building(Some("write_file")),
            },
        ]
    );
    assert!(h.seen.iter().any(|e| matches!(
        e,
        Event::ActivityDoing { task: Some(t), doing, .. } if *t == task && *doing == building(Some("write_file"))
    )));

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
    let (fresh, messages) = project_agent_opened(&mut h);
    assert_ne!(fresh, creator);
    assert_eq!(messages.len(), 2);
    assert_eq!(
        h.rig.store.transcript(&fresh)[0],
        TranscriptRecord::opened(ConversationKind::ProjectAgent)
    );
    assert_eq!(
        h.rig.store.transcript(&creator)[0],
        TranscriptRecord::opened(ConversationKind::Creator(CreatorMode::NewProject))
    );
    assert_eq!(
        messages[0].content,
        MessageContent::Notice {
            text: "Todo is set up. Its starting setup is in your project.".to_string(),
            tone: NoticeTone::Success,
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

    // The carried message is answered first (what the user sent never
    // waits for the panels), then the workspace generation runs.
    h.message(
        "the carried message's reply",
        &|c| matches!(c, MessageContent::Text { text } if text == "Proposed a dark mode panel."),
    );
    h.message(
        "the Project Agent's reply",
        &|c| matches!(c, MessageContent::Text { text } if text.starts_with("Hello from")),
    );
    assert_eq!(finished(&mut h), fresh);
    let requests = h.requests(7);
    assert_eq!(requests.len(), 7);
    assert!(
        requests[3]
            .instructions
            .starts_with("You are the Project Agent.")
    );
    assert!(requests[3].history.contains(&TurnItem::User {
        text: "Also add dark mode".to_string()
    }));
    assert_eq!(
        requests[5].history.last(),
        Some(&TurnItem::User {
            text: GENERATE.to_string()
        })
    );
    assert!(block(&requests[5], "project").contains("name = \"Todo\""));
    // The generation's instruction is not shown as a message.
    let shown = crate::context::messages(&h.rig.store.transcript(&fresh));
    assert!(
        shown.iter().all(|m| m.content
            != MessageContent::Text {
                text: GENERATE.to_string()
            }),
        "{shown:#?}"
    );

    // The generated panels were accepted at once, with no assumption
    // recorded for them; the carried message's panel waits for the user.
    let workspace = h.rig.store.inner.load_workspace().unwrap();
    let views: Vec<(&str, bool)> = workspace
        .views
        .iter()
        .map(|v| (v.id.as_str(), v.accepted))
        .collect();
    assert_eq!(
        views,
        [
            ("dark-mode", false),
            ("roadmap", true),
            ("architecture", true),
            ("tests", true)
        ]
    );
    assert_eq!(
        h.count(&|e| matches!(e, Event::DecisionRecorded(r) if r.decided_by == DecidedBy::Agent)),
        0
    );
    assert_eq!(
        result_of(&requests[6], "v1"),
        (
            format!(
                "Added the panel \"roadmap panel\" to the workspace, at version {}.",
                version_of(&view("roadmap"))
            ),
            false
        )
    );

    let all = h.all();
    assert_eq!(
        progress(&all),
        [
            step(CreationStep::SaveConfig, StepState::Running, None),
            step(CreationStep::SaveConfig, StepState::Done, None),
            step(CreationStep::Scaffold, StepState::Running, None),
            step(
                CreationStep::Scaffold,
                StepState::Running,
                Some("Writing index.html")
            ),
            step(CreationStep::Scaffold, StepState::Done, None),
            step(CreationStep::Panels, StepState::Running, None),
            step(CreationStep::Panels, StepState::Done, Some("3 panels")),
        ]
    );
    // Setting up was recorded as it went, on this machine.
    let record = h.rig.store.inner.load_creation().unwrap().unwrap();
    assert!(record.finished);
    assert_eq!(
        (
            record.name.as_str(),
            &record.interview,
            record.call.as_str()
        ),
        ("Todo", &creator, "p")
    );
    assert_eq!(record.agent, Some(fresh.clone()));
    assert_eq!(record.task(SCAFFOLD_TASK), Some(&task));
    assert_eq!(record.panels, ["architecture", "roadmap", "tests"]);
    assert_eq!(
        record.steps,
        progress(&all)[..]
            .iter()
            .fold(Vec::new(), |mut latest: Vec<CreationProgress>, news| {
                latest.retain(|known| known.step != news.step);
                latest.push(news.clone());
                latest
            })
    );
    assert_eq!(
        all.iter()
            .filter(|e| matches!(e, Event::CreationFinished { .. }))
            .count(),
        1
    );
    // The creator's call got its result, and the creator did not run again.
    let (text, is_error) = saved_result(&h.rig, &creator, "p");
    assert!(!is_error);
    assert!(text.contains("Scaffolded."), "{text}");
    assert!(
        text.ends_with("the user can undo them in History."),
        "{text}"
    );
    // The scaffold landed like every task, and its workspace closed; git
    // was never asked to merge anything.
    let calls: Vec<String> = (h.rig.lander.calls().into_iter())
        .filter(|call| call != "history")
        .collect();
    assert!(
        calls
            .windows(2)
            .any(|pair| pair == [format!("land {}", task.0), format!("close {}", task.0)]),
        "{calls:?}"
    );
    let record = h.rig.store.inner.load_tasks().unwrap().remove(0);
    assert_eq!(record.disposition, TaskDisposition::Landed);
    assert!(
        !all.iter()
            .any(|e| matches!(e, Event::DecisionRecorded(record)
            if record.task.as_ref() == Some(&task))),
        "a landing is in History, not the ledger"
    );
    h.stop();
}

#[test]
fn changing_the_proposal_continues_the_interview() {
    let mut h = creator_rig(vec![
        calls(vec![call("p", PROPOSE_PROJECT, proposal())]),
        reply("What should change?"),
    ])
    .start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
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
    assert_eq!(progress(&h.all()), []);
    h.stop();
}

fn proposing() -> Vec<Step> {
    vec![
        calls(vec![call("p", PROPOSE_PROJECT, proposal())]),
        reply("Sorry about that."),
    ]
}

/// Start a new-project creator under `rig`, accept its proposal, and wait
/// until setting up is over.
fn accepted(rig: Rig) -> (Harness, ConversationId) {
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A todo app");
    accept_proposal(&mut h, &creator);
    finished(&mut h);
    (h, creator)
}

#[test]
fn a_project_whose_configuration_cannot_be_saved_stays_in_the_interview() {
    let rig = creator_rig(proposing());
    rig.store.fail.set("init");
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A todo app");
    accept_proposal(&mut h, &creator);
    h.message(
        "the creator's apology",
        &|c| matches!(c, MessageContent::Text { text } if text == "Sorry about that."),
    );
    let (text, is_error) = result_of(&h.requests(2)[1], "p");
    assert!(is_error);
    assert!(
        text.starts_with("Could not create .polywright/: "),
        "{text}"
    );
    assert!(h.rig.vcs.calls().is_empty());
    h.until("the setup to fail", &|seen| {
        seen.iter().any(|e| {
            matches!(e, Event::ActivityFinished { outcome: ActivityOutcome::Failed { message }, .. }
                if *message == text)
        })
    });
    let all = h.all();
    let detail = "init.test is not valid: a test failure";
    assert_eq!(
        progress(&all),
        [
            step(CreationStep::SaveConfig, StepState::Running, None),
            step(
                CreationStep::SaveConfig,
                StepState::Failed(SAVE_FAILED.to_string()),
                Some(detail)
            ),
        ]
    );
    assert!(
        !all.iter()
            .any(|e| matches!(e, Event::CreationFinished { .. }))
    );
    h.stop();

    let rig = creator_rig(proposing());
    rig.store.fail.set("save_manifest");
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A todo app");
    accept_proposal(&mut h, &creator);
    h.turn_finished();
    h.turn_finished();
    let (text, _) = result_of(&h.requests(2)[1], "p");
    assert!(
        text.starts_with("Could not create .polywright/: "),
        "{text}"
    );
    h.stop();
}

#[test]
fn accepting_a_project_never_makes_its_folder_a_repository_and_setup_still_starts() {
    let rig = creator_rig(proposing());
    rig.vcs.repo.store(false, Ordering::SeqCst);
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A todo app");
    accept_proposal(&mut h, &creator);
    // Tasks work in their own copy of the project, so no git is needed.
    h.task_started();
    h.until("the setup step", &|seen| {
        progress(seen).contains(&step(CreationStep::Scaffold, StepState::Running, None))
    });
    let all = h.all();
    assert_eq!(
        progress(&all)[..3],
        [
            step(CreationStep::SaveConfig, StepState::Running, None),
            step(CreationStep::SaveConfig, StepState::Done, None),
            step(CreationStep::Scaffold, StepState::Running, None),
        ]
    );
    assert!(h.rig.vcs.calls().is_empty(), "{:?}", h.rig.vcs.calls());
    assert!(!h.rig.vcs.repo.load(Ordering::SeqCst));
    let request = &h.rig.backend.wait_started(1)[0];
    assert_eq!(request.specialist, "scaffolder");
    assert_eq!(
        Some(request.workdir.clone()),
        h.rig.lander.find(&request.task).map(|w| w.dir)
    );
    h.stop();
}

#[test]
fn a_scaffolder_that_cannot_start_fails_its_step_and_the_project_still_opens() {
    let rig = Rig::with(
        proposing(),
        Vec::new(),
        BackendStatus::NotInstalled {
            hint: "brew install leviath".to_string(),
        },
    )
    .without_state();
    let (mut h, creator) = accepted(rig);
    let (text, is_error) = saved_result(&h.rig, &creator, "p");
    assert!(is_error);
    let problem = "Leviath, which runs specialists, is not installed: brew install leviath. Ask \
                   the user to install it, then try again.";
    assert_eq!(
        text,
        format!(
            "The project is set up (.polywright/), but project setup could not start: {problem}"
        )
    );
    // It was already a repository: git was left alone.
    assert!(h.rig.vcs.calls().is_empty());
    let all = h.all();
    // The Project Agent's first turn only replied, so no panels were made.
    assert_eq!(
        progress(&all),
        [
            step(CreationStep::SaveConfig, StepState::Running, None),
            step(CreationStep::SaveConfig, StepState::Done, None),
            step(CreationStep::Scaffold, StepState::Running, None),
            step(
                CreationStep::Scaffold,
                StepState::Failed(SCAFFOLD_NOT_STARTED.to_string()),
                Some(problem)
            ),
            step(CreationStep::Panels, StepState::Running, None),
            step(
                CreationStep::Panels,
                StepState::Failed(NO_PANELS.to_string()),
                None
            ),
        ]
    );
    let fresh = h.rig.store.inner.latest_conversation().unwrap().unwrap();
    let shown = crate::context::messages(&h.rig.store.transcript(&fresh));
    assert_eq!(
        shown[0].content,
        MessageContent::Notice {
            text: "Todo is set up, but its starting setup couldn't be created because project \
                   setup could not start. Ask the Project Agent to set it up when you're ready."
                .to_string(),
            tone: NoticeTone::Warning,
        }
    );
    h.stop();

    let rig = creator_rig(proposing());
    rig.lander.fail("open");
    let (h, creator) = accepted(rig);
    let (text, _) = saved_result(&h.rig, &creator, "p");
    assert!(
        text.ends_with(&with_details(
            NO_COPY,
            "couldn't open a test path: a test failure"
        )),
        "{text}"
    );
    h.stop();
}

#[test]
fn a_scaffolder_that_fails_fails_its_step_and_the_project_still_opens() {
    let mut h = creator_rig(proposing()).start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A todo app");
    accept_proposal(&mut h, &creator);
    let task = h.task_started();
    h.rig.backend.emit(
        &task,
        TaskEvent::Finished {
            task: task.clone(),
            status: TaskStatus::Failed {
                message: "npm is missing".to_string(),
            },
            result: None,
        },
    );
    let (_, messages) = project_agent_opened(&mut h);
    assert_eq!(
        messages[0].content,
        MessageContent::Notice {
            text:
                "Todo is set up; its project setup task failed: npm is missing. Tell the Project \
                   Agent what to work on next."
                    .to_string(),
            tone: NoticeTone::Warning,
        }
    );
    finished(&mut h);
    let all = h.all();
    assert!(progress(&all).contains(&step(
        CreationStep::Scaffold,
        StepState::Failed(SCAFFOLD_FAILED.to_string()),
        Some("failed: npm is missing")
    )));
    h.stop();
}

#[test]
fn a_new_project_with_nothing_to_scaffold_skips_the_scaffolder() {
    let mut empty = proposal();
    empty["starting_setup"] = json!("  ");
    let mut h = creator_rig(vec![
        calls(vec![call("p", PROPOSE_PROJECT, empty)]),
        calls(vec![call("v", PROPOSE_PANEL, view("roadmap"))]),
        reply("Added a roadmap."),
    ])
    .start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A todo app");
    accept_proposal(&mut h, &creator);
    let fresh = finished(&mut h);
    assert!(h.rig.backend.started().is_empty());
    let all = h.all();
    assert_eq!(
        progress(&all)[2..],
        [
            step(CreationStep::Scaffold, StepState::Skipped, None),
            step(CreationStep::Panels, StepState::Running, None),
            step(CreationStep::Panels, StepState::Done, Some("1 panel")),
        ]
    );
    let shown = crate::context::messages(&h.rig.store.transcript(&fresh));
    assert_eq!(
        shown[0].content,
        MessageContent::Notice {
            text: "Todo is set up. Tell the Project Agent what to work on next.".to_string(),
            tone: NoticeTone::Success,
        }
    );
    assert_eq!(
        saved_result(&h.rig, &creator, "p"),
        (crate::creator::SET_UP.to_string(), false)
    );
    h.stop();
}
