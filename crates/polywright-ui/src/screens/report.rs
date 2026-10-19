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
//! When the task runner can reach GitHub, a project window's dialog files
//! the issue itself instead: it builds the report, shows the exact title
//! and body that would be filed (filing is a one-way door), and only then
//! sends `Command::FileBugReport`. A refusal falls back to the browser,
//! with a plain note; a filed issue is shown with a link to it.
//!
//! Sensitive things are never chosen by default. A task's run is marked as
//! holding the agent's work and messages; a conversation is drawn in the
//! warning tone and needs a confirmation before it can be included. When
//! the Project Agent's draft proposes the conversation, it starts chosen
//! under a warning banner with a one-click way out. Unchecked always means
//! left out.
//!
//! [`view`] draws the dialog, [`filing`] its GitHub stages, and [`crash`]
//! the prompt a launch after a crash shows.

pub(crate) mod crash;
pub(crate) mod filing;
pub(crate) mod view;

use std::path::{Path, PathBuf};

use polywright_core::diagnostics::{
    BugDraft, BundleFile, BundleItem, BundleItemKind, BundleRequest, BundleResult, issue_body,
};
use polywright_core::launcher::LauncherCommand;
use polywright_core::{Command, ConversationId, TaskId};

pub(crate) use view::show;

/// The dialog's width, in points.
pub(crate) const WIDTH: f32 = 600.0;

/// What the close control is called.
pub(crate) const CLOSE: &str = "Close Report a problem";

/// The dialog's title.
pub(crate) const TITLE: &str = "Report a problem";

/// What the create button says.
pub(crate) const CREATE: &str = "Create report";

