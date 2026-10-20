//! The app's menus: what each menu command does ([`MenuAction`]), the menu
//! model a native menu bar or the in-window strip draws ([`Menu`],
//! built by [`menu_model`] from a [`MenuState`]), and the seam the binary's
//! macOS menu bar plugs into ([`NativeMenu`]).
//!
//! | Menu | Items |
//! |---|---|
//! | PolyWright (macOS) | About, Settings… ⌘,, Hide, Hide Others, Show All, Quit ⌘Q |
//! | File | New Project… ⌘N, Open Folder… ⌘O, Open Recent ▸, New Window ⇧⌘N, Close Project ⇧⌘W, Close Window ⌘W; elsewhere also Settings… and Exit |
//! | View | Project Agent ⌘J, Panels ⌃⌘S, Project Start ⌘1, the panels, History ⌘2, Decisions ⌘3, Debug Window ⌥⌘I (development builds), Full Screen ⌃⌘F |
//! | Window (macOS) | Minimize ⌘M, Zoom |
//! | Help | About (not macOS), Report a Bug…, Report a Bug with the Project Agent… (in a project), PolyWright on GitHub, Release Notes |
//!
//! There is deliberately no Edit menu: its key equivalents would take
//! Cmd+C and Cmd+V away from the text fields.
//!
//! On macOS the binary draws the model as the system menu bar. Elsewhere the
//! shell draws it as a strip above the toolbar and handles its shortcuts
//! itself, through [`shortcuts`].

pub mod diff;
pub(crate) mod strip;

pub use diff::{ItemChange, MenuChange, MenuPath};

use std::path::PathBuf;

use eframe::egui::{Key, KeyboardShortcut, Modifiers};

/// A command from a menu, wherever it was chosen.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum MenuAction {
    /// Show the About dialog.
    About,
    /// Show Settings.
    Settings,
    /// Quit PolyWright.
    Quit,
    /// Start a new project.
    NewProject,
    /// Open a folder as a project.
    OpenFolder,
    /// Open a recent project.
    OpenRecent(PathBuf),
    /// Forget every recent project.
    ClearRecents,
    /// Open the start page in a new window.
    NewWindow,
    /// Close the project, back to the start page.
    CloseProject,
    /// Close the window.
    CloseWindow,
    /// Show or hide the Project Agent drawer.
    ToggleDrawer,
    /// Show or hide the nav.
    ToggleNav,
    /// Show the Project start page.
    ShowProjectStart,
    /// Show a generated panel, by its view id.
    ShowPanel(String),
    /// Show History.
    ShowHistory,
    /// Show Decisions.
    ShowDecisions,
    /// Show or hide the debug window.
    ToggleDebug,
    /// Enter or leave full screen.
    ToggleFullScreen,
    /// Minimize the window.
    Minimize,
    /// Zoom the window: fill the screen, or go back.
    Zoom,
    /// Open the bug report form.
    ReportBug,
    /// Open the Project Agent with a bug report started in the composer.
    ReportBugWithAgent,
    /// Open PolyWright's repository.
    OpenGitHub,
    /// Open the release notes.
    ReleaseNotes,
}

/// An item the platform provides and handles itself, which only a native
/// menu bar shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StandardItem {
    /// Hide PolyWright (macOS, Cmd+H).
    Hide,
    /// Hide every other app (macOS, Cmd+Option+H).
    HideOthers,
    /// Show every hidden app (macOS).
    ShowAll,
}

/// One entry of a menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuItem {
    /// A command.
    Action {
        /// What it says, in title case.
        label: String,
        /// What choosing it does.
        action: MenuAction,
        /// Its keyboard shortcut.
        shortcut: Option<KeyboardShortcut>,
        /// Whether it can be chosen now.
        enabled: bool,
        /// Whether it shows a check mark, or `None` when it never does.
        checked: Option<bool>,
    },
    /// An item the platform handles itself.
    Standard(StandardItem),
    /// A submenu.
    Submenu(Menu),
    /// A separator line.
    Separator,
}

