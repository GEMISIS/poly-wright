//! The "Report a problem" dialog: what happened, in the user's words, and a
//! checklist of exactly what goes into the report, with sizes.
//!
//! It opens from About > Report a Bug, Help > Report a Bug…, the crash
//! prompt (with the crash already chosen) and a draft from the Project
//! Agent. The launcher lists what a report can hold
//! (`LauncherCommand::ListBundleItems`) and builds the zip from what the
//! user chose (`LauncherCommand::BuildBundle`); the dialog then offers to
//! open a prefilled GitHub issue (revealing the zip to drag in), to show the
//! zip in the file manager, or to copy the summary.
//!
//! Sensitive things are never chosen by default. A task's run is marked as
//! holding the agent's work and messages; a conversation is drawn in the
//! warning tone and needs a confirmation before it can be included.
//! Unchecked always means left out.
//!
//! [`view`] draws the dialog, and [`crash`] the prompt a launch after a
//! crash shows.

pub(crate) mod crash;
pub(crate) mod view;

use std::path::PathBuf;

use polywright_core::TaskId;
use polywright_core::diagnostics::{
    BugDraft, BundleItem, BundleItemKind, BundleRequest, BundleResult,
};
use polywright_core::launcher::LauncherCommand;

pub(crate) use view::show;

/// The dialog's width, in points.
pub(crate) const WIDTH: f32 = 600.0;

/// What the close control is called.
pub(crate) const CLOSE: &str = "Close Report a problem";

/// The dialog's title.
pub(crate) const TITLE: &str = "Report a problem";

/// What the create button says.
pub(crate) const CREATE: &str = "Create report";

/// What the issue button says.
pub(crate) const OPEN_ISSUE: &str = "Open GitHub issue";

/// What the copy button says.
pub(crate) const COPY_SUMMARY: &str = "Copy summary";

/// What the copy button says once it has copied.
pub(crate) const COPIED: &str = "Copied";

/// The issue's title when the user gave none and wrote nothing.
pub(crate) const UNTITLED: &str = "Problem report";

/// The most characters of the description an untitled issue takes as its
/// title.
pub(crate) const MAX_TITLE: usize = 80;

/// One line of the "What to include" checklist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row {
    /// What it is.
    pub(crate) item: BundleItem,
    /// Whether it goes in.
    pub(crate) chosen: bool,
}

/// Where the dialog stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Stage {
    /// The user is describing the problem and choosing what goes in.
    Choosing,
    /// The launcher is building the report.
    Building,
    /// The report is ready.
    Done(BundleResult),
    /// It could not be made, for this reason in plain words.
    Failed(String),
}

/// The dialog's state, while it is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Report {
    /// The project window it was opened from, if any.
    pub(crate) project: Option<PathBuf>,
    /// What happened, in the user's words.
    pub(crate) description: String,
    /// The issue's title; may be empty.
    pub(crate) title: String,
    /// The checklist, once the launcher has listed it.
    pub(crate) rows: Option<Vec<Row>>,
    /// Where it stands.
    pub(crate) stage: Stage,
    /// The crash reports to choose once the list arrives, by id.
    crashes: Vec<String>,
    /// The tasks whose runs to choose once the list arrives.
    runs: Vec<TaskId>,
    /// The conversation waiting for the user to confirm including it, by
    /// its row.
    pub(crate) confirming: Option<usize>,
    /// Whether the summary was copied, which the button says.
    pub(crate) copied: bool,
}

impl Report {
    /// The dialog for a window on `project`, with the crash reports
    /// `crashes` to choose, and the command that lists what can go in.
    pub(crate) fn new(project: Option<PathBuf>, crashes: Vec<String>) -> (Self, LauncherCommand) {
        let list = LauncherCommand::ListBundleItems {
            project: project.clone(),
        };
        let report = Self {
            project,
            description: String::new(),
            title: String::new(),
            rows: None,
            stage: Stage::Choosing,
            crashes,
            runs: Vec::new(),
            confirming: None,
            copied: false,
        };
        (report, list)
    }

