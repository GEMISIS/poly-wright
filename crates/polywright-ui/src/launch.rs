//! How the window is configured before the first frame.

use std::time::Instant;

use polywright_core::Project;

/// The application name: the window's app name and eframe's storage key.
pub const APP_NAME: &str = "PolyWright";

/// The application id, used as the Wayland app id and the keychain service for
/// a PolyWright-only key.
pub const APP_ID: &str = "dev.polywright.app";

/// Everything the shell needs to know to open a window on a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchConfig {
    /// The project the window is opened on.
    pub project: Project,
    /// Open the debug window from the first frame.
    pub debug_ui: bool,
    /// Close the window by itself after this many frames, so automation and
    /// the debugger can launch the real GUI unattended.
    pub exit_after_frames: Option<u64>,
    /// When the process started, for the time-to-first-frame log line.
    pub launched_at: Instant,
}

/// The window title for `project`, such as `PolyWright - todo-web`.
pub fn window_title(project: &Project) -> String {
    let _ = project;
    unimplemented!("work package B3 implements the shell")
}

/// The eframe options for opening `config`'s window.
pub fn native_options(config: &LaunchConfig) -> eframe::NativeOptions {
    let _ = config;
    unimplemented!("work package B3 implements the shell")
}
