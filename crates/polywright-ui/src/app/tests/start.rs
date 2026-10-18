//! The start page, wired to the fake launcher: recents, opening a folder,
//! creating a project, refusals, and the switch to the project screen.

use eframe::egui;
use std::path::PathBuf;
use std::time::SystemTime;

use egui_kittest::kittest::NodeT;
use polywright_core::launcher::{
    CardStatus, LauncherCommand, LauncherEvent, LauncherSubject, PickPurpose, ProjectCard,
};
use polywright_testkit::tracing_guard;

use super::{LaunchConfig, Rig, Setup, config, project};
use crate::screens::start::{LOADING, NO_RECENTS, StartScreen, TITLE, card_status};
use crate::theme::Tone;

/// A window on the start page.
fn start(new_project: bool) -> Rig {
    let mut rig = Setup {
        config: LaunchConfig {
            project: None,
            creator: new_project,
            ..config()
        },
        ..Setup::default()
    }
    .build();
    rig.harness.run();
    rig
}

impl Rig {
    /// Every command the launcher was sent since the last call.
    fn launcher_commands(&self) -> Vec<LauncherCommand> {
        let mut commands = Vec::new();
        while let Some(command) = self.launcher.try_recv() {
            commands.push(command);
        }
        commands
    }

    fn answer_launcher(&mut self, event: LauncherEvent) {
        assert!(self.launcher.emit(event));
        self.harness.run();
    }
}

fn card(name: &str, status: CardStatus) -> ProjectCard {
    ProjectCard {
        path: PathBuf::from(format!("/work/{name}")),
        name: name.to_string(),
        last_opened: SystemTime::UNIX_EPOCH,
        description: String::new(),
        kind: Some("web app".to_string()),
        stack: Vec::new(),
        panels: 2,
        status,
    }
}

#[test]
fn the_start_page_asks_for_recents_and_lists_them() {
    let _trace = tracing_guard();
    let mut rig = start(false);
    assert_eq!(rig.launcher_commands(), [LauncherCommand::LoadRecents]);
    assert!(rig.has_label(TITLE));
    assert!(rig.has_label(LOADING));
    rig.answer_launcher(LauncherEvent::Recents(Vec::new()));
    assert!(rig.has_label(NO_RECENTS));
    rig.answer_launcher(LauncherEvent::Recents(vec![
        card("alpha", CardStatus::Ready),
        card("beta", CardStatus::NotSetUp),
        card("gamma", CardStatus::Missing),
        ProjectCard {
            kind: None,
            ..card(
                "delta",
                CardStatus::Unreadable("Couldn't read it.".to_string()),
            )
        },
    ]));
    assert!(rig.has_label("ready"));
    assert!(rig.has_label("not set up yet"));
    assert!(rig.has_label("folder missing"));
    assert!(rig.has_label("Couldn't read it."));
    rig.reveal_and_click("Open beta");
    assert_eq!(
        rig.launcher_commands(),
        [LauncherCommand::OpenProject(PathBuf::from("/work/beta"))]
    );
}

#[test]
fn an_opened_project_replaces_the_start_page() {
    let _trace = tracing_guard();
    let mut rig = start(false);
    rig.answer_launcher(LauncherEvent::ProjectOpened {
        project: project(),
        new: false,
    });
    assert_eq!(*rig.opened.lock().expect("opened"), [project()]);
    assert_eq!(rig.app().title(), "todo-web — PolyWright");
    // The launcher keeps talking, but a project window has nothing to show.
    rig.answer_launcher(LauncherEvent::Recents(Vec::new()));
    assert!(!rig.has_label(TITLE));
}

#[test]
fn a_new_project_opens_on_the_creator() {
    let _trace = tracing_guard();
    let mut rig = start(false);
    rig.answer_launcher(LauncherEvent::ProjectOpened {
        project: project(),
        new: true,
    });
    assert!(rig.has_label("Create a project with an agent"));
}

