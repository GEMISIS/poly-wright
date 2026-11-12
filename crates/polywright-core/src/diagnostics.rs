//! Bug reports and crash reports: what a report can hold, what the user
//! chose to put in it, what came out, and what a crash left behind.
//!
//! Filing a bug report should be trivial, and nothing sensitive should go
//! into one by accident. The user picks exactly what a report holds from
//! the [`BundleItem`]s the launcher lists (`LauncherCommand::ListBundleItems`);
//! the launcher builds a zip from the chosen [`BundleItemKind`]s
//! (`LauncherCommand::BuildBundle`) and answers with a [`BundleResult`].
//! Every text file that goes into a bundle passes through a [`Redactor`]
//! first, and a conversation is only ever included when the user opted into
//! it, item by item.
//!
//! A crash leaves a [`CrashReport`] in the log folder's `crashes/` folder,
//! written by the panic hook, or on the next launch for a session that
//! ended without a clean exit. The next launch offers to report it
//! (`LauncherCommand::LoadCrashes`), until the user dismisses it
//! (`LauncherCommand::DismissCrash`).
//!
//! The Project Agent can draft a report too ([`BugDraft`]), and file one
//! where the user's task runner can reach GitHub
//! (`Command::FileBugReport`).

use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::{ConversationId, TaskId};

mod issue;
mod redact;

pub use issue::{
    BundleFile, CONVERSATIONS_DIR, EXCERPT_CUT, GIST_LINE, GIST_URL, ISSUE_PREFIX, LOCAL_LINE,
    MAX_EXCERPT, MAX_GIST, MAX_ISSUE_BODY, REPO_NAME, REPO_OWNER, closing_line, gist_files,
    is_conversation_file, is_issue_url, issue_body,
};
pub use redact::{MIN_SECRET, REDACTED, Redactor};

/// When something happened: the type every PolyWright record uses.
pub type Timestamp = DateTime<Utc>;

/// What a bug report can hold. The user chooses each one.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum BundleItemKind {
    /// The version, the build, the operating system, the architecture and
    /// the display scale.
    SystemInfo,
    /// PolyWright's own log, the last three days of it, redacted.
    AppLogs,
    /// One crash report, by its id ([`CrashReport::id`]).
    CrashReport(String),
    /// The user's PolyWright settings, redacted. Never a key: keys live in
    /// the system's credential store, which no bundle reads.
    Settings,
    /// The project's PolyWright configuration: `.polywright/project.toml`
    /// and `workspace.yaml`.
    ProjectConfig,
    /// The task runner's own diagnostics (`lev rage --about setup`).
    LeviathDiagnostics,
    /// One task's run on the task runner (`lev rage --run <run>
    /// --no-blobs`). It contains the agent's work and messages.
    Run {
        /// The task runner's id for the run.
        run: String,
        /// The task it ran, when PolyWright knows it.
        task: Option<TaskId>,
        /// The task's title.
        title: String,
    },
    /// One conversation with the Project Agent: what the user and the
    /// agent wrote. Never included without the user's explicit opt-in.
    Conversation {
        /// The conversation.
        id: ConversationId,
        /// What to call it, such as its first message.
        title: String,
    },
}

impl BundleItemKind {
    /// Whether this item holds what the user or an agent wrote: a run or a
    /// conversation, which the user must choose deliberately.
    pub fn is_sensitive(&self) -> bool {
        matches!(self, Self::Run { .. } | Self::Conversation { .. })
    }

    /// Whether this is a conversation, which is never chosen by default and
    /// needs a confirmation before it can be included.
    pub fn is_conversation(&self) -> bool {
        matches!(self, Self::Conversation { .. })
    }
}

impl BundleItem {
    /// Whether a report starts with this item chosen: when it is chosen by
    /// default, or is one of the crash reports (`crashes`) or the runs of
    /// the tasks (`runs`) the report was opened to include. Never a
    /// conversation, which needs the user's confirmation. The Report dialog
    /// and `polywright chat` both start from this, so the chat's report
    /// holds what the dialog's would before the user changes anything.
    pub fn starts_chosen(&self, crashes: &[String], runs: &[TaskId]) -> bool {
        let preset = match &self.kind {
            BundleItemKind::CrashReport(id) => crashes.contains(id),
            BundleItemKind::Run {
                task: Some(task), ..
            } => runs.contains(task),
            _ => false,
        };
        !self.kind.is_conversation() && (self.selected_by_default || preset)
    }
}

/// The tasks whose runs `kinds` holds, in order: what a draft filed with
/// a report built from `kinds` may say it includes.
pub fn runs_in(kinds: &[BundleItemKind]) -> Vec<TaskId> {
    kinds
        .iter()
        .filter_map(|kind| match kind {
            BundleItemKind::Run { task, .. } => task.clone(),
            _ => None,
        })
        .collect()
}

/// The crash reports `kinds` holds, by id: once a report holding them is
/// built, they are dismissed, so the same crash is not offered again.
pub fn crashes_in(kinds: &[BundleItemKind]) -> Vec<String> {
    kinds
        .iter()
        .filter_map(|kind| match kind {
            BundleItemKind::CrashReport(id) => Some(id.clone()),
            _ => None,
        })
        .collect()
}