/// A menu: its title and entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    /// The title, such as `File`.
    pub label: String,
    /// The entries, top to bottom.
    pub items: Vec<MenuItem>,
}

/// A menu bar the platform draws, such as macOS's. The binary implements
/// it; the shell keeps it in sync and applies what the user chose.
pub trait NativeMenu {
    /// Show `menus`, replacing what was shown: the first bar, and any whose
    /// structure changed ([`diff::diff`]).
    fn sync(&mut self, menus: &[Menu]);

    /// Change the items `changes` name in place, keeping everything else:
    /// the bar's structure is as last synced.
    fn update(&mut self, changes: &[ItemChange]);

    /// The commands chosen since the last call, oldest first.
    fn take_actions(&mut self) -> Vec<MenuAction>;
}

/// How many recent projects Open Recent lists.
pub const MAX_RECENTS: usize = 10;

/// PolyWright's repository.
pub const REPOSITORY_URL: &str = env!("CARGO_PKG_REPOSITORY");

/// Where the release notes are.
pub const RELEASE_NOTES_URL: &str =
    concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/main/CHANGELOG.md");

/// A recent project as Open Recent lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentItem {
    /// What it is called.
    pub name: String,
    /// Its folder.
    pub path: PathBuf,
}

/// A generated panel as the View menu lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelItem {
    /// The view's id.
    pub id: String,
    /// Its title.
    pub title: String,
}

/// What a project window adds to the menus.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectMenu {
    /// Whether the window shows the workspace, rather than setting the
    /// project up; only the workspace has a drawer, a nav and pages.
    pub workspace: bool,
    /// Whether the Project Agent drawer is open.
    pub drawer_open: bool,
    /// Whether the nav shows.
    pub nav_visible: bool,
    /// The project's generated panels, in workspace order.
    pub panels: Vec<PanelItem>,
}

/// Everything the menus depend on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MenuState {
    /// Whether the menus are for macOS, which has an app menu and a Window
    /// menu, and keeps Settings and About in the app menu.
    pub mac: bool,
    /// The recent projects, most recent first.
    pub recents: Vec<RecentItem>,
    /// Whether this is a development build, the only kind whose View menu
    /// offers the debug window.
    pub dev_build: bool,
    /// Whether the debug window is open.
    pub debug_open: bool,
    /// Whether the window fills the screen.
    pub full_screen: bool,
    /// The project the window shows, or `None` on the start page.
    pub project: Option<ProjectMenu>,
}

/// Help's item for reporting a bug with the Project Agent.
pub const REPORT_WITH_AGENT: &str = "Report a Bug with the Project Agent…";

/// A command item.
fn action(label: &str, action: MenuAction, shortcut: Option<KeyboardShortcut>) -> MenuItem {
    action_if(label, action, shortcut, true)
}

/// A command item, enabled only when `enabled` holds.
fn action_if(
    label: &str,
    action: MenuAction,
    shortcut: Option<KeyboardShortcut>,
    enabled: bool,
) -> MenuItem {
    MenuItem::Action {
        label: label.to_string(),
        action,
        shortcut,
        enabled,
        checked: None,
    }
}

/// A shortcut of `key` with `modifiers`.
const fn keys(modifiers: Modifiers, key: Key) -> Option<KeyboardShortcut> {
    Some(KeyboardShortcut::new(modifiers, key))
}

/// Cmd on macOS, Ctrl elsewhere.
const CMD: Modifiers = Modifiers::COMMAND;

/// Cmd+Shift on macOS, Ctrl+Shift elsewhere.
const CMD_SHIFT: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);

/// Cmd+Option on macOS, Ctrl+Alt elsewhere.
const CMD_ALT: Modifiers = Modifiers::COMMAND.plus(Modifiers::ALT);

/// Control+Cmd, which only macOS has.
const CTRL_CMD: Modifiers = Modifiers {
    ctrl: true,
    mac_cmd: true,
    command: true,
    alt: false,
    shift: false,
};

