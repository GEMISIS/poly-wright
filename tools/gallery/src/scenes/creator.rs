//! The Project Creator's flows: a new project, and setting up an existing
//! folder.

use polywright_core::Event;
use polywright_core::conversation::Role;

use super::common::{self, Startup};
use super::{Launch, Scene};
use crate::fixtures::{self, text};
use crate::stage::Stage;

/// The creator's scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("creator", Launch::Creator, creator),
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
        creator: true,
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
