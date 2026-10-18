//! The Project Agent drawer: the conversation, its empty and setup states,
//! a streaming turn, and the Tasks tab.

use polywright_core::conversation::{MessageContent, Role};
use polywright_core::{DecisionId, Event, TaskId, TaskStatus, TurnId};

use super::common::{self, Startup};
use super::{Launch, Scene};
use crate::fixtures::{self, text};
use crate::stage::Stage;

/// The drawer's scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("drawer-chat", Launch::Project, chat),
        Scene::app("drawer-empty", Launch::Project, empty),
        Scene::app("drawer-setup", Launch::Project, setup),
        Scene::app("drawer-thinking", Launch::Project, thinking),
        Scene::app("drawer-tasks", Launch::Project, tasks),
    ]
}

/// A conversation with messages, a question, an assumption and a running
/// task.
pub fn conversation() -> Startup {
    let messages = vec![
        text(
            Role::User,
            "Add a keyboard-first quick-add bar to the roadmap.",
            12,
        ),
        text(
            Role::Agent,
            "Good idea. I read `src/roadmap/` and the store. Before I hand this to a \
             specialist, one decision matters:",
            11,
        ),
        fixtures::message(
            Role::Agent,
            MessageContent::Question(fixtures::stack_question()),
            11,
        ),
        fixtures::message(
            Role::Agent,
            MessageContent::Assumption {
                decision: DecisionId("d3".to_string()),
                text: "Quarters are named Q1–Q4.".to_string(),
            },
            10,
        ),
        fixtures::message(
            Role::System,
            MessageContent::TaskStarted {
                task: TaskId("t1".to_string()),
                specialist: "coder".to_string(),
                title: "Add the quick-add bar".to_string(),
            },
            9,
        ),
    ];
    let tasks = vec![fixtures::task(
        "t1",
        "Add the quick-add bar",
        "coder",
        TaskStatus::Running {
            stage: Some("Writing QuickAdd.tsx".to_string()),
        },
        9,
    )];
    Startup {
        messages,
        tasks,
        decisions: fixtures::decisions(),
        workspace: fixtures::workspace(),
        ..Startup::default()
    }
}

fn chat(stage: &mut Stage) {
    common::answer(stage, conversation());
}

fn empty(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
}

fn setup(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            report: fixtures::missing_report(),
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
}

fn thinking(stage: &mut Stage) {
    common::answer(stage, conversation());
    let turn = TurnId("turn_1".to_string());
    stage.emit(Event::TurnStarted {
        conversation: fixtures::conv(),
        turn: turn.clone(),
    });
    stage.emit(Event::ThinkingDelta {
        conversation: fixtures::conv(),
        turn: turn.clone(),
        text: "Checking how the store batches writes before proposing a sync model.".to_string(),
    });
    stage.emit(Event::ReplyDelta {
        conversation: fixtures::conv(),
        turn,
        text: "Here's what I found in `store.ts`: writes are batched per tick, so".to_string(),
    });
    stage.settle();
}

fn tasks(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            tasks: vec![
                fixtures::finished_task("t1", "Add the quick-add bar", 30),
                fixtures::task(
                    "t2",
                    "Write sync conflict tests",
                    "tester",
                    TaskStatus::Running { stage: None },
                    5,
                ),
            ],
            ..conversation()
        },
    );
    stage.click("Tasks 2");
}
