//! The start page, wired to the fake launcher: recents and their cards,
//! opening a folder, the New project page, keyboard and menu commands,
//! refusals, and the switch to the project screen.

use eframe::egui;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use egui::accesskit::Role;
use egui::{Key, Modifiers};
use egui_kittest::kittest::{NodeT, Queryable};
use polywright_core::launcher::{
    CardStatus, LauncherCommand, LauncherEvent, LauncherSubject, PickPurpose, ProjectCard,
    WindowRequest,
};
use polywright_core::manifest::ProjectManifest;
use polywright_core::{Command, Event};
use polywright_testkit::tracing_guard;

use super::{LaunchConfig, MenuAction, Rig, Setup, config, project, startup_commands};
use crate::screens::Screen;
use crate::screens::start::new_project::{FINDING, NEW_NOTE, NEW_TITLE, NEXT};
use crate::screens::start::{LOADING, NO_RECENTS, StartPage, StartScreen, TITLE};
use crate::tests::fixtures::ready_report;
use crate::views::conversation::start::WELCOME_TITLE;

/// A window on the start page, `new_project` asking for the New project
/// page, in a window `width` wide.
fn start_at(new_project: bool, width: f32) -> Rig {
    let mut rig = Setup {
        config: LaunchConfig {
            project: None,
            creator: new_project,
            ..config()
        },
        size: egui::vec2(width, 800.0),
        native_menu: true,
        ..Setup::default()
    }
    .build();
    rig.harness.run();
    rig
}

/// A window on the start page.
fn start(new_project: bool) -> Rig {
    start_at(new_project, 1280.0)
}

impl Rig {
    /// Every command the launcher was sent since the last call.
    fn launcher_commands(&self) -> Vec<LauncherCommand> {
        self.launched_by_screen()
    }

    fn answer_launcher(&mut self, event: LauncherEvent) {
        assert!(self.launcher.emit(event));
        self.harness.run();
    }

    /// The start screen.
    fn start_screen(&self) -> &StartScreen {
        match &self.app().screen {
            Screen::Start(start) => start,
            Screen::Project(_) => panic!("a project is open"),
        }
    }

    /// Press `key` and let the page answer.
    fn press(&mut self, key: Key) {
        self.harness.key_press(key);
        self.harness.run();
    }

    /// Whether the control named `name` has keyboard focus.
    fn focused(&self, name: &str) -> bool {
        self.control(name).is_focused()
    }
}

fn card(name: &str, status: CardStatus) -> ProjectCard {
    ProjectCard {
        path: PathBuf::from(format!("/work/{name}")),
        name: name.to_string(),
        last_opened: SystemTime::now() - Duration::from_secs(120),
        description: String::new(),
        kind: Some("web app".to_string()),
        tools: Vec::new(),
        panels: 2,
        status,
    }
}

/// Four recent projects, one in each state.
fn recents() -> Vec<ProjectCard> {
    vec![
        ProjectCard {
            description: "A long description of alpha that goes on well past the two lines a \
                          card has room for, so the card ends it with an ellipsis and keeps the \
                          whole of it for the tooltip, which is where the rest of it lives."
                .to_string(),
            tools: vec!["Rust".to_string(), "egui".to_string()],
            ..card("alpha", CardStatus::Ready)
        },
        card("beta", CardStatus::NotSetUp),
        card("gamma", CardStatus::Missing),
        ProjectCard {
            kind: None,
            ..card(
                "delta",
                CardStatus::Unreadable("Couldn't read it.".to_string()),
            )
        },
    ]
}

/// A start page showing `recents()`, with the projects folder known.
fn with_recents() -> Rig {
    let mut rig = start(false);
    rig.answer_launcher(LauncherEvent::Recents(recents()));
    rig.answer_launcher(LauncherEvent::Defaults {
        projects_folder: PathBuf::from("/Users/sam/Projects"),
    });
    rig.launcher_commands();
    rig
}

