//! The start page, and the New project page that starts the Project
//! Creator.

use std::path::PathBuf;

use eframe::egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use polywright_core::launcher::{CardStatus, LauncherEvent, LauncherSubject, ProjectCard};

use super::{Launch, Scene};
use crate::fixtures::ago;
use crate::stage::Stage;

/// The start page's scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("start", Launch::Start, start),
        Scene::app("start-first-run", Launch::Start, first_run),
        Scene::app("start-loading", Launch::Start, loading),
        Scene::app("start-missing", Launch::Start, missing),
        Scene::app("start-menu", Launch::Start, menu),
        Scene::app("start-refused", Launch::Start, refused),
        Scene::app("new-project", Launch::Start, new_project),
        Scene::app("new-project-filled", Launch::Start, filled),
        Scene::app("new-project-error", Launch::Start, error),
    ]
}

/// A recent project: `name` in `path`, last opened `minutes_ago`.
fn card(name: &str, path: &str, minutes_ago: u64, status: CardStatus) -> ProjectCard {
    ProjectCard {
        path: PathBuf::from(path),
        name: name.to_string(),
        last_opened: ago(minutes_ago),
        description: String::new(),
        kind: None,
        tools: Vec::new(),
        panels: 0,
        status,
    }
}

/// `card` described: what it is, its kind, its stack and its panels.
fn about(
    card: ProjectCard,
    description: &str,
    kind: &str,
    tools: &[&str],
    panels: usize,
) -> ProjectCard {
    ProjectCard {
        description: description.to_string(),
        kind: Some(kind.to_string()),
        tools: stack.iter().map(|part| part.to_string()).collect(),
        panels,
        ..card
    }
}

/// A believable list of recent projects, in every state.
fn recents() -> Vec<ProjectCard> {
    vec![
        about(
            card(
                "Northstar",
                "/Users/sam/Projects/northstar",
                12,
                CardStatus::Ready,
            ),
            "A local-first planning app for small product teams, with a roadmap they can edit \
             offline and share with a link.",
            "desktop app",
            &["Tauri", "TypeScript"],
            6,
        ),
        ProjectCard {
            kind: Some("web app".to_string()),
            ..card(
                "Lumen Planner",
                "/Users/sam/Projects/lumen",
                60 * 26,
                CardStatus::NotSetUp,
            )
        },
        about(
            card(
                "Glowfall",
                "/Users/sam/Games/glowfall",
                60 * 24 * 4,
                CardStatus::Missing,
            ),
            "A cozy exploration game about lighting up a frozen valley, one lantern at a time.",
            "native game · C++",
            &["C++", "Vulkan"],
            4,
        ),
        about(
            card(
                "Atlas CLI",
                "/Users/sam/Projects/atlas",
                60 * 24 * 21,
                CardStatus::Unreadable("Its configuration couldn’t be read.".to_string()),
            ),
            "Command-line tools for the Atlas data platform.",
            "cli",
            &["Rust"],
            1,
        ),
        about(
            card("Harbor", "/Users/sam/Work/harbor", 2, CardStatus::Ready),
            "Booking and billing for a network of small marinas.",
            "web app",
            &["Next.js", "Postgres"],
            3,
        ),
        about(
            card(
                "Quill",
                "/Users/sam/Projects/quill",
                60 * 50,
                CardStatus::Ready,
            ),
            "A distraction-free writing app with Markdown, focus mode and gentle version history.",
            "mobile app",
            &["Swift", "SwiftUI"],
            5,
        ),
    ]
}

/// Answer the start page's first request.
fn answer(stage: &mut Stage, cards: Vec<ProjectCard>) {
    stage.launcher.emit(LauncherEvent::Recents(cards));
    stage.launcher.emit(LauncherEvent::Defaults {
        projects_folder: PathBuf::from("/Users/sam/Projects"),
    });
    stage.settle();
}

/// Type `text` into the field named `name`.
fn type_into(stage: &mut Stage, name: &str, text: &str) {
    let field = stage.harness.query_all_by_label(name).find(|node| {
        matches!(
            node.accesskit_node().role(),
            Role::TextInput | Role::MultilineTextInput
        )
    });
    match field {
        Some(field) => {
            field.focus();
            field.type_text(text);
        }
        None => eprintln!("    (no field named {name:?})"),
    }
    stage.settle();
}

fn start(stage: &mut Stage) {
    answer(stage, recents());
}

fn first_run(stage: &mut Stage) {
    answer(stage, Vec::new());
}

fn loading(stage: &mut Stage) {
    stage.settle();
}

fn missing(stage: &mut Stage) {
    let mut cards = recents();
    cards.rotate_left(2);
    answer(stage, cards);
    stage.click("Open Glowfall");
}

fn menu(stage: &mut Stage) {
    answer(stage, recents());
    stage.click("Northstar actions");
}

fn refused(stage: &mut Stage) {
    answer(stage, recents());
    stage.launcher.emit(LauncherEvent::Refused {
        about: LauncherSubject::Reveal,
        message: "Couldn’t show “Glowfall” — the folder no longer exists.".to_string(),
    });
    stage.settle();
}

fn new_project(stage: &mut Stage) {
    answer(stage, recents());
    stage.click("New project");
}

fn filled(stage: &mut Stage) {
    new_project(stage);
    type_into(stage, "Project name", "Northstar Planner");
    type_into(
        stage,
        "Project brief",
        "A local-first planning app for small product teams. Roadmaps everyone can edit \
         offline, shared with a link, with a keyboard-first quick add.",
    );
}

fn error(stage: &mut Stage) {
    new_project(stage);
    type_into(stage, "Project name", "Northstar");
    stage.click("Continue");
    stage.launcher.emit(LauncherEvent::Refused {
        about: LauncherSubject::NotEmpty(PathBuf::from("/Users/sam/Projects/northstar")),
        message: "“northstar” already exists and isn't empty. Choose another name, or open that \
                  folder instead."
            .to_string(),
    });
    stage.settle();
}
