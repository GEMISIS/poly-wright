//! The Project Creator's flows: a new project, and setting up an existing
//! folder.

use polywright_core::Event;
use polywright_core::conversation::{ConversationKind, CreatorMode, Role};
use polywright_core::worker::{CreationProgress, CreationStep, StepState};

use super::common::{self, Startup};
use super::{Launch, Scene};
use crate::fixtures::{self, text};
use crate::stage::Stage;

/// The creator's scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("creator", Launch::Creator, creator),
        Scene::app("creator-generating", Launch::Creator, generating),
        Scene::app("creator-finished", Launch::Creator, generated),
        Scene::app("setting-up", Launch::Project, setting_up),
    ]
}

fn creator(stage: &mut Stage) {
    stage.drain_commands();
    stage.emit(Event::Setup(fixtures::fresh_report()));
    stage.emit(Event::ConversationOpened {
        conversation: fixtures::conv(),
        messages: vec![
            text(
                Role::User,
                "A local-first planning app for small product teams.",
                3,
            ),
            text(
                Role::Agent,
                "Great — a few questions so the workspace fits. Who plans in it: one team, or \
                 several teams sharing a roadmap?",
                2,
            ),
        ],
        kind: ConversationKind::Creator(CreatorMode::NewProject),
    });
    stage.settle();
}

fn generating(stage: &mut Stage) {
    creator(stage);
    for (step, state, detail) in [
        (CreationStep::SaveConfig, StepState::Done, None),
        (CreationStep::VersionControl, StepState::Done, None),
        (
            CreationStep::Scaffold,
            StepState::Running,
            Some("Installing packages"),
        ),
        (CreationStep::Panels, StepState::Pending, None),
    ] {
        stage.emit(Event::CreationProgress(CreationProgress {
            step,
            state,
            detail: detail.map(str::to_string),
        }));
    }
    stage.settle();
}

fn generated(stage: &mut Stage) {
    generating(stage);
    for (step, state, detail) in [
        (CreationStep::Scaffold, StepState::Done, None),
        (
            CreationStep::Panels,
            StepState::Failed("The Project Agent timed out.".to_string()),
            None,
        ),
    ] {
        stage.emit(Event::CreationProgress(CreationProgress {
            step,
            state,
            detail,
        }));
    }
    stage.emit(Event::CreationFinished {
        conversation: fixtures::conv(),
    });
    stage.settle();
}

fn setting_up(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            report: fixtures::fresh_report(),
            ..Startup::default()
        },
    );
}