/// The menus for `state`, left to right.
pub fn menu_model(state: &MenuState) -> Vec<Menu> {
    let mut menus = Vec::new();
    if state.mac {
        menus.push(app_menu());
    }
    menus.push(file_menu(state));
    menus.push(view_menu(state));
    if state.mac {
        menus.push(Menu {
            label: "Window".to_string(),
            items: vec![
                action("Minimize", MenuAction::Minimize, keys(CMD, Key::M)),
                action("Zoom", MenuAction::Zoom, None),
            ],
        });
    }
    menus.push(help_menu(state.mac, state.project.is_some()));
    menus
}

/// The macOS app menu.
fn app_menu() -> Menu {
    Menu {
        label: crate::APP_NAME.to_string(),
        items: vec![
            action("About PolyWright", MenuAction::About, None),
            MenuItem::Separator,
            action("Settings…", MenuAction::Settings, keys(CMD, Key::Comma)),
            MenuItem::Separator,
            MenuItem::Standard(StandardItem::Hide),
            MenuItem::Standard(StandardItem::HideOthers),
            MenuItem::Standard(StandardItem::ShowAll),
            MenuItem::Separator,
            action("Quit PolyWright", MenuAction::Quit, keys(CMD, Key::Q)),
        ],
    }
}

/// File: projects and windows; elsewhere than macOS, Settings and Exit too.
fn file_menu(state: &MenuState) -> Menu {
    let in_project = state.project.is_some();
    let mut items = vec![
        action("New Project…", MenuAction::NewProject, keys(CMD, Key::N)),
        action("Open Folder…", MenuAction::OpenFolder, keys(CMD, Key::O)),
        MenuItem::Submenu(recent_menu(&state.recents)),
        MenuItem::Separator,
        action("New Window", MenuAction::NewWindow, keys(CMD_SHIFT, Key::N)),
        action_if(
            "Close Project",
            MenuAction::CloseProject,
            keys(CMD_SHIFT, Key::W),
            in_project,
        ),
        action("Close Window", MenuAction::CloseWindow, keys(CMD, Key::W)),
    ];
    if !state.mac {
        items.extend([
            MenuItem::Separator,
            action("Settings…", MenuAction::Settings, keys(CMD, Key::Comma)),
            MenuItem::Separator,
            action("Exit", MenuAction::Quit, None),
        ]);
    }
    Menu {
        label: "File".to_string(),
        items,
    }
}

/// Open Recent: up to [`MAX_RECENTS`] projects, then Clear Menu.
fn recent_menu(recents: &[RecentItem]) -> Menu {
    let mut items: Vec<MenuItem> = recents
        .iter()
        .take(MAX_RECENTS)
        .map(|recent| {
            action(
                &recent.name,
                MenuAction::OpenRecent(recent.path.clone()),
                None,
            )
        })
        .collect();
    if !items.is_empty() {
        items.push(MenuItem::Separator);
    }
    items.push(action_if(
        "Clear Menu",
        MenuAction::ClearRecents,
        None,
        !recents.is_empty(),
    ));
    Menu {
        label: "Open Recent".to_string(),
        items,
    }
}

/// View: the drawer, the nav, the pages, the debug window (in a development
/// build) and full screen.
fn view_menu(state: &MenuState) -> Menu {
    let project = state.project.clone().unwrap_or_default();
    let workspace = project.workspace;
    let drawer = if project.drawer_open {
        "Hide Project Agent"
    } else {
        "Show Project Agent"
    };
    let nav = if project.nav_visible {
        "Hide Panels"
    } else {
        "Show Panels"
    };
    let nav_keys = if state.mac {
        keys(CTRL_CMD, Key::S)
    } else {
        keys(CMD, Key::B)
    };
    let mut items = vec![
        action_if(
            drawer,
            MenuAction::ToggleDrawer,
            keys(CMD, Key::J),
            workspace,
        ),
        action_if(nav, MenuAction::ToggleNav, nav_keys, workspace),
        MenuItem::Separator,
        action_if(
            "Project Start",
            MenuAction::ShowProjectStart,
            keys(CMD, Key::Num1),
            workspace,
        ),
    ];
    items.extend(project.panels.iter().map(|panel| {
        action_if(
            &panel.title,
            MenuAction::ShowPanel(panel.id.clone()),
            None,
            workspace,
        )
    }));
    items.extend([
        action_if(
            "History",
            MenuAction::ShowHistory,
            keys(CMD, Key::Num2),
            workspace,
        ),
        action_if(
            "Decisions",
            MenuAction::ShowDecisions,
            keys(CMD, Key::Num3),
            workspace,
        ),
        MenuItem::Separator,
    ]);
    if state.dev_build {
        items.push(MenuItem::Action {
            label: "Show Debug Window".to_string(),
            action: MenuAction::ToggleDebug,
            shortcut: keys(CMD_ALT, Key::I),
            enabled: true,
            checked: Some(state.debug_open),
        });
    }
    let full = if state.full_screen {
        "Exit Full Screen"
    } else {
        "Enter Full Screen"
    };
    let full_keys = if state.mac {
        keys(CTRL_CMD, Key::F)
    } else {
        keys(Modifiers::NONE, Key::F11)
    };
    items.push(action(full, MenuAction::ToggleFullScreen, full_keys));
    Menu {
        label: "View".to_string(),
        items,
    }
}

