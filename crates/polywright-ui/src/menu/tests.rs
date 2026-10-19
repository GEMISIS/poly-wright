//! The menu model: what each platform's menus hold, what is enabled where,
//! the shortcuts, and their spelling for a native menu bar.

use std::path::PathBuf;

use eframe::egui::{Key, KeyboardShortcut, Modifiers};

use super::*;

/// Every label in `menu`, top to bottom, with submenus flattened and
/// separators and platform items left out.
fn labels(menu: &Menu) -> Vec<String> {
    let mut found = Vec::new();
    for item in &menu.items {
        match item {
            MenuItem::Action { label, .. } => found.push(label.clone()),
            MenuItem::Submenu(inner) => {
                found.push(format!("{} ▸", inner.label));
                found.extend(labels(inner));
            }
            MenuItem::Standard(_) | MenuItem::Separator => {}
        }
    }
    found
}

/// The entry labelled `label` in `menus`, wherever it is.
fn find<'a>(menus: &'a [Menu], label: &str) -> &'a MenuItem {
    fn search<'a>(items: &'a [MenuItem], label: &str) -> Option<&'a MenuItem> {
        items.iter().find_map(|item| match item {
            MenuItem::Action { label: own, .. } if own == label => Some(item),
            MenuItem::Submenu(menu) => search(&menu.items, label),
            _ => None,
        })
    }
    menus
        .iter()
        .find_map(|menu| search(&menu.items, label))
        .unwrap_or_else(|| panic!("no menu item {label:?}"))
}

/// Whether the entry labelled `label` is enabled.
fn enabled(menus: &[Menu], label: &str) -> bool {
    match find(menus, label) {
        MenuItem::Action { enabled, .. } => *enabled,
        other => panic!("{label:?} is {other:?}"),
    }
}

fn recent(name: &str) -> RecentItem {
    RecentItem {
        name: name.to_string(),
        path: PathBuf::from(format!("/work/{name}")),
    }
}

fn project() -> ProjectMenu {
    ProjectMenu {
        workspace: true,
        drawer_open: true,
        nav_visible: true,
        panels: vec![PanelItem {
            id: "roadmap".to_string(),
            title: "Roadmap".to_string(),
        }],
    }
}

#[test]
fn macos_has_an_app_menu_and_a_window_menu() {
    let menus = menu_model(&MenuState {
        mac: true,
        ..MenuState::default()
    });
    let titles: Vec<&str> = menus.iter().map(|menu| menu.label.as_str()).collect();
    assert_eq!(titles, ["PolyWright", "File", "View", "Window", "Help"]);
    assert_eq!(
        labels(&menus[0]),
        ["About PolyWright", "Settings…", "Quit PolyWright"]
    );
    assert!(
        menus[0]
            .items
            .contains(&MenuItem::Standard(StandardItem::Hide))
    );
    assert!(
        menus[0]
            .items
            .contains(&MenuItem::Standard(StandardItem::HideOthers))
    );
    assert!(
        menus[0]
            .items
            .contains(&MenuItem::Standard(StandardItem::ShowAll))
    );
    assert_eq!(labels(&menus[3]), ["Minimize", "Zoom"]);
    assert_eq!(
        labels(&menus[4]),
        [
            "Report a Bug…",
            REPORT_WITH_AGENT,
            "PolyWright on GitHub",
            "Release Notes"
        ]
    );
    assert!(!labels(&menus[1]).contains(&"Exit".to_string()));
}

#[test]
fn reporting_with_the_project_agent_needs_a_project() {
    let start = menu_model(&MenuState::default());
    assert!(enabled(&start, "Report a Bug…"));
    assert!(!enabled(&start, REPORT_WITH_AGENT), "no Project Agent here");
    let in_project = menu_model(&MenuState {
        project: Some(project()),
        ..MenuState::default()
    });
    assert!(enabled(&in_project, REPORT_WITH_AGENT));
}