/// One thing a report can hold, as the "What to include" list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BundleItem {
    /// What it is.
    pub kind: BundleItemKind,
    /// What the list calls it, such as "PolyWright logs".
    pub label: String,
    /// What it holds, in plain words.
    pub detail: String,
    /// About how many bytes it adds, when that is known before building;
    /// `None` for what the task runner produces.
    pub size_bytes: Option<u64>,
    /// Whether it holds what the user or an agent wrote, so the list marks
    /// it ([`BundleItemKind::is_sensitive`]).
    pub sensitive: bool,
    /// Whether the list starts with it chosen. Never for a run or a
    /// conversation.
    pub selected_by_default: bool,
}

/// What the user asked a report to hold.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BundleRequest {
    /// The project the report is about, if a project window asked.
    pub project: Option<PathBuf>,
    /// What to include, in the order chosen. Anything not here is left out.
    pub items: Vec<BundleItemKind>,
    /// The issue's title; may be empty.
    pub title: String,
    /// What happened, in the user's words.
    pub description: String,
    /// The window's display scale, such as "2", for the system info; only
    /// the window knows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_scale: Option<String>,
}

/// A report the launcher built.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BundleResult {
    /// The zip, `polywright-report-<timestamp>.zip`.
    pub path: PathBuf,
    /// A short Markdown summary for an issue's body: the description, the
    /// system info and an excerpt of what is inside, redacted.
    pub summary_markdown: String,
    /// What went in, as the list labels it.
    pub included: Vec<String>,
    /// What was left out, as the list labels it, with why when it could not
    /// be gathered.
    pub excluded: Vec<String>,
}

/// What a crash left behind: `<logs>/crashes/<id>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CrashReport {
    /// Its id, which is also its file's name without `.json`: the time it
    /// was written, such as `20261019T143012Z-4f2a`.
    pub id: String,
    /// When it happened, or when an unclean exit was found.
    pub at: Timestamp,
    /// The PolyWright version and build, such as `0.1.0 (development build)`.
    pub version: String,
    /// The operating system and architecture, such as `macos aarch64`.
    pub os: String,
    /// The panic's message, or [`UNCLEAN_EXIT`] for an exit that was not a
    /// panic.
    pub message: String,
    /// The backtrace, redacted; empty for an unclean exit.
    pub backtrace: String,
    /// Whether this is a session that ended without a clean exit (an abort,
    /// a kill, a power cut) rather than a panic.
    pub unclean_exit: bool,
    /// Whether PolyWright caught the panic and kept going: a bug in one
    /// piece of background work, which failed just that
    /// ([`crate::contain`]), rather than a crash.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub contained: bool,
    /// The thread that panicked, such as `main`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    /// Where it panicked, such as `crates/polywright/src/run.rs:12:5`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    /// The log's last lines before it happened, redacted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub log_tail: Vec<String>,
}

/// What a [`CrashReport`] says of a session that ended without a clean
/// exit and without a panic.
pub const UNCLEAN_EXIT: &str = "PolyWright closed unexpectedly";

/// A bug report the Project Agent drafted from what it knows, for the user
/// to check in the Report dialog before anything is filed.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BugDraft {
    /// The issue's title.
    pub title: String,
    /// What happened, with steps, what was expected and what happened
    /// instead.
    pub description: String,
    /// Whether the agent proposes including the conversation. The dialog
    /// shows it chosen, with a warning and a one-click way out.
    #[serde(default)]
    pub include_conversation: bool,
    /// The tasks whose runs the agent proposes including.
    #[serde(default)]
    pub runs: Vec<TaskId>,
}

/// Where a report's issue is filed.
pub const ISSUES_URL: &str = "https://github.com/GEMISIS/poly-wright/issues/new";

/// The longest issue URL [`issue_url`] makes. Browsers and GitHub accept
/// about 8 KB; this leaves room.
pub const MAX_ISSUE_URL: usize = 7_500;

/// The most characters of a title [`issue_url`] keeps.
pub const MAX_ISSUE_TITLE: usize = 200;

/// What a body cut short by [`issue_url`] ends with.
pub const TRUNCATED: &str = "\n\n…(cut short; the attached report has the rest)";

/// A prefilled "new issue" URL for [`ISSUES_URL`] with `title` and `body`,
/// at most [`MAX_ISSUE_URL`] bytes: the body is cut short, and says so,
/// when it would not fit.
pub fn issue_url(title: &str, body: &str) -> String {
    let title: String = title.chars().take(MAX_ISSUE_TITLE).collect();
    let make = |body: &str| {
        format!(
            "{ISSUES_URL}?title={}&body={}",
            percent_encode(&title),
            percent_encode(body)
        )
    };
    let full = make(body);
    if full.len() <= MAX_ISSUE_URL {
        return full;
    }
    // Where each character starts: the places the body can be cut.
    let ends: Vec<usize> = body.char_indices().map(|(at, _)| at).collect();
    // The longest prefix that fits, found by halving. The whole body does
    // not fit, so the last cut is before its last character.
    let (mut low, mut high) = (0, ends.len() - 1);
    while low < high {
        let mid = (low + high).div_ceil(2);
        let cut = format!("{}{TRUNCATED}", body.get(..ends[mid]).unwrap_or_default());
        if make(&cut).len() <= MAX_ISSUE_URL {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    make(&format!(
        "{}{TRUNCATED}",
        body.get(..ends[low]).unwrap_or_default()
    ))
}

/// `text` with every byte but the unreserved ones (letters, digits, `-`,
/// `.`, `_`, `~`) written as `%XX`, for a URL's query.
pub fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests;
