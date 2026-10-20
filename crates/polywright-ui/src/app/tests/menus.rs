//! The menus: the native menu bar kept in sync, the in-window strip and its
//! shortcuts, and what every command does.

use std::path::PathBuf;
use std::time::SystemTime;

use eframe::egui::{self, Key, Modifiers, OutputCommand, ViewportCommand};
use egui_kittest::kittest::Queryable;
use polywright_core::Event;
use polywright_core::launcher::{
    CardStatus, LauncherCommand, LauncherEvent, LauncherSubject, PickPurpose, ProjectCard,
    WindowRequest,
};
use polywright_core::workspace::WorkspaceManifest;
use polywright_testkit::tracing_guard;

use super::{LaunchConfig, Rig, Setup, config};
use crate::menu::{Menu, MenuAction, MenuItem, MenuState, menu_model};
use crate::tests::fixtures::{TODO_VIEW, view};
use crate::views::Page;

impl Rig {
    /// Every command the launcher was sent since the last call.
    fn launched(&self) -> Vec<LauncherCommand> {
        self.launched_by_screen()
    }

    /// Choose `action` from the fake native menu and draw a frame.
    fn choose(&mut self, action: MenuAction) {
        self.menu.try_lock().expect("menu").push(action);
        self.harness.step();
    }

    /// The URLs the last frame asked to open.
    fn urls_opened(&self) -> Vec<String> {
        self.harness
            .output()
            .platform_output
            .commands
            .iter()
            .filter_map(|command| match command {
                OutputCommand::OpenUrl(open) => Some(open.url.clone()),
                _ => None,
            })
            .collect()
    }

    /// Every viewport command of the next `frames` frames.
    fn commands_over(&mut self, frames: usize) -> Vec<ViewportCommand> {
        let mut all = Vec::new();
        for _ in 0..frames {
            self.harness.step();
            all.extend(self.viewport_commands());
        }
        all
    }

    /// The last menu bar sent to the fake native menu.
    fn last_synced(&self) -> Vec<Menu> {
        self.synced
            .try_lock()
            .expect("synced")
            .last()
            .cloned()
            .expect("the menu bar was synced")
    }
}

/// A loaded project window with a fake native menu bar.
fn native() -> Rig {
    Setup {
        native_menu: true,
        tofu: true,
        ..Setup::default()
    }
    .build()
    .loaded()
}

/// A start page with a fake native menu bar.
fn native_start() -> Rig {
    let mut rig = Setup {
        native_menu: true,
        config: LaunchConfig {
            project: None,
            ..config()
        },
        ..Setup::default()
    }
    .build();
    rig.harness.run();
    rig.launched();
    rig
}

fn card(name: &str) -> ProjectCard {
    ProjectCard {
        path: PathBuf::from(format!("/work/{name}")),
        name: name.to_string(),
        last_opened: SystemTime::UNIX_EPOCH,
        description: String::new(),
        kind: None,
        tools: Vec::new(),
        panels: 0,
        status: CardStatus::Ready,
    }
}

