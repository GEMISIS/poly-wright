//! The Project Creator for a codebase that already exists, and the
//! workspace generation that follows every creator interview.

use std::sync::atomic::Ordering;

use polywright_backend::tools::{ASK_USER, LIST_DIR, PROPOSE_PROJECT, PROPOSE_VIEW, READ_FILE};
use polywright_backend::{ReasonerError, TurnItem};
use polywright_core::conversation::{CreatorMode, MessageContent, NoticeTone, Role};
use polywright_core::decision::AutonomyLevel;
use polywright_core::store::StateStore;
use polywright_core::worker::{CreationStep, StepState};
use polywright_core::{Command, Event};
use serde_json::{Value, json};

use super::creator::{
    accept_proposal, finished, progress, project_agent_opened, proposal, saved_result,
    start_creator, step, view,
};
use super::support::*;
use crate::creator::{GIT_NOT_AGREED, NO_SCAFFOLD, READ_FIRST, SET_UP};
use crate::generate::{NEEDS_MODEL, NO_PANELS, PANELS_STOPPED};

/// What the existing-project creator proposes: no scaffold.
fn existing_proposal() -> Value {
    let mut proposal = proposal();
    proposal["scaffold"] = json!("");
    proposal["rationale"] = json!("It already has a headless test runner.");
    proposal
}

fn autonomy_question() -> Value {
    json!({
        "question": "How much should I check with you?",
        "options": [{"label": "Balanced"}, {"label": "Guide me"}],
        "door": "two_way", "category": "other", "impact": "high"
    })
}

/// A folder with no project state that is a git repository, whose creator
/// reads, asks, proposes and then hands over to `then`.
fn existing_rig(then: Vec<Step>) -> Rig {
    let mut steps = vec![
        calls(vec![
            call("ls", LIST_DIR, json!({"path": ""})),
            call("read", READ_FILE, json!({"path": "src/app.js"})),
        ]),
        calls(vec![call("q", ASK_USER, autonomy_question())]),
        calls(vec![call("p", PROPOSE_PROJECT, existing_proposal())]),
    ];
    steps.extend(then);
    Rig::new(steps).without_state()
}

/// Answer the autonomy question with its first option.
fn answer_first(h: &mut Harness, creator: &polywright_core::ConversationId) {
    let question = h.question();
    h.send(Command::AnswerQuestion {
        conversation: creator.clone(),
        question: question.id,
        answer: polywright_core::conversation::Answer::Option(0),
    });
}

#[test]
fn the_existing_creator_reads_first_and_sets_up_without_a_scaffold() {
    let mut h = existing_rig(vec![
        calls(vec![
            call("v1", PROPOSE_VIEW, view("roadmap")),
            call("v2", PROPOSE_VIEW, view("tests")),
        ]),
        reply("I added a roadmap and a test panel."),
    ])
    .start();
    let creator = start_creator(&mut h, CreatorMode::ExistingProject);

    // It starts reading with no message from the user, and the request that
    // starts it is not shown.
    let first = &h.requests(1)[0];
    assert!(
        first
            .instructions
            .starts_with("You are the Project Creator, for an existing project.")
    );
    assert_eq!(first.tools, h.rig.catalog.existing_project_creator.tools);
    assert_eq!(
        first.history,
        vec![TurnItem::User {
            text: READ_FIRST.to_string()
        }]
    );
    answer_first(&mut h, &creator);
    let question = h.question();
    assert_eq!(
        question.prompt,
        "Set up \"Todo\"?\n\nA tiny todo list.\n\nKind: static web app\nStack: html, javascript\n\
         Why: It already has a headless test runner.\n\nThis saves PolyWright's configuration \
         with your code, so its panels and preferences travel with it. Nothing else in your \
         project changes."
    );
    let labels: Vec<&str> = question.options.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(labels, ["Set it up", "Change something"]);
    h.send(Command::AnswerQuestion {
        conversation: creator.clone(),
        question: question.id,
        answer: polywright_core::conversation::Answer::Option(0),
    });
    let (fresh, messages) = project_agent_opened(&mut h);
    assert_eq!(
        messages[0].content,
        MessageContent::Notice {
            text: "Todo is set up. Tell the Project Agent what to work on next.".to_string(),
            tone: NoticeTone::Success,
        }
    );
    assert_eq!(finished(&mut h), fresh);

    let all = h.all();
    assert_eq!(
        progress(&all),
        [
            step(CreationStep::SaveConfig, StepState::Running, None),
            step(CreationStep::SaveConfig, StepState::Done, None),
            step(CreationStep::VersionControl, StepState::Skipped, None),
            step(CreationStep::Scaffold, StepState::Skipped, None),
            step(CreationStep::Panels, StepState::Running, None),
            step(CreationStep::Panels, StepState::Done, Some("2 panels")),
        ]
    );
    // Nothing was scaffolded, and git was left alone.
    assert!(h.rig.backend.started().is_empty());
    assert!(h.rig.vcs.calls().is_empty());
    let manifest = h.rig.store.inner.load_manifest().unwrap().unwrap();
    assert_eq!(manifest.preferences.autonomy, Some(AutonomyLevel::GuideMe));
    let views: Vec<bool> = h
        .rig
        .store
        .inner
        .load_workspace()
        .unwrap()
        .views
        .iter()
        .map(|v| v.accepted)
        .collect();
    assert_eq!(views, [true, true]);
    assert_eq!(
        saved_result(&h.rig, &creator, "p"),
        (SET_UP.to_string(), false)
    );
    // The user never saw the request that started the creator.
    let shown = crate::context::messages(&h.rig.store.transcript(&creator));
    assert!(
        shown.iter().all(|m| m.role != Role::User
            || m.content
                != MessageContent::Text {
                    text: READ_FIRST.to_string()
                }),
        "{shown:#?}"
    );
    h.stop();
}

