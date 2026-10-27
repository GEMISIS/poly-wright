//! What a window shows: the start page, or one project.
//!
//! ```text
//! Screen
//!   Start(StartScreen)               no project: the start page
//!   Project(Box<ProjectScreen>)      one project's window
//!     mode: ProjectMode
//!       Creating(CreatorFlow)        a new project's interview and generation
//!       SettingUp(CreatorFlow)       an existing folder without .polywright/
//!       Workspace                    the normal project window
//! ```

pub(crate) mod about;
pub(crate) mod creator;
pub(crate) mod project;
pub(crate) mod report;
pub(crate) mod settings;
pub(crate) mod start;

use std::time::SystemTime;

use crate::prefs::Prefs;
use project::ProjectScreen;
use start::StartScreen;

/// What the window shows.
pub(crate) enum Screen {
    /// The start page.
    Start(StartScreen),
    /// One project.
    Project(Box<ProjectScreen>),
}

/// Something a screen asks the shell to do, applied after the frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ShellRequest {
    /// Close the project and show the start page in this window.
    CloseProject,
    /// Close this project, whose service stopped, and open it again with a
    /// service of its own.
    ReopenProject(polywright_core::Project),
    /// Show this file in the system's file manager.
    Reveal(std::path::PathBuf),
}

/// What every screen reads and changes this frame, beyond its own state.
pub(crate) struct ShellCtx<'a> {
    /// The user's preferences.
    pub(crate) prefs: &'a mut Prefs,
    /// The Settings dialog's section, while it is open. The screen draws
    /// the dialog, since only it knows what its sections show.
    pub(crate) settings: &'a mut Option<settings::SettingsSection>,
    /// What the screen asks the shell to do after the frame.
    pub(crate) requests: &'a mut Vec<ShellRequest>,
    /// egui's input time, in seconds.
    pub(crate) now: f64,
    /// The wall clock.
    pub(crate) wall: SystemTime,
}