/// The labels of `menu`'s commands.
fn labels(menu: &Menu) -> Vec<String> {
    menu.items
        .iter()
        .filter_map(|item| match item {
            MenuItem::Action { label, .. } => Some(label.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_label_change_updates_the_native_bar_in_place_and_a_new_panel_rebuilds_it() {
    let _trace = tracing_guard();
    let mut rig = native();
    rig.harness.run();
    let rebuilds = *rig.rebuilds.try_lock().expect("rebuilds");
    assert!(rebuilds >= 1, "built on the first frame");
    rig.choose(MenuAction::ToggleDrawer);
    rig.harness.step();
    assert!(labels(&rig.last_synced()[1]).contains(&"Show Project Agent".to_string()));
    assert_eq!(
        *rig.rebuilds.try_lock().expect("rebuilds"),
        rebuilds,
        "changed in place"
    );
    rig.emit(Event::Workspace(WorkspaceManifest {
        views: vec![view("todos", "Todos", TODO_VIEW, true)],
    }));
    rig.harness.run();
    assert_eq!(
        *rig.rebuilds.try_lock().expect("rebuilds"),
        rebuilds + 1,
        "a new item is a new structure"
    );
}

#[test]
fn the_native_menu_bar_follows_the_window() {
    let _trace = tracing_guard();
    let mut rig = native();
    let first = rig.synced.try_lock().expect("synced").len();
    assert!(first >= 1, "synced on the first frame");
    rig.harness.run();
    assert_eq!(
        rig.synced.try_lock().expect("synced").len(),
        first,
        "not again while nothing changed"
    );
    assert!(labels(&rig.last_synced()[1]).contains(&"Hide Project Agent".to_string()));
    assert!(!rig.has_label("File"), "no strip beside a native menu bar");

    rig.choose(MenuAction::ToggleDrawer);
    rig.harness.step();
    assert!(labels(&rig.last_synced()[1]).contains(&"Show Project Agent".to_string()));

    assert!(
        rig.launcher
            .emit(LauncherEvent::Recents(vec![card("alpha")]))
    );
    rig.harness.run();
    let MenuItem::Submenu(recent) = &rig.last_synced()[0].items[2] else {
        panic!("Open Recent");
    };
    assert_eq!(labels(recent)[0], "alpha");

    rig.emit(Event::Workspace(WorkspaceManifest {
        views: vec![view("todo", "Todos", TODO_VIEW, true)],
    }));
    rig.harness.run();
    assert!(labels(&rig.last_synced()[1]).contains(&"Todos".to_string()));
    rig.choose(MenuAction::ShowPanel("todo".to_string()));
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::Panel("todo".to_string())
    );
}

#[test]
fn window_commands_go_to_the_viewport() {
    let _trace = tracing_guard();
    let mut rig = native();
    rig.choose(MenuAction::Zoom);
    assert!(
        rig.viewport_commands()
            .contains(&ViewportCommand::Maximized(true))
    );
    rig.choose(MenuAction::Minimize);
    assert!(
        rig.viewport_commands()
            .contains(&ViewportCommand::Minimized(true))
    );
    rig.choose(MenuAction::ToggleFullScreen);
    assert!(
        rig.viewport_commands()
            .contains(&ViewportCommand::Fullscreen(true))
    );
    rig.choose(MenuAction::Quit);
    assert!(rig.viewport_commands().contains(&ViewportCommand::Close));
}

#[test]
fn help_opens_the_bug_form_the_repository_and_the_release_notes() {
    let _trace = tracing_guard();
    let mut rig = native();
    rig.choose(MenuAction::ReportBug);
    assert!(
        rig.app().report_open(),
        "Report a Bug… opens Report a problem"
    );
    rig.harness.key_press(egui::Key::Escape);
    rig.harness.run();
    assert!(!rig.app().report_open());
    rig.choose(MenuAction::OpenGitHub);
    assert_eq!(rig.urls_opened(), [crate::menu::REPOSITORY_URL]);
    rig.choose(MenuAction::ReleaseNotes);
    assert_eq!(rig.urls_opened(), [crate::menu::RELEASE_NOTES_URL]);
    rig.choose(MenuAction::About);
    assert!(rig.app().about_open());
}

#[test]
fn reporting_a_bug_with_the_project_agent_starts_the_message() {
    let _trace = tracing_guard();
    let mut rig = native();
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.harness.run();
    rig.choose(MenuAction::ReportBugWithAgent);
    let ui_state = &rig.project_screen().ui_state;
    assert!(ui_state.drawer_open);
    assert_eq!(ui_state.drawer_tab, crate::views::DrawerTab::Chat);
    assert_eq!(
        ui_state.composer,
        crate::views::conversation::REPORT_BUG_PROMPT
    );
    // Nothing to start on the start page, and nothing breaks.
    let mut rig = native_start();
    rig.choose(MenuAction::ReportBugWithAgent);
    assert!(rig.urls_opened().is_empty());
}

#[test]
fn from_a_project_new_windows_and_other_projects_open_in_new_processes() {
    let _trace = tracing_guard();
    let mut rig = native();
    rig.launched();
    rig.choose(MenuAction::NewWindow);
    rig.choose(MenuAction::NewProject);
    rig.choose(MenuAction::OpenRecent(PathBuf::from("/work/alpha")));
    rig.choose(MenuAction::ClearRecents);
    rig.choose(MenuAction::OpenFolder);
    assert_eq!(
        rig.launched(),
        [
            LauncherCommand::OpenWindow(WindowRequest::Start),
            LauncherCommand::OpenWindow(WindowRequest::NewProject),
            LauncherCommand::OpenWindow(WindowRequest::Project(PathBuf::from("/work/alpha"))),
            LauncherCommand::ClearRecents,
            LauncherCommand::PickFolder(PickPurpose::OpenProject),
        ]
    );
    assert!(rig.launcher.emit(LauncherEvent::FolderPicked {
        purpose: PickPurpose::OpenProject,
        path: Some(PathBuf::from("/work/beta")),
    }));
    rig.harness.run();
    assert_eq!(
        rig.launched(),
        [LauncherCommand::OpenWindow(WindowRequest::Project(
            PathBuf::from("/work/beta")
        ))]
    );
    assert_eq!(rig.app().title(), "todo-web — PolyWright", "still this one");
}

#[test]
fn on_the_start_page_projects_open_in_this_window() {
    let _trace = tracing_guard();
    let mut rig = native_start();
    rig.choose(MenuAction::OpenRecent(PathBuf::from("/work/alpha")));
    assert_eq!(
        rig.launched(),
        [LauncherCommand::OpenProject(PathBuf::from("/work/alpha"))]
    );
    rig.choose(MenuAction::OpenFolder);
    rig.harness.run();
    assert_eq!(
        rig.launched(),
        [LauncherCommand::PickFolder(PickPurpose::OpenProject)]
    );
    for action in [
        MenuAction::ToggleDrawer,
        MenuAction::ToggleNav,
        MenuAction::ShowProjectStart,
        MenuAction::CloseProject,
    ] {
        rig.choose(action);
    }
    assert!(rig.has_label(crate::screens::start::TITLE), "nothing to do");
    rig.choose(MenuAction::NewProject);
    rig.harness.run();
    assert!(
        rig.has_label(crate::screens::start::new_project::NEXT),
        "the New project page"
    );
}

#[test]
fn a_stopped_launcher_is_only_logged() {
    let _trace = tracing_guard();
    let mut rig = native();
    let (_, endpoint) = polywright_core::launcher::launcher_channel(std::sync::Arc::new(|| {}));
    rig.launcher = endpoint;
    rig.choose(MenuAction::NewWindow);
    assert_eq!(rig.app().title(), "todo-web — PolyWright");
}

#[test]
fn hiding_the_panels_hides_the_nav() {
    let _trace = tracing_guard();
    let mut rig = native();
    assert!(rig.has_label("History"));
    rig.choose(MenuAction::ToggleNav);
    rig.harness.run();
    assert!(rig.project_screen().ui_state.nav_hidden);
    assert!(!rig.has_label("History"), "the nav is gone");
    rig.choose(MenuAction::ToggleNav);
    rig.harness.run();
    assert!(rig.has_label("History"));
}

#[test]
fn the_strip_shows_the_menus_in_the_window_and_runs_their_commands() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        tofu: true,
        ..Setup::default()
    }
    .build()
    .loaded();
    rig.launched();
    for title in ["File", "View", "Help"] {
        assert!(rig.has_label(title), "{title}");
    }
    rig.click("File");
    rig.harness.run();
    assert!(rig.has_label("New Project…"));
    rig.click("New Window");
    rig.harness.run();
    assert_eq!(
        rig.launched(),
        [LauncherCommand::OpenWindow(WindowRequest::Start)]
    );
    assert!(!rig.has_label("New Project…"), "the menu closed");

    rig.click("View");
    rig.harness.run();
    assert!(rig.has_label("Show Debug Window"));
    rig.click("Show Debug Window");
    rig.harness.run();
    assert!(rig.app().prefs.debug_window);
    rig.click("View");
    rig.harness.run();
    assert!(rig.has_label("Show Debug Window"), "now checked");
    rig.click("Show Debug Window");
    rig.harness.run();
    assert!(!rig.app().prefs.debug_window);

    assert!(
        rig.launcher
            .emit(LauncherEvent::Recents(vec![card("alpha")]))
    );
    rig.harness.run();
    rig.click("File");
    rig.harness.run();
    rig.harness.get_by_label("Open Recent").hover();
    rig.harness.run();
    rig.click("Open Recent");
    rig.harness.run();
    rig.click("alpha");
    rig.harness.run();
    assert_eq!(
        rig.launched(),
        [LauncherCommand::OpenWindow(WindowRequest::Project(
            PathBuf::from("/work/alpha")
        ))]
    );
}

#[test]
fn the_strip_handles_the_menus_shortcuts() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        tofu: true,
        ..Setup::default()
    }
    .build()
    .loaded();
    rig.harness
        .key_press_modifiers(Modifiers::COMMAND, Key::Num2);
    rig.harness.run();
    assert_eq!(rig.project_screen().ui_state.page, Page::History);
    assert!(rig.project_screen().ui_state.drawer_open);
    rig.harness.key_press_modifiers(Modifiers::COMMAND, Key::J);
    rig.harness.run();
    assert!(!rig.project_screen().ui_state.drawer_open);
    rig.harness
        .key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::W);
    assert!(
        !rig.commands_over(4).contains(&ViewportCommand::Close),
        "Ctrl+Shift+W closes the project, not the window"
    );
    rig.harness.run();
    assert!(rig.has_label(crate::screens::start::TITLE));

    let mut rig = Rig::new().loaded();
    rig.harness.key_down(Key::F11);
    rig.harness.step();
    assert!(
        rig.viewport_commands()
            .contains(&ViewportCommand::Fullscreen(true))
    );
    let mut rig = Rig::new().loaded();
    // One event, so the step draws one frame and its output is the one
    // that handled the key.
    rig.harness.event(egui::Event::Key {
        key: Key::W,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    });
    rig.harness.step();
    assert!(rig.viewport_commands().contains(&ViewportCommand::Close));
}