/// What the create button says when the report is filed from PolyWright.
pub(crate) const FILE_ON_GITHUB: &str = "File on GitHub";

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
    /// The report is ready, to attach to an issue in the browser.
    Done(BundleResult),
    /// It could not be made, for this reason in plain words.
    Failed(String),
    /// The report is ready to file from PolyWright: the user checks the
    /// exact title and body first.
    Review(BundleResult),
    /// The report is being filed on GitHub.
    Filing(BundleResult),
    /// The issue was filed, at this address.
    Filed(String),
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
    /// The conversation the Project Agent proposed including, when it did:
    /// its id, or `None` for the newest one listed.
    pub(crate) proposed: Option<Option<ConversationId>>,
    /// The conversation waiting for the user to confirm including it, by
    /// its row.
    pub(crate) confirming: Option<usize>,
    /// Whether the summary was copied, which the button says.
    pub(crate) copied: bool,
    /// Whether the task runner can reach GitHub, so the report is filed
    /// from PolyWright. The shell keeps it current.
    pub(crate) github: bool,
    /// What is filed: set as the report is made to be filed.
    pub(crate) draft: Option<BugDraft>,
    /// The built report's text files, as the bug filer reads them.
    pub(crate) files: Option<Vec<BundleFile>>,
    /// Why filing from PolyWright did not happen, shown over the browser
    /// way.
    pub(crate) note: Option<String>,
    /// The last issue filed before this one was sent, so only a new one
    /// counts as this report's.
    pub(crate) filed_before: Option<String>,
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
            proposed: None,
            confirming: None,
            copied: false,
            github: false,
            draft: None,
            files: None,
            note: None,
            filed_before: None,
        };
        (report, list)
    }

    /// The dialog with the Project Agent's `draft` filled in: its title and
    /// description, its tasks' runs chosen, and, when it proposes the
    /// conversation, `conversation` (the open one) chosen under a warning.
    pub(crate) fn drafted(
        project: Option<PathBuf>,
        draft: BugDraft,
        conversation: Option<ConversationId>,
    ) -> (Self, LauncherCommand) {
        let (mut report, list) = Self::new(project, Vec::new());
        report.title = draft.title;
        report.description = draft.description;
        report.runs = draft.runs;
        report.proposed = draft.include_conversation.then_some(conversation);
        (report, list)
    }

    /// The launcher listed what can go in: start from its defaults, plus
    /// what the dialog was opened to include. A conversation is chosen here
    /// only when the Project Agent proposed it.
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
        self.exclude_conversation(false);
    }

    /// The row of the conversation the Project Agent proposed, if it did:
    /// the one it named, else the newest listed.
    fn proposed_row(&self) -> Option<usize> {
        let wanted = self.proposed.as_ref()?;
        let rows = self.rows.as_ref()?;
        let id_of = |row: &Row| match &row.item.kind {
            BundleItemKind::Conversation { id, .. } => Some(id.clone()),
            _ => None,
        };
        let named = wanted.as_ref().and_then(|wanted| {
            rows.iter()
                .position(|row| id_of(row).as_ref() == Some(wanted))
        });
        named.or_else(|| rows.iter().position(|row| id_of(row).is_some()))
    }

    /// Leave the proposed conversation out (`exclude`), or put it back in:
    /// the banner's toggle. Excluding leaves every conversation out.
    pub(crate) fn exclude_conversation(&mut self, exclude: bool) {
        let proposed = self.proposed_row();
        for (index, row) in self.rows.iter_mut().flatten().enumerate() {
            if row.item.kind.is_conversation() {
                row.chosen = !exclude && proposed == Some(index);
            }
        }
    }

    /// Whether any conversation goes in.
    pub(crate) fn conversation_included(&self) -> bool {
        self.chosen()
            .iter()
            .any(|row| row.item.kind.is_conversation())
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

    /// Whether the report will be filed from PolyWright rather than in the
    /// browser: the task runner can reach GitHub, and a project is open.
    pub(crate) fn files_on_github(&self) -> bool {
        self.github && self.project.is_some()
    }

    /// Start making the report, at the window's `display_scale`: the
    /// command for the launcher. A report to be filed keeps its draft:
    /// exactly what the user chose.
    pub(crate) fn create(&mut self, display_scale: String) -> LauncherCommand {
        self.stage = Stage::Building;
        self.confirming = None;
        self.note = None;
        self.files = None;
        let chosen = self.chosen();
        let items = chosen.iter().map(|row| row.item.kind.clone()).collect();
        let runs = chosen
            .iter()
            .filter_map(|row| match &row.item.kind {
                BundleItemKind::Run { task, .. } => task.clone(),
                _ => None,
            })
            .collect();
        let draft = BugDraft {
            title: self.issue_title(),
            description: self.description.trim().to_string(),
            include_conversation: self.conversation_included(),
            runs,
        };
        self.draft = self.files_on_github().then_some(draft);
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
                self.stage = match self.draft {
                    Some(_) => Stage::Review(result),
                    None => Stage::Done(result),
                };
                dismissed
            }
            Err(message) => {
                self.stage = Stage::Failed(message);
                Vec::new()
            }
        }
    }

    /// The launcher read back the text files of the report at `path`.
    pub(crate) fn files_read(&mut self, path: &Path, files: Vec<BundleFile>) {
        let ours = match &self.stage {
            Stage::Review(bundle) | Stage::Done(bundle) => bundle.path == path,
            _ => false,
        };
        if ours {
            self.files = Some(files);
        }
    }

    /// The exact title and body that would be filed, once the report's
    /// files are in: `diagnostics::issue_body`, as the filer makes it.
    pub(crate) fn preview(&self) -> Option<(String, String)> {
        let (Stage::Review(bundle), Some(draft), Some(files)) =
            (&self.stage, &self.draft, &self.files)
        else {
            return None;
        };
        Some((draft.title.clone(), issue_body(draft, bundle, files)))
    }

    /// The user confirmed what they saw: the command that files it.
    pub(crate) fn file(&mut self) -> Option<Command> {
        let (Stage::Review(bundle), Some(draft), Some(_)) = (&self.stage, &self.draft, &self.files)
        else {
            return None;
        };
        let command = Command::FileBugReport {
            draft: draft.clone(),
            bundle: bundle.clone(),
        };
        self.stage = Stage::Filing(bundle.clone());
        Some(command)
    }

    /// Attach the report in the browser instead of filing it here, with
    /// `note` saying why, when PolyWright could not.
    pub(crate) fn in_browser(&mut self, note: Option<String>) {
        if let Stage::Review(bundle) | Stage::Filing(bundle) = &self.stage {
            self.stage = Stage::Done(bundle.clone());
            self.note = note;
        }
    }

    /// What the project's model says about filing, applied while this
    /// report is being filed: a refusal falls back to the browser, and a
    /// newly filed issue is this report's. Otherwise, the issue filed last
    /// is remembered, so an old one never counts as this report's.
    pub(crate) fn filing_news(&mut self, refusal: Option<&String>, filed: Option<&String>) {
        if !matches!(self.stage, Stage::Filing(_)) {
            self.filed_before = filed.cloned();
            return;
        }
        if let Some(message) = refusal {
            self.in_browser(Some(message.clone()));
        } else if let Some(url) = filed.filter(|url| self.filed_before.as_ref() != Some(*url)) {
            self.stage = Stage::Filed(url.clone());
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
