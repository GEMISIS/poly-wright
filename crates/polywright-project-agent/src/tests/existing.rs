//! The Project Creator for a codebase that already exists, whose set-up
//! has the panel designer make its starting panels like a new project's.

use std::sync::atomic::Ordering;

use polywright_backend::TurnItem;
use polywright_backend::tools::{ASK_USER, LIST_DIR, PROPOSE_PROJECT, READ_FILE};
use polywright_core::Command;
use polywright_core::conversation::{CreatorMode, MessageContent, NoticeTone, Role};
use polywright_core::decision::AutonomyLevel;
use polywright_core::store::StateStore;
use polywright_core::worker::{CreationStep, StepState};
use serde_json::{Value, json};

use super::creator::{
    finished, progress, project_agent_opened, proposal, saved_result, start_creator, step,
};
use super::support::*;
use crate::creator::{NO_SCAFFOLD, READ_FIRST, SET_UP};
use crate::generate::{NO_DESIGNER, PANELS_FAILED};

/// What the existing-project creator proposes: no scaffold.
fn existing_proposal() -> Value {
    let mut proposal = proposal();
    proposal["starting_setup"] = json!("");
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
    let mut h = existing_rig(Vec::new()).start();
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
    assert_eq!(first.history, vec![TurnItem::user(READ_FIRST.to_string())]);
    answer_first(&mut h, &creator);
    let question = h.question();
    assert_eq!(
        question.prompt,
        "Set up \"Todo\"?\n\nA tiny todo list.\n\nKind: static web app\nTools: html, javascript\n\
         Why: It already has a headless test runner.\nHow much I check with you: Guide me, as your \
         settings say. Choose \"Change something\" to pick another.\n\nThis saves PolyWright's configuration \
         with your project, so its panels and preferences travel with it, and has the panel \
         designer make its starting panels. Nothing else in your project's own files changes."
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
            text: format!(
                "Todo's configuration is saved. {}",
                crate::setup_agents::STILL_SETTING_UP
            ),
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
            step(CreationStep::Scaffold, StepState::Skipped, None),
            // The panel designer makes its panels, and there is none here:
            // the Project Agent never makes them itself.
            step(
                CreationStep::Panels,
                StepState::Failed(PANELS_FAILED.to_string()),
                Some(NO_DESIGNER)
            ),
        ]
    );
    // Nothing was scaffolded, and git was left alone.
    assert!(h.rig.backend.started().is_empty());
    assert!(h.rig.vcs.calls().is_empty());
    let manifest = h.rig.store.inner.load_manifest().unwrap().unwrap();
    assert_eq!(manifest.preferences.autonomy, Some(AutonomyLevel::GuideMe));
    assert!(h.rig.store.inner.load_workspace().unwrap().views.is_empty());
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
fn setting_up_a_folder_without_git_never_makes_it_a_repository() {
    let rig = existing_rig(Vec::new());
    rig.vcs.repo.store(false, Ordering::SeqCst);
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::ExistingProject);
    answer_first(&mut h, &creator);
    let question = h.question();
    assert!(!question.prompt.contains("git"), "{}", question.prompt);
    assert!(
        question.prompt.ends_with(crate::creator::EXISTING_EFFECT),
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
    let steps: Vec<CreationStep> = progress(&all).iter().map(|p| p.step).collect();
    assert!(steps.iter().all(|step| {
        [
            CreationStep::SaveConfig,
            CreationStep::Scaffold,
            CreationStep::Panels,
        ]
        .contains(step)
    }));
    assert!(h.rig.vcs.calls().is_empty(), "{:?}", h.rig.vcs.calls());
    assert!(!h.rig.vcs.repo.load(Ordering::SeqCst));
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