#[test]
fn on_macos_without_a_native_bar_there_is_no_strip_but_the_shortcuts_work() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        os: egui::os::OperatingSystem::Mac,
        ..Setup::default()
    }
    .build()
    .loaded();
    assert!(!rig.has_label("File"));
    rig.harness
        .key_press_modifiers(Modifiers::COMMAND | Modifiers::MAC_CMD, Key::Comma);
    rig.harness.run();
    assert!(rig.app().settings_section().is_some());
}

#[test]
fn the_strip_leaves_out_what_only_a_native_menu_bar_can_do() {
    let _trace = tracing_guard();
    let menus = menu_model(&MenuState {
        mac: true,
        ..MenuState::default()
    });
    let mut harness = crate::tests::themed(
        |ui, menus: &mut Vec<Menu>| {
            crate::menu::strip::show(ui, menus);
        },
        menus,
    );
    harness.get_by_label("PolyWright").click();
    harness.run();
    assert!(harness.query_by_label("Quit PolyWright").is_some());
    assert!(
        harness.query_by_label("Hide").is_none(),
        "the platform's own"
    );
}

#[test]
fn the_projects_folder_is_picked_saved_and_refused_through_the_launcher() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.launched();
    rig.harness
        .state_mut()
        .open_settings(Some(crate::screens::settings::SettingsSection::General));
    rig.harness.run();
    assert!(rig.has_label("Finding your projects folder…"));
    assert!(rig.launcher.emit(LauncherEvent::Defaults {
        projects_folder: PathBuf::from("/Users/sam/Projects"),
    }));
    rig.harness.run();
    assert!(rig.has_label("/Users/sam/Projects"));
    rig.reveal_and_click("Change the projects folder");
    assert_eq!(
        rig.launched(),
        [LauncherCommand::PickFolder(PickPurpose::ProjectsFolder)]
    );
    assert!(rig.launcher.emit(LauncherEvent::FolderPicked {
        purpose: PickPurpose::ProjectsFolder,
        path: None,
    }));
    rig.harness.run();
    assert!(rig.launched().is_empty(), "cancelled");
    rig.reveal_and_click("Change the projects folder");
    rig.launched();
    assert!(rig.launcher.emit(LauncherEvent::FolderPicked {
        purpose: PickPurpose::ProjectsFolder,
        path: Some(PathBuf::from("/Volumes/work")),
    }));
    rig.harness.run();
    assert_eq!(
        rig.launched(),
        [LauncherCommand::SetProjectsFolder(PathBuf::from(
            "/Volumes/work"
        ))]
    );
    assert!(rig.has_label("Saving…"));
    assert!(rig.launcher.emit(LauncherEvent::Defaults {
        projects_folder: PathBuf::from("/Volumes/work"),
    }));
    rig.harness.run();
    assert!(rig.has_label("Saved"));
    assert!(rig.has_label("/Volumes/work"));

    rig.reveal_and_click("Change the projects folder");
    assert!(rig.launcher.emit(LauncherEvent::Refused {
        about: LauncherSubject::Picker,
        message: "The folder picker could not open.".to_string(),
    }));
    rig.harness.run();
    assert!(rig.has_label("The folder picker could not open."));
    assert!(rig.launcher.emit(LauncherEvent::Refused {
        about: LauncherSubject::Settings,
        message: "Could not save your settings.".to_string(),
    }));
    rig.harness.run();
    assert!(rig.has_label("Could not save your settings."));
    assert!(rig.launcher.emit(LauncherEvent::Refused {
        about: LauncherSubject::Picker,
        message: "Not ours.".to_string(),
    }));
    rig.harness.run();
    assert!(!rig.has_label("Not ours."), "only while picking for it");
}