#[test]
fn the_start_page_asks_for_recents_and_shows_them_as_cards() {
    let _trace = tracing_guard();
    let mut rig = start(false);
    assert_eq!(rig.launcher_commands(), [LauncherCommand::LoadRecents]);
    assert!(rig.has_label(TITLE));
    assert!(rig.has_label(LOADING), "skeleton cards");
    rig.answer_launcher(LauncherEvent::Recents(Vec::new()));
    assert!(rig.has_label(NO_RECENTS));
    rig.answer_launcher(LauncherEvent::Recents(recents()));
    assert!(rig.has_label("2 project panels"));
    assert!(rig.has_label("Rust · egui"));
    assert!(rig.has_label("~/beta") || rig.has_label("/work/beta"));
    assert!(rig.has_label("Not set up yet"));
    assert!(rig.has_label("Folder missing"));
    assert!(rig.has_label("Couldn’t read"));
    assert!(rig.has_label("opened 2 min ago →"));
    assert!(rig.has_label("No description yet."));
    rig.reveal_and_click("Open beta");
    assert_eq!(
        rig.launcher_commands(),
        [LauncherCommand::OpenProject(PathBuf::from("/work/beta"))]
    );
    assert!(rig.has_label("opening the project…"));
}

#[test]
fn a_long_stack_is_cut_before_the_kind() {
    let _trace = tracing_guard();
    let mut rig = start_at(false, 1000.0);
    let tools = [
        "typescript",
        "aws-cdk-lib",
        "html",
        "javascript",
        "jest",
        "eslint",
    ];
    rig.answer_launcher(LauncherEvent::Recents(vec![
        ProjectCard {
            kind: Some("static web site".to_string()),
            tools: tools.iter().map(ToString::to_string).collect(),
            ..card("cdk-static-demo", CardStatus::Ready)
        },
        card("beta", CardStatus::Ready),
    ]));
    let kind = rig.harness.get_by_label("static web site").rect();
    assert!(kind.width() > 100.0, "the kind is whole: {kind:?}");
    // Cut, so hovering it adds a tooltip that says it whole.
    let whole = tools.join(" · ");
    let said = |rig: &Rig| rig.harness.query_all_by_label(&whole).count();
    assert_eq!(said(&rig), 1);
    rig.harness.get_by_label(&whole).hover();
    rig.harness.run();
    assert!(said(&rig) > 1, "the tooltip says the stack whole");
}

#[test]
fn hovering_a_card_s_description_shows_all_of_it() {
    let _trace = tracing_guard();
    let mut rig = with_recents();
    let description = rig
        .harness
        .query_all_by_label_contains("A long description of alpha")
        .next()
        .expect("the description");
    description.hover();
    rig.harness.run();
    let delta = rig.harness.query_by_label("Couldn’t read").expect("delta");
    delta.hover();
    rig.harness.run();
}

#[test]
fn a_card_s_menu_opens_it_elsewhere_shows_it_or_forgets_it() {
    let _trace = tracing_guard();
    let mut rig = with_recents();
    for (item, expected) in [
        (
            "Open in New Window",
            LauncherCommand::OpenWindow(WindowRequest::Project(PathBuf::from("/work/alpha"))),
        ),
        (
            "Show in Files",
            LauncherCommand::Reveal(PathBuf::from("/work/alpha")),
        ),
        (
            "Remove from Recent",
            LauncherCommand::Forget(PathBuf::from("/work/alpha")),
        ),
    ] {
        rig.click("alpha actions");
        rig.click(item);
        rig.harness.run();
        assert_eq!(rig.launcher_commands(), [expected], "{item}");
    }
    // A right click opens the same menu.
    rig.control("Open beta").click_secondary();
    rig.harness.run();
    rig.click("Remove from Recent");
    assert_eq!(
        rig.launcher_commands(),
        [LauncherCommand::Forget(PathBuf::from("/work/beta"))]
    );
}

#[test]
fn a_missing_project_s_prompt_opens_over_its_own_card_only() {
    let _trace = tracing_guard();
    for (size, own_card) in [
        (egui::vec2(1280.0, 1600.0), true),
        (egui::vec2(960.0, 620.0), false),
    ] {
        let mut rig = Setup {
            config: LaunchConfig {
                project: None,
                ..config()
            },
            size,
            native_menu: true,
            ..Setup::default()
        }
        .build();
        rig.harness.run();
        rig.answer_launcher(LauncherEvent::Recents(recents()));
        rig.launcher_commands();
        let card = rig.control("Open gamma").rect();
        let new_project = rig.control("New project").rect();
        rig.reveal_and_click("Open gamma");
        rig.harness.run();
        let title = rig.harness.get_by_label("Where is “gamma”?").rect();
        let buttons = rig.control("Remove from list").rect();
        let prompt = title.union(buttons);
        if own_card {
            assert!(card.contains_rect(prompt), "{prompt:?} over {card:?}");
        }
        assert!(
            !prompt.intersects(new_project),
            "{prompt:?} covers the card above, {new_project:?}"
        );
    }
}

