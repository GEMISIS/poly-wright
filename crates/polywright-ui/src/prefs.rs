//! The shell's own preferences, persisted through eframe's storage: how it
//! looks, whether it chimes, and how each project's window was left.
//!
//! Only what the shell owns lives here. Settings the worker keeps, such as
//! the autonomy level and the model, come from its setup report.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::detail::{AgentView, Detail, DetailLevel};
use crate::theme::{Appearance, shell};

/// The storage key every preference is saved under, as one value. The
/// earlier `polywright.settings` key (sound on by default) is left alone,
/// so the chime starts off for everyone.
pub(crate) const PREFS_KEY: &str = "polywright.prefs";

/// The chime's volume before the user picks one.
pub(crate) const DEFAULT_VOLUME: f32 = 0.6;

/// How one project's window was left.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct ProjectPrefs {
    /// Whether the Project Agent drawer is open.
    pub(crate) drawer_open: bool,
    /// Whether the navigation is shown as an icon rail.
    #[serde(default)]
    pub(crate) nav_compact: bool,
    /// The drawer's width, in points.
    pub(crate) drawer_width: f32,
    /// The page shown last, as [`crate::views::Page::key`] spells it.
    pub(crate) last_page: Option<String>,
    /// What the user decided about the network origins web views
    /// declared: by panel, each origin, allowed or not. Kept per project
    /// and per user, never in the project, so a project cannot allow
    /// itself.
    pub(crate) web_origins: BTreeMap<String, BTreeMap<String, bool>>,
    /// User-chosen sidebar symbols for generated panels, by panel id.
    #[serde(default)]
    pub(crate) panel_icons: BTreeMap<String, String>,
    /// The suggestions for the project the user added or set aside, by id.
    #[serde(default)]
    pub(crate) settled_suggestions: BTreeSet<String>,
    /// Whether the user declined the offer to plan the project.
    #[serde(default)]
    pub(crate) plan_declined: bool,
}

impl Default for ProjectPrefs {
    fn default() -> Self {
        Self {
            drawer_open: true,
            nav_compact: false,
            drawer_width: shell::DRAWER_WIDTH,
            last_page: None,
            web_origins: BTreeMap::new(),
            panel_icons: BTreeMap::new(),
            settled_suggestions: BTreeSet::new(),
            plan_declined: false,
        }
    }
}

/// How the sidebar's file browser was left.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct FilesPrefs {
    /// How much of the sidebar's height it takes, from 0 to 1.
    pub(crate) share: f32,
    /// Whether it is folded down to its header.
    pub(crate) folded: bool,
}

impl Default for FilesPrefs {
    fn default() -> Self {
        Self {
            share: shell::FILES_SHARE,
            folded: false,
        }
    }
}

/// The preferences that survive a restart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Prefs {
    /// Light, dark, or following the system.
    pub(crate) appearance: Appearance,
    /// Whether a chime plays when long work finishes while the window is in
    /// the background. Off until the user turns it on.
    pub(crate) background_chime: bool,
    /// How loud the chime plays, from 0 (silent) to 1 (full).
    pub(crate) volume: f32,
    /// Whether the debug window is open.
    pub(crate) debug_window: bool,
    /// The nav's width, in points.
    pub(crate) nav_width: f32,
    /// How the nav's file browser was left.
    pub(crate) files: FilesPrefs,
    /// Each project's window, by the project's path.
    pub(crate) projects: BTreeMap<String, ProjectPrefs>,
    /// How much the window shows at once, from the desk the user picked.
    pub(crate) detail: DetailLevel,
    /// What the user wants to see while agents work.
    pub(crate) agents: AgentView,
    /// Whether the user chose to carry on without the task runner, so the
    /// start-up check does not ask for it. Cleared once it is ready.
    pub(crate) without_specialists: bool,
    /// Whether a desktop notification says when setting a project up
    /// finishes, or a task finishes, fails or needs the user, while
    /// PolyWright is in the background. On until the user turns it off.
    pub(crate) notify: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            appearance: Appearance::System,
            background_chime: false,
            volume: DEFAULT_VOLUME,
            debug_window: false,
            nav_width: shell::NAV_WIDTH,
            files: FilesPrefs::default(),
            projects: BTreeMap::new(),
            detail: DetailLevel::default(),
            agents: AgentView::default(),
            without_specialists: false,
            notify: true,
        }
    }
}

impl Prefs {
    /// The preferences saved in `storage`, or the defaults when there are
    /// none or they cannot be read.
    pub(crate) fn load(storage: Option<&dyn eframe::Storage>) -> Self {
        storage
            .and_then(|storage| eframe::get_value::<Self>(storage, PREFS_KEY))
            .unwrap_or_default()
            .sanitized()
    }

    /// Write the preferences to `storage`.
    pub(crate) fn save(&self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, PREFS_KEY, self);
    }

    /// The window state of the project at `path`, made on first use: with
    /// the drawer open or not as the user's detail level has it.
    pub(crate) fn project(&mut self, path: &str) -> &mut ProjectPrefs {
        let open = self.detail().drawer_open_by_default();
        self.projects
            .entry(path.to_string())
            .or_insert_with(|| ProjectPrefs {
                drawer_open: open,
                ..ProjectPrefs::default()
            })
    }

    /// How much the window shows, from the user's answers.
    pub(crate) fn detail(&self) -> Detail {
        Detail {
            level: self.detail,
            agents: self.agents,
        }
    }

    /// The same preferences with every number forced into its range, so a
    /// hand-edited or corrupted file can never blast the speakers or hide a
    /// panel.
    fn sanitized(mut self) -> Self {
        self.volume = clamp_or(self.volume, 0.0, 1.0, DEFAULT_VOLUME);
        self.nav_width = clamp_or(
            self.nav_width,
            shell::NAV_MIN,
            shell::NAV_MAX,
            shell::NAV_WIDTH,
        );
        self.files.share = clamp_or(
            self.files.share,
            shell::FILES_SHARE_MIN,
            shell::FILES_SHARE_MAX,
            shell::FILES_SHARE,
        );
        for project in self.projects.values_mut() {
            project.drawer_width = clamp_or(
                project.drawer_width,
                shell::DRAWER_MIN,
                shell::DRAWER_MAX,
                shell::DRAWER_WIDTH,
            );
        }
        self
    }
}

/// `value` clamped to `low..=high`, or `fallback` when it is not a number.
fn clamp_or(value: f32, low: f32, high: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(low, high)
    } else {
        fallback
    }
}

#[cfg(test)]
mod tests;