/// Help: reporting a bug, in the form or, in a project, with the Project
/// Agent; the repository and the release notes; About elsewhere than
/// macOS.
fn help_menu(mac: bool, in_project: bool) -> Menu {
    let mut items = Vec::new();
    if !mac {
        items.extend([
            action("About PolyWright", MenuAction::About, None),
            MenuItem::Separator,
        ]);
    }
    items.extend([
        action("Report a Bug…", MenuAction::ReportBug, None),
        action_if(
            REPORT_WITH_AGENT,
            MenuAction::ReportBugWithAgent,
            None,
            in_project,
        ),
        action("PolyWright on GitHub", MenuAction::OpenGitHub, None),
        action("Release Notes", MenuAction::ReleaseNotes, None),
    ]);
    Menu {
        label: "Help".to_string(),
        items,
    }
}

/// Every enabled command in `menus` that has a shortcut, the ones with more
/// modifiers first: egui matches a shortcut whatever extra Shift or Option
/// is held, so Cmd+Shift+W must be tried before Cmd+W.
pub fn shortcuts(menus: &[Menu]) -> Vec<(KeyboardShortcut, MenuAction)> {
    let mut found = Vec::new();
    for menu in menus {
        collect(&menu.items, &mut found);
    }
    found.sort_by_key(|(shortcut, _)| std::cmp::Reverse(modifier_count(shortcut.modifiers)));
    found
}

/// The enabled commands with shortcuts among `items` and their submenus.
fn collect(items: &[MenuItem], found: &mut Vec<(KeyboardShortcut, MenuAction)>) {
    for item in items {
        match item {
            MenuItem::Action {
                action,
                shortcut: Some(shortcut),
                enabled: true,
                ..
            } => found.push((*shortcut, action.clone())),
            MenuItem::Submenu(menu) => collect(&menu.items, found),
            _ => {}
        }
    }
}

/// How many modifiers a shortcut holds.
fn modifier_count(modifiers: Modifiers) -> usize {
    [
        modifiers.alt,
        modifiers.ctrl,
        modifiers.shift,
        modifiers.command || modifiers.mac_cmd,
    ]
    .into_iter()
    .filter(|held| *held)
    .count()
}

/// `shortcut` as a native menu's accelerator, such as `Ctrl+Shift+Cmd+N`:
/// the modifiers first, then the key. Cmd is the Command key on macOS, where
/// only native menus are drawn.
pub fn accelerator(shortcut: &KeyboardShortcut) -> String {
    let modifiers = shortcut.modifiers;
    let mut parts = Vec::new();
    if modifiers.ctrl {
        parts.push("Ctrl");
    }
    if modifiers.alt {
        parts.push("Alt");
    }
    if modifiers.shift {
        parts.push("Shift");
    }
    if modifiers.command || modifiers.mac_cmd {
        parts.push("Cmd");
    }
    parts.push(shortcut.logical_key.name());
    parts.join("+")
}

#[cfg(test)]
mod tests;