#[test]
fn a_missing_project_can_be_located_or_removed() {
    let _trace = tracing_guard();
    let mut rig = with_recents();
    rig.reveal_and_click("Open gamma");
    rig.harness.run();
    assert!(rig.has_label("Where is “gamma”?"));
    assert!(rig.launcher_commands().is_empty(), "nothing to open");
    rig.click("Remove from list");
    rig.harness.run();
    assert_eq!(
        rig.launcher_commands(),
        [LauncherCommand::Forget(PathBuf::from("/work/gamma"))]
    );
    assert!(!rig.has_label("Where is “gamma”?"));

    rig.reveal_and_click("Open gamma");
    rig.harness.run();
    rig.click("Locate…");
    assert_eq!(
        rig.launcher_commands(),
        [LauncherCommand::PickFolder(PickPurpose::OpenProject)]
    );
    rig.answer_launcher(LauncherEvent::FolderPicked {
        purpose: PickPurpose::OpenProject,
        path: Some(PathBuf::from("/moved/gamma")),
    });
    assert_eq!(
        rig.launcher_commands(),
        [
            LauncherCommand::Forget(PathBuf::from("/work/gamma")),
            LauncherCommand::OpenProject(PathBuf::from("/moved/gamma")),
        ]
    );
}

#[test]
fn a_missing_project_s_menu_locates_it_and_a_cancelled_pick_forgets_that() {
    let _trace = tracing_guard();
    let mut rig = with_recents();
    rig.click("gamma actions");
    rig.click("Locate…");
    assert_eq!(
        rig.launcher_commands(),
        [LauncherCommand::PickFolder(PickPurpose::OpenProject)]
    );
    assert_eq!(
        rig.start_screen().locating,
        Some(PathBuf::from("/work/gamma"))
    );
    rig.answer_launcher(LauncherEvent::FolderPicked {
        purpose: PickPurpose::OpenProject,
        path: None,
    });
    assert_eq!(rig.start_screen().locating, None);
    assert!(rig.launcher_commands().is_empty());
}

#[test]
fn the_arrow_keys_move_between_cards_and_enter_opens_one() {
    let _trace = tracing_guard();
    let mut rig = with_recents();
    rig.press(Key::ArrowDown);
    assert!(rig.focused("New project"), "the first arrow focuses a card");
    rig.press(Key::ArrowRight);
    assert!(rig.focused("Open a folder"));
    rig.press(Key::ArrowDown);
    assert!(rig.focused("Open beta"));
    rig.press(Key::ArrowLeft);
    assert!(rig.focused("Open alpha"));
    rig.press(Key::ArrowUp);
    assert!(rig.focused("New project"));
    rig.press(Key::ArrowUp);
    assert!(rig.focused("New project"), "nothing above");
    rig.press(Key::ArrowLeft);
    assert!(rig.focused("New project"), "nothing before");
    rig.press(Key::ArrowDown);
    rig.press(Key::ArrowRight);
    assert!(rig.focused("Open beta"));
    rig.press(Key::Enter);
    assert_eq!(
        rig.launcher_commands(),
        [LauncherCommand::OpenProject(PathBuf::from("/work/beta"))]
    );
}

#[test]
fn a_narrow_window_stacks_the_cards_and_the_arrows_follow() {
    let _trace = tracing_guard();
    let mut rig = start_at(false, 700.0);
    rig.answer_launcher(LauncherEvent::Recents(recents()));
    rig.press(Key::ArrowRight);
    rig.press(Key::ArrowDown);
    assert!(rig.focused("Open a folder"));
}

#[test]
fn focus_moves_only_in_the_directions_there_are_cards() {
    use crate::screens::start::home::{columns, step};
    assert_eq!(columns(960.0), 2);
    assert_eq!(columns(600.0), 1);
    assert_eq!(step(0, Key::ArrowRight, 2, 6), Some(1));
    assert_eq!(step(5, Key::ArrowRight, 2, 6), None);
    assert_eq!(step(0, Key::ArrowLeft, 2, 6), None);
    assert_eq!(step(4, Key::ArrowUp, 2, 6), Some(2));
    assert_eq!(step(1, Key::ArrowUp, 2, 6), None);
    assert_eq!(step(3, Key::ArrowDown, 2, 6), Some(5));
    assert_eq!(step(4, Key::ArrowDown, 2, 6), None);
    assert_eq!(step(0, Key::Enter, 2, 6), None);
}

