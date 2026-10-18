//! The project window: its pages and the conversation.

use polywright_core::DecisionId;
use polywright_core::conversation::{MessageContent, Role};
use polywright_core::{Event, TaskId, TaskStatus};

use super::common::{self, Startup};
use super::{Launch, Scene};
use crate::fixtures::{self, text};
use crate::stage::Stage;

/// The project window's scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene {
            name: "conversation-setup",
            launch: Launch::Project,
            run: conversation_setup,
        },
        Scene {
            name: "conversation",
            launch: Launch::Project,
            run: conversation,
        },
        Scene {
            name: "overview",
            launch: Launch::Project,
            run: overview,
        },
        Scene {
            name: "changes",
            launch: Launch::Project,
            run: changes,
        },
        Scene {
            name: "decisions",
            launch: Launch::Project,
            run: decisions,
        },
        Scene {
            name: "settings",
            launch: Launch::Project,
            run: settings,
        },
        Scene {
            name: "generated",
            launch: Launch::Project,
            run: generated,
        },
    ]
}

/// A new conversation in a project whose setup is missing.
fn conversation_setup(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            report: fixtures::missing_report(),
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
}

/// A conversation with messages, a question and a running task.
pub fn conversation_startup() -> Startup {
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

fn conversation(stage: &mut Stage) {
    common::answer(stage, conversation_startup());
}

fn overview(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    stage.click("Overview");
}

fn changes(stage: &mut Stage) {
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
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    stage.click("Changes");
    stage.click("Add the quick-add bar");
    stage.emit(Event::Diff {
        task: TaskId("t1".to_string()),
        diff: Ok(fixtures::DIFF.to_string()),
    });
    stage.settle();
}

fn decisions(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            decisions: fixtures::decisions(),
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    stage.click("Decisions");
}

fn settings(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    stage.click("Settings");
}

fn generated(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    stage.click("Roadmap");
}