#[test]
fn elsewhere_settings_exit_and_about_move_into_file_and_help() {
    let menus = menu_model(&MenuState::default());
    let titles: Vec<&str> = menus.iter().map(|menu| menu.label.as_str()).collect();
    assert_eq!(titles, ["File", "View", "Help"]);
    assert_eq!(
        labels(&menus[0]),
        [
            "New Project…",
            "Open Folder…",
            "Open Recent ▸",
            "Clear Menu",
            "New Window",
            "Close Project",
            "Close Window",
            "Settings…",
            "Exit",
        ]
    );
    assert_eq!(labels(&menus[2])[0], "About PolyWright");
    assert!(
        menus.iter().all(|menu| menu.label != "Edit"),
        "no Edit menu"
    );
}

#[test]
fn open_recent_lists_ten_projects_then_clear_menu() {
    let none = menu_model(&MenuState::default());
    assert!(!enabled(&none, "Clear Menu"), "nothing to clear");
    let recents: Vec<RecentItem> = (0..12).map(|n| recent(&format!("p{n}"))).collect();
    let menus = menu_model(&MenuState {
        recents,
        ..MenuState::default()
    });
    let MenuItem::Submenu(open_recent) = &menus[0].items[2] else {
        panic!("Open Recent is a submenu");
    };
    let names = labels(open_recent);
    assert_eq!(names.len(), MAX_RECENTS + 1);
    assert_eq!(names[0], "p0");
    assert_eq!(names[MAX_RECENTS], "Clear Menu");
    assert!(enabled(&menus, "Clear Menu"));
    assert!(matches!(
        find(&menus, "p3"),
        MenuItem::Action { action: MenuAction::OpenRecent(path), .. } if path == &PathBuf::from("/work/p3")
    ));
}

#[test]
fn the_start_page_disables_what_needs_a_project() {
    let menus = menu_model(&MenuState {
        dev_build: true,
        ..MenuState::default()
    });
    for label in [
        "Close Project",
        "Show Project Agent",
        "Show Panels",
        "Project Start",
        "History",
        "Decisions",
    ] {
        assert!(!enabled(&menus, label), "{label}");
    }
    for label in [
        "New Project…",
        "Open Folder…",
        "New Window",
        "Show Debug Window",
    ] {
        assert!(enabled(&menus, label), "{label}");
    }
}

#[test]
fn a_project_window_lists_its_panels_and_names_its_toggles_by_their_state() {
    let open = menu_model(&MenuState {
        project: Some(project()),
        ..MenuState::default()
    });
    assert!(enabled(&open, "Close Project"));
    assert!(enabled(&open, "Hide Project Agent"));
    assert!(enabled(&open, "Hide Panels"));
    assert_eq!(
        labels(&open[1])[..6],
        [
            "Hide Project Agent",
            "Hide Panels",
            "Project Start",
            "Roadmap",
            "History",
            "Decisions",
        ]
    );
    assert!(matches!(
        find(&open, "Roadmap"),
        MenuItem::Action { action: MenuAction::ShowPanel(id), .. } if id == "roadmap"
    ));
    let closed = menu_model(&MenuState {
        project: Some(ProjectMenu {
            drawer_open: false,
            nav_visible: false,
            ..project()
        }),
        dev_build: true,
        debug_open: true,
        full_screen: true,
        ..MenuState::default()
    });
    assert!(enabled(&closed, "Show Project Agent"));
    assert!(enabled(&closed, "Show Panels"));
    assert!(enabled(&closed, "Exit Full Screen"));
    assert!(matches!(
        find(&closed, "Show Debug Window"),
        MenuItem::Action {
            checked: Some(true),
            ..
        }
    ));
    let setting_up = menu_model(&MenuState {
        project: Some(ProjectMenu {
            workspace: false,
            ..project()
        }),
        ..MenuState::default()
    });
    assert!(enabled(&setting_up, "Close Project"));
    assert!(
        !enabled(&setting_up, "Roadmap"),
        "no pages while setting up"
    );
}

