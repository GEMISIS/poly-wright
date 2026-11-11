//! The Project Creator for a new product: interview, proposal, setup,
//! scaffolding and the progress of each step. Shared helpers for the
//! creator's tests live here too.

use std::sync::atomic::Ordering;

use polywright_backend::tools::{
    ASK_USER, CHECK_ENVIRONMENT, PROPOSE_PROJECT, PROPOSE_VERSION_CONTROL,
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
use polywright_core::workspace::WorkspaceManifest;
use polywright_core::{ActivityKind, ActivityOutcome, Command, ConversationId, Event};
use serde_json::{Value, json};

use super::support::*;
use crate::creator::{SAVE_FAILED, SCAFFOLD_FAILED, SCAFFOLD_NOT_STARTED};
use crate::evidence::{GIT_SET_UP, VCS_EFFECT, VCS_TITLE};
use crate::generate::{NO_DESIGNER, PANELS_FAILED};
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

/// One step of progress.
pub(crate) fn step(step: CreationStep, state: StepState, detail: Option<&str>) -> CreationProgress {
    CreationProgress {
        step,
        state,
        detail: detail.map(str::to_string),
        retries: Vec::new(),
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
        Event::CreationFinished { conversation, .. } => conversation,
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
        reply("Noted: dark mode."),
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
         Why: Plain files agents can read and test.\nHow much I check with you: Guide me, as \
         your settings say. Choose \"Change something\" to pick another.\n\nThis saves the project's configuration \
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
            text: format!(
                "Todo's starting setup is in your project. {}",
                crate::setup_agents::STILL_SETTING_UP
            ),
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

    // The carried message is answered, and the starting panels, which only
    // the panel designer makes, are reported as not made: there is none.
    assert_eq!(finished(&mut h), fresh);
    h.until("the carried message's reply", &|seen| {
        seen.iter().any(|e| {
            matches!(e, Event::MessageAdded { message, .. }
                if message.content == MessageContent::Text { text: "Noted: dark mode.".to_string() })
        })
    });
    let requests = h.requests(4);
    assert_eq!(requests.len(), 4);
    assert!(
        requests[3]
            .instructions
            .starts_with("You are the Project Agent.")
    );
    assert!(
        requests[3]
            .history
            .contains(&TurnItem::user("Also add dark mode".to_string()))
    );
    // The Project Agent never made a panel itself.
    assert_eq!(
        h.rig.store.inner.load_workspace().unwrap(),
        WorkspaceManifest::default()
    );
    let shown = crate::context::messages(&h.rig.store.transcript(&fresh));
    assert!(
        shown.iter().any(|m| m.content
            == MessageContent::Notice {
                text: format!(
                    "The starting panels weren't made: {NO_DESIGNER} Ask the Project Agent for \
                     them once that is fixed."
                ),
                tone: NoticeTone::Warning,
            }),
        "{shown:#?}"
    );
    assert_eq!(
        h.count(&|e| matches!(e, Event::DecisionRecorded(r) if r.decided_by == DecidedBy::Agent)),
        0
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
            step(
                CreationStep::Panels,
                StepState::Failed(PANELS_FAILED.to_string()),
                Some(NO_DESIGNER)
            ),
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
    assert!(record.panels.is_empty());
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
    // No designer ran, and nothing else makes panels: the step says so.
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
            step(
                CreationStep::Panels,
                StepState::Failed(PANELS_FAILED.to_string()),
                Some(NO_DESIGNER)
            ),
        ]
    );
    let fresh = h.rig.store.inner.latest_conversation().unwrap().unwrap();
    let shown = crate::context::messages(&h.rig.store.transcript(&fresh));
    assert_eq!(
        shown[0].content,
        MessageContent::Notice {
            text: format!(
                "Todo's starting setup couldn't be created because project setup could not \
                 start. Ask the Project Agent to set it up when you're ready. {}",
                crate::setup_agents::STILL_SETTING_UP
            ),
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
            text: format!(
                "Todo's project setup task failed: npm is missing. {}",
                crate::setup_agents::STILL_SETTING_UP
            ),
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
    let mut h = creator_rig(vec![calls(vec![call("p", PROPOSE_PROJECT, empty)])]).start();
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
            step(
                CreationStep::Panels,
                StepState::Failed(PANELS_FAILED.to_string()),
                Some(NO_DESIGNER)
            ),
        ]
    );
    let shown = crate::context::messages(&h.rig.store.transcript(&fresh));
    assert_eq!(
        shown[0].content,
        MessageContent::Notice {
            text: format!(
                "Todo's configuration is saved. {}",
                crate::setup_agents::STILL_SETTING_UP
            ),
            tone: NoticeTone::Success,
        }
    );
    // That it is set up is said once the rest is over; the invitation
    // that follows says what to do next.
    let set_up = MessageContent::Notice {
        text: "Todo is set up.".to_string(),
        tone: NoticeTone::Success,
    };
    assert!(shown.iter().any(|message| message.content == set_up));
    assert_eq!(
        saved_result(&h.rig, &creator, "p"),
        (crate::creator::SET_UP.to_string(), false)
    );
    h.stop();
}

/// `proposal()` with a live view asked for.
fn with_live_view() -> Value {
    let mut live = proposal();
    live["live_view"] = json!(" the game, run as [\"./game\"], in C++ ");
    live
}

/// Finish the scaffolder `task` as `status`.
fn finish_scaffold(h: &Harness, task: &polywright_core::TaskId, status: TaskStatus) {
    h.rig.backend.emit(
        task,
        TaskEvent::Finished {
            task: task.clone(),
            status,
            result: Some(TaskResult::default()),
        },
    );
}

#[test]
fn an_accepted_live_view_has_the_coder_add_its_client_once_the_scaffold_landed() {
    let mut h = creator_rig(vec![calls(vec![call(
        "p",
        PROPOSE_PROJECT,
        with_live_view(),
    )])])
    .start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A game");
    let question = h.question();
    assert!(
        question
            .prompt
            .contains("Live view:\n- the game, run as [\"./game\"], in C++."),
        "{}",
        question.prompt
    );
    h.send(Command::AnswerQuestion {
        conversation: creator.clone(),
        question: question.id,
        answer: Answer::Option(0),
    });
    let task = h.task_started();
    // Nothing starts the coder while the scaffold is being made.
    let record = h.rig.store.inner.load_creation().unwrap().unwrap();
    assert_eq!(
        record.live_view.as_deref(),
        Some("the game, run as [\"./game\"], in C++")
    );
    assert_eq!(h.rig.backend.wait_started(1).len(), 1);
    finish_scaffold(&h, &task, TaskStatus::Succeeded);
    let started = h.rig.backend.wait_started(2);
    let coder = &started[1];
    assert_eq!(
        (coder.specialist.as_str(), coder.title.as_str()),
        ("coder", "Add the live view client")
    );
    assert!(
        coder
            .instructions
            .contains("the game, run as [\"./game\"], in C++"),
        "{}",
        coder.instructions
    );
    assert!(
        coder
            .context
            .iter()
            .any(|(name, _)| name == crate::live_view::LIVE_VIEW_PROTOCOL),
        "the coder is given the protocol"
    );
    // It is asked once: the record no longer holds it.
    finished(&mut h);
    let record = h.rig.store.inner.load_creation().unwrap().unwrap();
    assert_eq!(record.live_view, None);
    // It is a step of setting up, running past "is set up", with its cost
    // counted toward setting up's once it lands.
    assert_eq!(
        record
            .step(CreationStep::LiveView)
            .map(|known| &known.state),
        Some(&StepState::Running)
    );
    assert_eq!(
        record.task(polywright_core::creation::LIVE_VIEW_TASK),
        Some(&coder.task)
    );
    h.rig.backend.emit(
        &coder.task,
        TaskEvent::Finished {
            task: coder.task.clone(),
            status: TaskStatus::Succeeded,
            result: Some(TaskResult {
                cost_micros: Some(4_900_000),
                ..TaskResult::default()
            }),
        },
    );
    h.until("the live view's step to end", &|seen| {
        progress(seen)
            .iter()
            .any(|known| known.step == CreationStep::LiveView && known.state == StepState::Done)
    });
    let record = h.rig.store.inner.load_creation().unwrap().unwrap();
    let spend = record.spend();
    assert_eq!(
        spend.step(CreationStep::LiveView).unwrap().micros,
        4_900_000
    );
    assert!(!spend.running());
    h.stop();
}

#[test]
fn a_live_view_is_not_wired_when_the_scaffold_did_not_land() {
    let mut h = creator_rig(vec![calls(vec![call(
        "p",
        PROPOSE_PROJECT,
        with_live_view(),
    )])])
    .start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A game");
    accept_proposal(&mut h, &creator);
    let task = h.task_started();
    finish_scaffold(
        &h,
        &task,
        TaskStatus::Failed {
            message: "no compiler".to_string(),
        },
    );
    finished(&mut h);
    assert_eq!(h.rig.backend.started().len(), 1, "only the scaffolder");
    h.stop();
}

#[test]
fn a_live_view_with_nothing_to_scaffold_is_not_recorded() {
    let mut live = with_live_view();
    live["starting_setup"] = json!("");
    let mut h = creator_rig(vec![calls(vec![call("p", PROPOSE_PROJECT, live)])]).start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A game");
    accept_proposal(&mut h, &creator);
    finished(&mut h);
    let record = h.rig.store.inner.load_creation().unwrap().unwrap();
    assert_eq!(record.live_view, None);
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}

#[test]
fn a_coder_that_cannot_start_is_a_warning_and_the_project_still_opens() {
    let mut h = creator_rig(vec![calls(vec![call(
        "p",
        PROPOSE_PROJECT,
        with_live_view(),
    )])])
    .start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A game");
    accept_proposal(&mut h, &creator);
    let task = h.task_started();
    h.rig.lander.fail("open");
    finish_scaffold(&h, &task, TaskStatus::Succeeded);
    let warning = h.notice();
    assert!(
        warning.starts_with("The live view's client couldn't be started: ")
            && warning.ends_with("Ask the Project Agent to add it when you're ready."),
        "{warning}"
    );
    h.until("setting up to finish", &|seen| {
        seen.iter()
            .any(|e| matches!(e, Event::CreationFinished { .. }))
    });
    assert_eq!(h.rig.backend.wait_started(1).len(), 1);
    h.stop();
}

#[test]
fn the_proposal_states_the_autonomy_it_uses_and_how_to_change_it() {
    let mut h = creator_rig(vec![calls(vec![call("p", PROPOSE_PROJECT, proposal())])]).start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A todo app");
    let question = h.question();
    assert!(
        question.prompt.contains(
            "\nHow much I check with you: Guide me, as your settings say. Choose \"Change \
             something\" to pick another."
        ),
        "{}",
        question.prompt
    );
    h.stop();
    for (level, words) in [("balanced", "Balanced"), ("autonomous", "Autonomous")] {
        let mut args = proposal();
        args["autonomy"] = json!(level);
        let mut h = creator_rig(vec![calls(vec![call("p", PROPOSE_PROJECT, args)])]).start();
        let creator = start_creator(&mut h, CreatorMode::NewProject);
        h.say(&creator, "A todo app");
        let question = h.question();
        assert!(
            question
                .prompt
                .contains(&format!("How much I check with you: {words},")),
            "{}",
            question.prompt
        );
        h.stop();
    }
    // With none stated, the question doesn't mention it.
    let mut args = proposal();
    args.as_object_mut().unwrap().remove("autonomy");
    let mut h = creator_rig(vec![calls(vec![call("p", PROPOSE_PROJECT, args)])]).start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A todo app");
    assert!(!h.question().prompt.contains("check with you"));
    h.stop();
}

/// A proposal whose levels are kept as markdown.
fn text_levels() -> Value {
    let mut text = proposal();
    text["kinds"] = json!([
        {"id": "level", "name": "Level", "description": "One level's layout.",
         "parts": [{"name": "layout", "accepts": "text/markdown", "contract": "text@1", "spec": {}}], "folder": "levels"}
    ]);
    text
}

#[test]
fn a_new_project_s_layout_kept_as_text_is_sent_back_once_then_accepted_as_it_is() {
    let mut structured = text_levels();
    structured["kinds"][0]["parts"][0]["accepts"] = json!("application/json");
    structured["kinds"][0]["parts"][0]["contract"] = json!("data@1");
    structured["kinds"][0]["parts"][0]["spec"] = json!({"schema": {"type": "object"}});
    let mut h = creator_rig(vec![
        calls(vec![call("p1", PROPOSE_PROJECT, text_levels())]),
        calls(vec![call("p2", PROPOSE_PROJECT, structured)]),
        calls(vec![call("p3", PROPOSE_PROJECT, text_levels())]),
        reply("Done."),
    ])
    .start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A game");
    // The structured proposal is the one the user is asked about; the text
    // one was answered with why it went back.
    let question = h.question();
    let (text, failed) = result_of(&h.requests(2)[1], "p1");
    assert!(failed);
    assert!(text.starts_with(crate::starting::REVISE_FORMATS), "{text}");
    assert!(
        text.contains("- Level (level): its part \"layout\" takes text/markdown"),
        "{text}"
    );
    assert!(question.prompt.contains("Level: layout (application/json)"));
    // The round is used: the same text proposal is now the creator's word.
    h.send(Command::AnswerQuestion {
        conversation: creator.clone(),
        question: question.id,
        answer: Answer::Option(1),
    });
    let again = h.question();
    assert!(
        again.prompt.contains("Level: layout (text/markdown)"),
        "{}",
        again.prompt
    );
    h.stop();
}

#[test]
fn an_existing_project_s_kinds_are_never_sent_back_about_formats() {
    let mut existing = text_levels();
    existing["starting_setup"] = json!("");
    let mut h = creator_rig(vec![calls(vec![call("p", PROPOSE_PROJECT, existing)])]).start();
    let creator = start_creator(&mut h, CreatorMode::ExistingProject);
    h.say(&creator, "Set it up");
    let question = h.question();
    assert!(question.prompt.contains("Level: layout (text/markdown)"));
    h.stop();
}

#[test]
fn an_interview_that_left_no_request_for_the_panels_says_none_were_made() {
    use crate::generate::{Designer, NO_PANELS_MADE};
    let unit = Rig::new(Vec::new()).unit();
    *unit.service.record.lock().unwrap() =
        Some(polywright_core::creation::CreationRecord::default());
    let creator = ConversationId("creator".to_string());
    let mut state = unit.service.state();
    state.conversations.insert(
        creator.clone(),
        crate::conversation::Conversation::default(),
    );
    let done = ("Set up.".to_string(), NoticeTone::Success);
    let id = unit.service.end_creator(&mut state, &creator, done);
    let generation = state.conversations[&id].generation.clone().unwrap();
    assert_eq!(
        generation.designer,
        Designer::Ended(NO_PANELS_MADE.to_string())
    );
}
