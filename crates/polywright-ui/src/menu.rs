//! The app's menus: what each menu command does ([`MenuAction`]), the menu
//! model a native menu bar or the in-window strip draws ([`Menu`]), and the
//! seam the binary's macOS menu bar plugs into ([`NativeMenu`]).
//!
//! The shell applies every [`MenuAction`] a native menu reports, each frame.
//! Building the full model (`menu_model`) and drawing the in-window strip on
//! Windows and Linux come later; the types are here so both sides can be
//! written against them.

use std::path::PathBuf;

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
    /// Show Changes.
    ShowChanges,
    /// Show Decisions.
    ShowDecisions,
    /// Show or hide the debug window.
    ToggleDebug,
    /// Enter or leave full screen.
    ToggleFullScreen,
    /// Minimize the window.
    Minimize,
    /// Zoom the window.
    Zoom,
    /// Open the bug report form.
    ReportBug,
    /// Open PolyWright's repository.
    OpenGitHub,
    /// Open the release notes.
    ReleaseNotes,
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
        /// Its keyboard shortcut in words, such as `Cmd+J`.
        shortcut: Option<String>,
        /// Whether it can be chosen now.
        enabled: bool,
        /// Whether it shows a check mark, or `None` when it never does.
        checked: Option<bool>,
    },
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
    /// Show `menus`, replacing what was shown.
    fn sync(&mut self, menus: &[Menu]);

    /// The commands chosen since the last call, oldest first.
    fn take_actions(&mut self) -> Vec<MenuAction>;
}
