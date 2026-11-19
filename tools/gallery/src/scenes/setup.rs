//! Setting a project up in the background (round 5): the progress rows as
//! each way of watching agents words them, Recent while a project is set up
//! behind the start page, the toast that says so, the Project Creator's
//! version control question with its evidence, and Settings >
//! Notifications.

use std::path::PathBuf;

use eframe::egui::ViewportId;
use polywright_core::conversation::{
    ConversationKind, CreatorMode, MessageContent, Question, QuestionOption, Role,
};
use polywright_core::decision::{DecisionCategory, Door, Impact};
use polywright_core::launcher::{CardStatus, LauncherEvent, ProjectCard};
use polywright_core::progress::Doing;
use polywright_core::worker::{CreationProgress, CreationStep, StepState};
use polywright_core::{Event, QuestionId, TaskStatus};
use polywright_ui::SettingsSection;

use super::{Launch, Scene};
use crate::fixtures::{self, ago, message, text};
use crate::stage::{ROOT, Stage};

/// The scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app_with(
            "creation-progress-results",
            Launch::Creator,
            "(agents: Results)",
            progress,
        ),
        Scene::app_with(
            "creation-progress-progress",
            Launch::Creator,
            "(agents: Progress)",
            progress,
        ),
        Scene::app_with(
            "creation-progress-everything",
            Launch::Creator,
            "(agents: Everything)",
            progress,
        ),
        Scene::app("recent-setting-up", Launch::Creator, recent),
        Scene::app("toast-setup-continues", Launch::Creator, toast),
        Scene::app("planning-vcs-question", Launch::Creator, vcs_question),
        Scene::app("settings-notifications", Launch::Start, notifications),
    ]
}

/// The brief and the Project Creator's first reply.
fn interview(stage: &mut Stage) {
    stage.drain_commands();
    stage.emit(Event::Setup(fixtures::fresh_report()));
    stage.emit(Event::ConversationOpened {
        conversation: fixtures::conv(),
        messages: vec![
            text(
                Role::User,
                "A local-first planning app for small product teams. Roadmaps everyone can edit \
                 offline, shared with a link.",
                4,
            ),
            text(
                Role::Agent,
                "A planning app that works offline is a clear start. I looked at how you work \
                 before asking anything.",
                3,
            ),
        ],
        kind: ConversationKind::Creator(CreatorMode::NewProject),
    });
    stage.settle();
}

/// Setting Northstar up: its configuration saved, the scaffolder building
/// and writing a file, the panels to come.
fn setting_up(stage: &mut Stage) {
    interview(stage);
    let scaffolder = fixtures::task(
        "t_scaffold",
        "Set up Northstar",
        "scaffolder",
        TaskStatus::Running {
            stage: Some("build".to_string()),
        },
        2,
    );
    stage.emit(Event::TaskUpdated(Box::new(scaffolder)));
    for (step, state) in [
        (CreationStep::SaveConfig, StepState::Done),
        (CreationStep::Scaffold, StepState::Running),
        (CreationStep::Panels, StepState::Pending),
    ] {
        stage.emit(Event::CreationProgress(CreationProgress {
            step,
            state,
            detail: None,
            retries: Vec::new(),
        }));
    }
    stage.emit(Event::CreationDoing {
        step: CreationStep::Scaffold,
        doing: Doing {
            stage: Some("build".to_string()),
            tool: Some("write_file".to_string()),
        },
    });
    stage.settle();
}

/// The progress rows, worded as the scene's preferences say.
fn progress(stage: &mut Stage) {
    setting_up(stage);
}

/// Recent projects, Northstar among them.
fn recents() -> Vec<ProjectCard> {
    let card = |name: &str, path: &str, minutes: u64, kind: &str, tools: &[&str]| ProjectCard {
        path: PathBuf::from(path),
        name: name.to_string(),
        last_opened: ago(minutes),
        description: format!("{name}, as its team keeps it."),
        kind: Some(kind.to_string()),
        tools: tools.iter().map(|part| part.to_string()).collect(),
        panels: 4,
        status: CardStatus::Ready,
    };
    vec![
        ProjectCard {
            description: "A local-first planning app for small product teams.".to_string(),
            panels: 0,
            ..card(
                "Northstar",
                ROOT,
                1,
                "desktop app",
                &["Tauri", "TypeScript"],
            )
        },
        card(
            "Lumen Planner",
            "/Users/sam/Projects/lumen",
            60 * 26,
            "web app",
            &["SvelteKit"],
        ),
        card(
            "Atlas CLI",
            "/Users/sam/Projects/atlas",
            60 * 24 * 3,
            "command-line tool",
            &["Rust"],
        ),
    ]
}

/// Back to the start page while Northstar is set up.
fn leave(stage: &mut Stage) {
    setting_up(stage);
    stage.click("Back to projects");
    stage.launcher_says(LauncherEvent::Recents(recents()));
}

/// Recent while Northstar is set up behind it, once the toast has gone.
fn recent(stage: &mut Stage) {
    leave(stage);
    stage.harness.run_steps(400);
}

/// The toast that says setting up goes on. Its time runs only while the
/// window is in front, so the scene holds it in the background to keep it
/// on screen through the render's frames.
fn toast(stage: &mut Stage) {
    stage
        .harness
        .input_mut()
        .viewports
        .entry(ViewportId::ROOT)
        .or_default()
        .focused = Some(false);
    leave(stage);
}

/// The Project Creator's question about version control: asked because the
/// evidence says this project needs it, with the evidence beside it.
fn vcs_question(stage: &mut Stage) {
    interview(stage);
    let found = [
        "This folder isn’t in a repository, and neither are the folders around it.",
        "5 of your 6 other projects use git.",
        "Git knows who you are: a global name or email is set.",
        "git is installed.",
    ];
    let found: Vec<String> = found.iter().map(|line| format!("- {line}")).collect();
    let question = Question {
        id: QuestionId("q_git".to_string()),
        prompt: format!(
            "Make this folder a git repository?\n\nYour other projects use git, and this one is \
             code.\n\nWhat PolyWright found:\n{}\n\nThis records everything in the folder now \
             as the first commit. PolyWright can't undo it for you.",
            found.join("\n")
        ),
        options: vec![
            QuestionOption {
                label: "Use git".to_string(),
                description: "Make this folder a git repository now.".to_string(),
            },
            QuestionOption {
                label: "Not now".to_string(),
                description: "Go on without version control; you can set it up yourself any \
                              time."
                    .to_string(),
            },
        ],
        recommended: Some(0),
        allow_free_text: false,
        long_answer: false,
        door: Door::OneWay,
        category: DecisionCategory::Environment,
        impact: Impact::High,
    };
    stage.emit(Event::MessageAdded {
        conversation: fixtures::conv(),
        message: message(Role::Agent, MessageContent::Question(question), 1),
    });
    stage.settle();
}

/// Settings > Notifications, from the start page.
fn notifications(stage: &mut Stage) {
    stage.settle();
    stage
        .harness
        .state_mut()
        .open_settings(Some(SettingsSection::Notifications));
    stage.settle();
}
