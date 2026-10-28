//! What an open request ([`panel_spec::open::OpenRequest`]) can open in
//! PolyWright besides a file ([`FILE`]): another panel, a task, History, a
//! decision, the Agents page, a Settings section or the start page.

pub use panel_spec::open::FILE;

/// The Settings sections an `open` request can name, in the order the
/// dialog lists them.
pub const SETTINGS_SECTIONS: &[&str] = &[
    "general",
    "notifications",
    "model",
    "media",
    "project",
    "workspace",
    "decisions",
    "setup",
    "advanced",
];

/// Another panel of the project, by `id`, shown in place of this one.
pub const PANEL: &str = "panel";

/// A task, by `id`, in the drawer's Tasks tab.
pub const TASK: &str = "task";

/// The History page of what tasks changed, on one task's changes (`id`)
/// when given.
pub const HISTORY: &str = "history";

/// The Decisions page, scrolled to one decision (`id`) when given.
pub const DECISION: &str = "decision";

/// The Agents page: the project's agents and their models.
pub const AGENTS: &str = "agents";

/// The Settings dialog, at a `section` (one of [`SETTINGS_SECTIONS`]) when
/// given.
pub const SETTINGS: &str = "settings";

/// The project's start page.
pub const START: &str = "start";