#[test]
fn an_existing_folder_without_git_says_so_and_becomes_a_repository() {
    let rig = existing_rig(Vec::new());
    rig.vcs.repo.store(false, Ordering::SeqCst);
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::ExistingProject);
    answer_first(&mut h, &creator);
    let question = h.question();
    assert!(
        question.prompt.ends_with(
            "This saves PolyWright's configuration with your code and makes this folder a git \
             repository, with what is here now as its first commit, so every change a \
             specialist makes can be reviewed and undone. Nothing else in your project changes."
        ),
        "{}",
        question.prompt
    );
    h.send(Command::AnswerQuestion {
        conversation: creator,
        question: question.id,
        answer: polywright_core::conversation::Answer::Option(0),
    });
    finished(&mut h);
    let all = h.all();
    assert_eq!(
        progress(&all)[2..4],
        [
            step(CreationStep::VersionControl, StepState::Running, None),
            step(CreationStep::VersionControl, StepState::Done, None),
        ]
    );
    assert_eq!(h.rig.vcs.calls(), ["init"]);
    h.stop();
}

#[test]
fn git_is_never_set_up_unless_the_accepted_proposal_said_so() {
    let mut h = existing_rig(Vec::new()).start();
    let creator = start_creator(&mut h, CreatorMode::ExistingProject);
    answer_first(&mut h, &creator);
    let question = h.question();
    assert!(!question.prompt.contains("git"), "{}", question.prompt);
    // The repository goes away before the user accepts.
    h.rig.vcs.repo.store(false, Ordering::SeqCst);
    h.send(Command::AnswerQuestion {
        conversation: creator,
        question: question.id,
        answer: polywright_core::conversation::Answer::Option(0),
    });
    finished(&mut h);
    let all = h.all();
    assert_eq!(
        progress(&all)[2],
        step(
            CreationStep::VersionControl,
            StepState::Skipped,
            Some(GIT_NOT_AGREED)
        )
    );
    assert!(h.rig.vcs.calls().is_empty());
    h.stop();
}

#[test]
fn the_existing_creator_may_not_propose_a_scaffold() {
    let rig = Rig::new(vec![
        calls(vec![call("p", PROPOSE_PROJECT, proposal())]),
        reply("I'll leave the scaffold out."),
    ])
    .without_state();
    let mut h = rig.start();
    start_creator(&mut h, CreatorMode::ExistingProject);
    h.turn_finished();
    let requests = h.requests(2);
    assert_eq!(
        result_of(&requests[1], "p"),
        (NO_SCAFFOLD.to_string(), true)
    );
    assert_eq!(h.count(&|e| super::support::question_of(e).is_some()), 0);
    h.stop();
}

/// Run an existing-project set-up whose workspace generation plays `then`,
/// and return the Panels step's last report.
fn generation_ending(
    then: Vec<Step>,
    stop: bool,
) -> (Harness, polywright_core::worker::CreationProgress) {
    let mut h = existing_rig(then).start();
    let creator = start_creator(&mut h, CreatorMode::ExistingProject);
    answer_first(&mut h, &creator);
    accept_proposal(&mut h, &creator);
    let (fresh, _) = project_agent_opened(&mut h);
    if stop {
        h.next(
            "the generation's turn",
            &|e| matches!(e, Event::TurnStarted { conversation, .. } if *conversation == fresh),
        );
        h.send(Command::StopTurn(fresh.clone()));
    }
    assert_eq!(finished(&mut h), fresh);
    let all = h.all();
    let last = progress(&all).pop().unwrap();
    (h, last)
}

#[test]
fn a_generation_without_a_model_fails_its_step_and_still_finishes() {
    let (h, last) = generation_ending(
        vec![fails(ReasonerError::NoCredentials(
            "no key in the keychain".to_string(),
        ))],
        false,
    );
    assert_eq!(
        last,
        step(
            CreationStep::Panels,
            StepState::Failed(NEEDS_MODEL.to_string()),
            Some("no API key: no key in the keychain")
        )
    );
    h.stop();
}

#[test]
fn a_generation_that_adds_no_panels_says_so() {
    let (h, last) = generation_ending(vec![reply("Nothing fits yet.")], false);
    assert_eq!(
        last,
        step(
            CreationStep::Panels,
            StepState::Failed(NO_PANELS.to_string()),
            None
        )
    );
    h.stop();
}

#[test]
fn a_stopped_generation_says_so_and_still_finishes() {
    let stopped = Step {
        gate: Gate::Cancel,
        events: Vec::new(),
        outcome: outcome(Vec::new(), polywright_backend::StopReason::Cancelled),
    };
    let (h, last) = generation_ending(vec![stopped], true);
    assert_eq!(
        last,
        step(
            CreationStep::Panels,
            StepState::Failed(PANELS_STOPPED.to_string()),
            None
        )
    );
    h.stop();
}

#[test]
fn a_stopped_generation_keeps_the_panels_it_made() {
    let made = calls(vec![call("v", PROPOSE_VIEW, view("roadmap"))]);
    let stopped = Step {
        gate: Gate::Cancel,
        events: Vec::new(),
        outcome: outcome(Vec::new(), polywright_backend::StopReason::Cancelled),
    };
    let (h, last) = generation_ending(vec![made, stopped], true);
    assert_eq!(
        last,
        step(CreationStep::Panels, StepState::Done, Some("1 panel"))
    );
    h.stop();
}