#[test]
fn open_a_folder_picks_one_then_opens_it() {
    let _trace = tracing_guard();
    let mut rig = start(false);
    rig.launcher_commands();
    rig.click("Open a folder");
    assert_eq!(
        rig.launcher_commands(),
        [LauncherCommand::PickFolder(PickPurpose::OpenProject)]
    );
    rig.answer_launcher(LauncherEvent::FolderPicked {
        purpose: PickPurpose::OpenProject,
        path: None,
    });
    assert!(rig.launcher_commands().is_empty(), "cancelled");
    rig.answer_launcher(LauncherEvent::FolderPicked {
        purpose: PickPurpose::ProjectsFolder,
        path: Some(PathBuf::from("/work")),
    });
    assert!(rig.launcher_commands().is_empty(), "not for opening");
    rig.answer_launcher(LauncherEvent::FolderPicked {
        purpose: PickPurpose::OpenProject,
        path: Some(PathBuf::from("/work/todo-web")),
    });
    assert_eq!(
        rig.launcher_commands(),
        [LauncherCommand::OpenProject(PathBuf::from(
            "/work/todo-web"
        ))]
    );
    rig.answer_launcher(LauncherEvent::Refused {
        about: LauncherSubject::Open(PathBuf::from("/work/todo-web")),
        message: "That folder is gone.".to_string(),
    });
    assert!(rig.has_label("That folder is gone."));
}

#[test]
fn new_project_names_the_project_and_creates_it_in_the_projects_folder() {
    let _trace = tracing_guard();
    let mut rig = start(false);
    rig.launcher_commands();
    rig.click("New project");
    assert!(rig.has_label("Finding your projects folder…"));
    rig.answer_launcher(LauncherEvent::Defaults {
        projects_folder: PathBuf::from("/Users/sam/Projects"),
    });
    assert!(rig.has_label("In /Users/sam/Projects"));
    assert!(
        rig.control("Create project").accesskit_node().is_disabled(),
        "no name"
    );
    rig.type_into(
        egui::accesskit::Role::TextInput,
        "Project name",
        " Northstar ",
    );
    rig.click("Create project");
    assert_eq!(
        rig.launcher_commands(),
        [LauncherCommand::CreateProject {
            parent: PathBuf::from("/Users/sam/Projects"),
            name: "Northstar".to_string(),
        }]
    );
    rig.answer_launcher(LauncherEvent::Refused {
        about: LauncherSubject::Create,
        message: "A folder called Northstar is already there.".to_string(),
    });
    assert!(rig.has_label("A folder called Northstar is already there."));
    rig.click("Cancel");
    assert!(!rig.has_label("Project name"));
}

#[test]
fn the_new_project_form_can_open_at_launch() {
    let _trace = tracing_guard();
    let rig = start(true);
    assert!(rig.has_label("Name your project"));
}

#[test]
fn closing_a_project_asks_for_recents_again() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.launcher_commands();
    rig.click("Back to projects");
    rig.harness.run();
    assert_eq!(rig.launcher_commands(), [LauncherCommand::LoadRecents]);
}

#[test]
fn a_stopped_launcher_is_only_logged() {
    let _trace = tracing_guard();
    let mut rig = start(false);
    let (_, endpoint) = polywright_core::launcher::launcher_channel(std::sync::Arc::new(|| {}));
    rig.launcher = endpoint;
    rig.click("Open a folder");
    assert!(rig.has_label(TITLE));
}

#[test]
fn recent_projects_read_their_status() {
    assert_eq!(card_status(&CardStatus::Ready), ("ready", Tone::Success));
    assert_eq!(
        card_status(&CardStatus::NotSetUp),
        ("not set up yet", Tone::Warning)
    );
    assert_eq!(
        card_status(&CardStatus::Missing),
        ("folder missing", Tone::Danger)
    );
    let screen = StartScreen::new(true);
    assert_eq!(screen.new_name.as_deref(), Some(""));
    assert_eq!(screen.outbox, [LauncherCommand::LoadRecents]);
}