#[test]
fn the_keyboard_and_the_menu_start_a_project_or_open_a_folder() {
    let _trace = tracing_guard();
    let mut rig = with_recents();
    rig.harness.key_press_modifiers(Modifiers::COMMAND, Key::O);
    rig.harness.run();
    assert_eq!(
        rig.launcher_commands(),
        [LauncherCommand::PickFolder(PickPurpose::OpenProject)]
    );
    rig.harness.key_press_modifiers(Modifiers::COMMAND, Key::N);
    rig.harness.run();
    assert!(rig.has_label(NEXT));
    assert_eq!(rig.app().title(), "New project — PolyWright");
    rig.harness.key_press_modifiers(Modifiers::COMMAND, Key::N);
    rig.harness.run();
    assert!(rig.has_label(NEXT), "still the same page");

    rig.click("Back to projects");
    rig.harness.run();
    assert!(rig.has_label(TITLE));
    rig.menu
        .try_lock()
        .expect("menu")
        .push(MenuAction::NewProject);
    rig.harness.run();
    assert!(rig.has_label(NEXT));
    rig.menu
        .try_lock()
        .expect("menu")
        .push(MenuAction::OpenFolder);
    rig.harness.run();
    assert_eq!(
        rig.launcher_commands(),
        [LauncherCommand::PickFolder(PickPurpose::OpenProject)]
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
fn a_new_project_from_elsewhere_opens_on_its_workspace_with_its_state_written() {
    let _trace = tracing_guard();
    let mut rig = start(false);
    rig.answer_launcher(LauncherEvent::ProjectOpened {
        project: project(),
        new: true,
    });
    assert_eq!(rig.commands(), startup_commands(true));
    assert!(rig.project_screen().ui_state.drawer_open, "its chat shows");
    assert!(rig.has_label("Back to projects"), "the workspace");
}

#[test]
fn a_folder_polywright_never_saw_opens_on_its_workspace_and_is_left_as_it_is() {
    let _trace = tracing_guard();
    let mut rig = start(false);
    rig.answer_launcher(LauncherEvent::ProjectOpened {
        project: project(),
        new: false,
    });
    assert_eq!(rig.commands(), startup_commands(false));
    // It has no `.polywright/`, and gets none for being opened.
    rig.answer_startup(
        polywright_core::setup::SetupReport {
            project_state: false,
            ..ready_report()
        },
        Vec::new(),
    );
    rig.emit(Event::Found(polywright_core::suggestion::Found {
        headline: "This looks like a web project.".to_string(),
        ..Default::default()
    }));
    rig.harness.run();
    assert!(rig.has_label("Back to projects"), "the workspace");
    let sent = rig.commands();
    let starts = |command: &Command| {
        matches!(
            command,
            Command::StartCreator(_) | Command::InitProjectState | Command::LookDeeper
        )
    };
    assert!(!sent.iter().any(starts), "{sent:?}");
}

#[test]
fn open_a_folder_picks_one_then_opens_it_and_says_why_it_could_not() {
    let _trace = tracing_guard();
    let mut rig = start(false);
    rig.launcher_commands();
    rig.click("Open a folder");
    assert_eq!(
        rig.launcher_commands(),
        [LauncherCommand::PickFolder(PickPurpose::OpenProject)]
    );
    for purpose in [PickPurpose::OpenProject, PickPurpose::ProjectsFolder] {
        rig.answer_launcher(LauncherEvent::FolderPicked {
            purpose,
            path: None,
        });
    }
    rig.answer_launcher(LauncherEvent::FolderPicked {
        purpose: PickPurpose::NewProjectLocation,
        path: Some(PathBuf::from("/work")),
    });
    assert!(rig.launcher_commands().is_empty(), "nothing to open");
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
    assert!(!rig.has_label("opening the project…"));
    rig.click("Dismiss");
    rig.harness.run();
    assert!(!rig.has_label("That folder is gone."));
}

/// The New project page, with the projects folder known.
fn new_project_page() -> Rig {
    let mut rig = with_recents();
    rig.click("New project");
    rig.harness.run();
    rig
}

#[test]
fn the_new_project_page_names_the_project_and_creates_its_folder() {
    let _trace = tracing_guard();
    let mut rig = start(false);
    rig.launcher_commands();
    rig.click("New project");
    rig.harness.run();
    assert!(rig.has_label(FINDING));
    assert!(rig.control("Continue").accesskit_node().is_disabled());
    assert!(rig.has_label(NEW_TITLE));
    assert!(rig.has_label(NEW_NOTE));
    assert!(!NEW_NOTE.contains("  "), "one sentence, evenly spaced");
    rig.answer_launcher(LauncherEvent::Defaults {
        projects_folder: PathBuf::from("/Users/sam/Projects"),
    });
    assert!(rig.has_label("/Users/sam/Projects"));
    rig.type_into(Role::TextInput, "Project name", " Lumen Planner ");
    // The location is the platform's own join: a backslash on Windows.
    let location = PathBuf::from("/Users/sam/Projects").join("lumen-planner");
    assert!(rig.has_label(&location.display().to_string()));
    rig.click("Continue");
    assert_eq!(
        rig.launcher_commands(),
        [LauncherCommand::CreateProject {
            parent: PathBuf::from("/Users/sam/Projects"),
            name: "lumen-planner".to_string(),
        }]
    );
    rig.click("Continue");
    assert!(rig.launcher_commands().is_empty(), "already creating");
}

#[test]
fn a_new_project_s_name_is_checked_as_it_is_typed() {
    let _trace = tracing_guard();
    let mut rig = new_project_page();
    rig.click("Continue");
    assert!(rig.has_label("Give the project a name."));
    assert!(rig.launcher_commands().is_empty());
    rig.type_into(Role::TextInput, "Project name", "a/b");
    assert!(rig.has_label_containing("can’t contain slashes"));
    rig.harness.key_press(Key::Enter);
    rig.harness.run();
    assert!(rig.launcher_commands().is_empty(), "still not a name");
}

#[test]
fn enter_in_the_name_continues() {
    let _trace = tracing_guard();
    let mut rig = new_project_page();
    rig.type_into(Role::TextInput, "Project name", "Northstar");
    rig.harness.key_press(Key::Enter);
    rig.harness.run();
    assert_eq!(
        rig.launcher_commands(),
        [LauncherCommand::CreateProject {
            parent: PathBuf::from("/Users/sam/Projects"),
            name: "northstar".to_string(),
        }]
    );
}

#[test]
fn a_folder_that_is_already_there_can_be_opened_instead() {
    let _trace = tracing_guard();
    let mut rig = new_project_page();
    rig.type_into(Role::TextInput, "Project name", "Northstar");
    rig.click("Continue");
    rig.launcher_commands();
    rig.answer_launcher(LauncherEvent::Refused {
        about: LauncherSubject::NotEmpty(PathBuf::from("/Users/sam/Projects/northstar")),
        message: "“northstar” already exists and isn't empty.".to_string(),
    });
    assert!(rig.has_label("“northstar” already exists and isn't empty."));
    rig.click("Open it instead");
    assert_eq!(
        rig.launcher_commands(),
        [LauncherCommand::OpenProject(PathBuf::from(
            "/Users/sam/Projects/northstar"
        ))]
    );
    rig.answer_launcher(LauncherEvent::Refused {
        about: LauncherSubject::Create,
        message: "Couldn’t create it.".to_string(),
    });
    assert!(rig.has_label("Couldn’t create it."));
    assert!(!rig.has_label("Open it instead"));
    rig.type_into(Role::TextInput, "Project name", " 2");
    assert!(!rig.has_label("Couldn’t create it."), "about the old name");
}

#[test]
fn the_new_project_can_go_somewhere_else() {
    let _trace = tracing_guard();
    let mut rig = new_project_page();
    rig.click("Change location");
    assert_eq!(
        rig.launcher_commands(),
        [LauncherCommand::PickFolder(PickPurpose::NewProjectLocation)]
    );
    let deep = format!("/Volumes/Work/{}", "clients/".repeat(8));
    rig.answer_launcher(LauncherEvent::FolderPicked {
        purpose: PickPurpose::NewProjectLocation,
        path: Some(PathBuf::from(&deep)),
    });
    rig.type_into(Role::TextInput, "Project name", "Northstar");
    assert!(
        rig.has_label_containing("…"),
        "a long path loses its middle"
    );
    rig.harness
        .query_all_by_label_contains("/northstar")
        .next()
        .expect("the location")
        .hover();
    rig.harness.run();
    rig.click("Continue");
    assert_eq!(
        rig.launcher_commands(),
        [LauncherCommand::CreateProject {
            parent: PathBuf::from(deep),
            name: "northstar".to_string(),
        }]
    );
}

#[test]
fn a_created_project_opens_on_its_workspace_under_the_name_typed() {
    let _trace = tracing_guard();
    let mut rig = new_project_page();
    rig.type_into(Role::TextInput, "Project name", "Lumen Planner");
    rig.click("Continue");
    rig.answer_launcher(LauncherEvent::ProjectOpened {
        project: project(),
        new: true,
    });
    assert_eq!(rig.app().title(), "Lumen Planner — PolyWright");
    assert_eq!(rig.project_screen().project.root, project().root);
    // Its `.polywright/` is written under that name before anything loads.
    let sent = rig.commands();
    let named = ProjectManifest::named("Lumen Planner");
    assert_eq!(
        sent[..3],
        [
            Command::InitProjectState,
            Command::SaveProjectConfig(named),
            Command::LoadSummary,
        ]
    );
    assert_eq!(sent[3..], startup_commands(false)[1..]);
    // Nothing in it yet: the chat is open, and asks what it is.
    rig.answer_startup(ready_report(), Vec::new());
    rig.emit(Event::Found(polywright_core::suggestion::Found::default()));
    rig.harness.run();
    assert!(rig.project_screen().ui_state.drawer_open);
    assert!(rig.has_label(WELCOME_TITLE));
    assert!(
        rig.commands().is_empty(),
        "no model runs until the user asks"
    );
}

#[test]
fn a_project_opened_while_the_page_is_empty_keeps_its_folder_s_name() {
    let _trace = tracing_guard();
    let mut rig = new_project_page();
    rig.answer_launcher(LauncherEvent::ProjectOpened {
        project: project(),
        new: true,
    });
    assert_eq!(rig.app().title(), "todo-web — PolyWright");
    assert_eq!(rig.commands(), startup_commands(true));
}

#[test]
fn the_new_project_page_can_open_at_launch_and_go_back() {
    let _trace = tracing_guard();
    let mut rig = start(true);
    assert!(rig.has_label(NEW_TITLE));
    assert!(matches!(rig.start_screen().page, StartPage::NewProject(_)));
    rig.click("Projects");
    rig.harness.run();
    assert!(rig.has_label(TITLE));
    assert_eq!(rig.app().title(), "PolyWright");
}

#[test]
fn the_start_screen_takes_nothing_from_home() {
    let mut screen = StartScreen::new();
    assert_eq!(screen.take_created(), None);
    assert_eq!(screen.outbox, [LauncherCommand::LoadRecents]);
    // Opening is the shell's: the page only ignores it.
    screen.apply(LauncherEvent::ProjectOpened {
        project: project(),
        new: false,
    });
    assert_eq!(screen.page, StartPage::Home);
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
fn the_new_project_page_keeps_continue_in_reach_in_a_short_window() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        config: LaunchConfig {
            project: None,
            creator: true,
            ..config()
        },
        size: egui::vec2(960.0, 620.0),
        native_menu: true,
        ..Setup::default()
    }
    .build();
    rig.harness.run();
    rig.answer_launcher(LauncherEvent::Defaults {
        projects_folder: PathBuf::from("/Users/sam/Projects"),
    });
    let button = rig.control("Continue").rect();
    assert!(button.bottom() <= 620.0, "Continue is at {button:?}");
    assert!(button.top() >= 0.0);
}

#[test]
fn a_sign_in_page_the_launcher_asks_for_opens_in_the_browser() {
    let mut rig = start(false);
    rig.launcher_commands();
    let opened = |rig: &Rig| -> Vec<String> {
        rig.harness
            .output()
            .platform_output
            .commands
            .iter()
            .filter_map(|command| match command {
                egui::OutputCommand::OpenUrl(open) => Some(open.url.clone()),
                _ => None,
            })
            .collect()
    };
    for url in ["javascript:alert(1)", "https://auth.example/codex"] {
        assert!(rig.launcher.emit(LauncherEvent::OpenInBrowser {
            url: url.to_string(),
        }));
    }
    rig.harness.step();
    assert_eq!(opened(&rig), ["https://auth.example/codex"]);
    rig.harness.step();
    assert!(opened(&rig).is_empty(), "opened once");
}