    /// The dialog with the Project Agent's `draft` filled in: its title and
    /// description, and its tasks' runs chosen.
    pub(crate) fn drafted(project: Option<PathBuf>, draft: BugDraft) -> (Self, LauncherCommand) {
        let (mut report, list) = Self::new(project, Vec::new());
        report.title = draft.title;
        report.description = draft.description;
        report.runs = draft.runs;
        (report, list)
    }

    /// The launcher listed what can go in: start from its defaults, plus
    /// what the dialog was opened to include. A conversation is never
    /// chosen here.
    pub(crate) fn listed(&mut self, items: Vec<BundleItem>) {
        let rows = items
            .into_iter()
            .map(|item| {
                let preset = match &item.kind {
                    BundleItemKind::CrashReport(id) => self.crashes.contains(id),
                    BundleItemKind::Run {
                        task: Some(task), ..
                    } => self.runs.contains(task),
                    _ => false,
                };
                let chosen = !item.kind.is_conversation() && (item.selected_by_default || preset);
                Row { item, chosen }
            })
            .collect();
        self.rows = Some(rows);
    }

    /// The rows chosen, in order.
    pub(crate) fn chosen(&self) -> Vec<&Row> {
        self.rows
            .iter()
            .flatten()
            .filter(|row| row.chosen)
            .collect()
    }

    /// About how many bytes the chosen rows add, counting only those whose
    /// size is known.
    pub(crate) fn chosen_bytes(&self) -> u64 {
        self.chosen()
            .iter()
            .filter_map(|row| row.item.size_bytes)
            .sum()
    }

    /// Whether the report can be made now: the list is in, something is
    /// chosen, and nothing is being made.
    pub(crate) fn can_create(&self) -> bool {
        !self.chosen().is_empty() && matches!(self.stage, Stage::Choosing | Stage::Failed(_))
    }

    /// Start making the report, at the window's `display_scale`: the
    /// command for the launcher.
    pub(crate) fn create(&mut self, display_scale: String) -> LauncherCommand {
        self.stage = Stage::Building;
        self.confirming = None;
        let items = self
            .chosen()
            .iter()
            .map(|row| row.item.kind.clone())
            .collect();
        LauncherCommand::BuildBundle(BundleRequest {
            project: self.project.clone(),
            items,
            title: self.title.trim().to_string(),
            description: self.description.trim().to_string(),
            display_scale: Some(display_scale),
        })
    }

    /// The launcher finished making the report. Returns the commands that
    /// follow: a crash report that went in is not offered again.
    pub(crate) fn built(&mut self, result: Result<BundleResult, String>) -> Vec<LauncherCommand> {
        match result {
            Ok(result) => {
                let dismissed = self
                    .chosen()
                    .iter()
                    .filter_map(|row| match &row.item.kind {
                        BundleItemKind::CrashReport(id) => {
                            Some(LauncherCommand::DismissCrash(id.clone()))
                        }
                        _ => None,
                    })
                    .collect();
                self.stage = Stage::Done(result);
                dismissed
            }
            Err(message) => {
                self.stage = Stage::Failed(message);
                Vec::new()
            }
        }
    }

    /// The issue's title: the one given, else the description's first line,
    /// cut short, else [`UNTITLED`].
    pub(crate) fn issue_title(&self) -> String {
        let given = self.title.trim();
        let first = self
            .description
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty());
        match (given, first) {
            ("", Some(line)) => crate::format::truncate_end(line, MAX_TITLE),
            ("", None) => UNTITLED.to_string(),
            (given, _) => given.to_string(),
        }
    }
}

/// `bytes` in words: "512 bytes", "12 KB", "1.4 MB".
pub(crate) fn size_text(bytes: u64) -> String {
    const KB: u64 = 1_000;
    const MB: u64 = 1_000_000;
    if bytes < KB {
        format!("{bytes} bytes")
    } else if bytes < MB {
        format!("{} KB", bytes.div_ceil(KB))
    } else {
        let tenths = bytes.div_ceil(MB / 10);
        format!("{}.{} MB", tenths / 10, tenths % 10)
    }
}

/// The window's display scale as a report says it, such as "2" or "1.5".
pub(crate) fn scale_text(pixels_per_point: f32) -> String {
    format!("{}", (pixels_per_point * 100.0).round() / 100.0)
}

#[cfg(test)]
pub(crate) mod tests;