#[test]
fn shortcuts_with_more_modifiers_come_first_and_disabled_ones_are_left_out() {
    let start = shortcuts(&menu_model(&MenuState::default()));
    let actions: Vec<&MenuAction> = start.iter().map(|(_, action)| action).collect();
    assert!(!actions.contains(&&MenuAction::CloseProject), "disabled");
    assert!(actions.contains(&&MenuAction::CloseWindow));
    let project = shortcuts(&menu_model(&MenuState {
        project: Some(project()),
        ..MenuState::default()
    }));
    let position = |wanted: &MenuAction| {
        project
            .iter()
            .position(|(_, action)| action == wanted)
            .expect("listed")
    };
    assert!(position(&MenuAction::CloseProject) < position(&MenuAction::CloseWindow));
    assert!(position(&MenuAction::NewWindow) < position(&MenuAction::NewProject));
    let nav = project
        .iter()
        .find(|(_, action)| *action == MenuAction::ToggleNav)
        .expect("listed");
    assert_eq!(nav.0, KeyboardShortcut::new(Modifiers::COMMAND, Key::B));
    let full = project
        .iter()
        .find(|(_, action)| *action == MenuAction::ToggleFullScreen)
        .expect("listed");
    assert_eq!(full.0, KeyboardShortcut::new(Modifiers::NONE, Key::F11));
}

#[test]
fn native_accelerators_spell_every_modifier_before_the_key() {
    let mac = menu_model(&MenuState {
        mac: true,
        dev_build: true,
        project: Some(project()),
        ..MenuState::default()
    });
    let spelled: Vec<(MenuAction, String)> = shortcuts(&mac)
        .into_iter()
        .map(|(shortcut, action)| (action, accelerator(&shortcut)))
        .collect();
    let of = |wanted: MenuAction| {
        spelled
            .iter()
            .find(|(action, _)| *action == wanted)
            .map(|(_, keys)| keys.clone())
            .expect("listed")
    };
    assert_eq!(of(MenuAction::Settings), "Cmd+Comma");
    assert_eq!(of(MenuAction::NewWindow), "Shift+Cmd+N");
    assert_eq!(of(MenuAction::ToggleDebug), "Alt+Cmd+I");
    assert_eq!(of(MenuAction::ToggleNav), "Ctrl+Cmd+S");
    assert_eq!(of(MenuAction::ToggleFullScreen), "Ctrl+Cmd+F");
    assert_eq!(of(MenuAction::ShowHistory), "Cmd+2");
    assert_eq!(of(MenuAction::Minimize), "Cmd+M");
    assert_eq!(
        accelerator(&KeyboardShortcut::new(Modifiers::NONE, Key::F12)),
        "F12"
    );
}

#[test]
fn only_a_development_build_offers_the_debug_window() {
    for mac in [false, true] {
        let dev = menu_model(&MenuState {
            mac,
            dev_build: true,
            ..MenuState::default()
        });
        let release = menu_model(&MenuState {
            mac,
            ..MenuState::default()
        });
        let view = |menus: &[Menu]| {
            menus
                .iter()
                .find(|menu| menu.label == "View")
                .map(labels)
                .expect("a View menu")
        };
        assert!(view(&dev).contains(&"Show Debug Window".to_string()));
        assert!(!view(&release).contains(&"Show Debug Window".to_string()));
        assert!(
            shortcuts(&release)
                .iter()
                .all(|(_, action)| *action != MenuAction::ToggleDebug),
            "no shortcut either"
        );
        let last_two: Vec<&MenuItem> = release[usize::from(mac) + 1]
            .items
            .iter()
            .rev()
            .take(2)
            .collect();
        assert!(
            matches!(last_two[1], MenuItem::Separator),
            "full screen keeps its separator: {last_two:?}"
        );
    }
}

#[test]
fn the_links_point_at_the_repository() {
    assert_eq!(REPOSITORY_URL, "https://github.com/GEMISIS/poly-wright");
    assert!(RELEASE_NOTES_URL.starts_with(REPOSITORY_URL));
    assert!(REPORT_BUG_URL.ends_with("/issues/new/choose"));
}
