//! The start page.

use std::path::PathBuf;
use std::time::SystemTime;

use polywright_core::launcher::{CardStatus, LauncherEvent, ProjectCard};

use super::{Launch, Scene};
use crate::stage::Stage;

/// The start page's scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("start", Launch::Start, start),
        Scene::app("start-empty", Launch::Start, empty),
        Scene::app("start-loading", Launch::Start, loading),
        Scene::app("start-new", Launch::Start, new_project),
    ]
}

fn card(name: &str, path: &str, kind: Option<&str>, status: CardStatus) -> ProjectCard {
    ProjectCard {
        path: PathBuf::from(path),
        name: name.to_string(),
        last_opened: SystemTime::now(),
        description: String::new(),
        kind: kind.map(str::to_string),
        stack: Vec::new(),
        panels: 3,
        status,
    }
}

/// Answer the start page's first request.
fn answer(stage: &mut Stage, cards: Vec<ProjectCard>) {
    stage.launcher.emit(LauncherEvent::Recents(cards));
    stage.launcher.emit(LauncherEvent::Defaults {
        projects_folder: PathBuf::from("/Users/sam/Projects"),
    });
    stage.settle();
}

fn start(stage: &mut Stage) {
    answer(
        stage,
        vec![
            card(
                "Northstar",
                "/Users/sam/Projects/northstar",
                Some("desktop app"),
                CardStatus::Ready,
            ),
            card(
                "Lumen Planner",
                "/Users/sam/Projects/lumen",
                Some("web app"),
                CardStatus::NotSetUp,
            ),
            card(
                "Glowfall",
                "/Users/sam/Games/glowfall",
                Some("native game · C++"),
                CardStatus::Missing,
            ),
        ],
    );
}

fn empty(stage: &mut Stage) {
    answer(stage, Vec::new());
}

fn loading(stage: &mut Stage) {
    stage.settle();
}

fn new_project(stage: &mut Stage) {
    answer(stage, Vec::new());
    stage.click("New project");
}
