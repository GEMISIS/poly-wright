//! What PolyWright needs to be ready, as the worker last reported it, and
//! the setup changes the user is waiting on.

use polywright_core::setup::{BackendStatus, SetupReport};

/// What the shell knows about setup.
#[derive(Debug, Default)]
pub(crate) struct SetupState {
    /// The last report, once one has arrived.
    pub(crate) report: Option<SetupReport>,
    /// Whether a report was asked for and has not arrived.
    pub(crate) loading: bool,
    /// Whether a settings change (autonomy, model, credential source) waits
    /// for the worker to report it saved.
    pub(crate) saving: bool,
    /// Whether an API key is being stored.
    pub(crate) saving_key: bool,
    /// Whether `.polywright/` is being created.
    pub(crate) initializing_state: bool,
    /// Whether the project is being made a git repository.
    pub(crate) initializing_git: bool,
    /// Whether Meta is being added to Leviath's provider preference.
    pub(crate) preferring_meta: bool,
    /// Why the last settings or setup command was refused, until the user
    /// sends another.
    pub(crate) refusal: Option<String>,
    /// Whether that refusal ended a pending `.polywright/` set-up, so the
    /// consent banner shows it as well as Settings.
    pub(crate) state_refused: bool,
}

/// One thing setup is missing, as the setup banner lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Missing {
    /// What is missing, in a few words.
    pub(crate) what: &'static str,
    /// What it means or what to do, in a sentence.
    pub(crate) detail: String,
}

impl SetupState {
    /// A report arrived: everything waiting on one is settled. A refusal
    /// stays on show, since the worker sends a fresh report after one.
    pub(crate) fn loaded(&mut self, report: SetupReport) {
        *self = Self {
            report: Some(report),
            refusal: self.refusal.take(),
            state_refused: self.state_refused,
            ..Self::default()
        };
    }

    /// A settings or setup command was refused: nothing waits on it any
    /// more, and the reason shows until the user tries again.
    pub(crate) fn refused(&mut self, message: String) {
        self.state_refused = self.initializing_state;
        self.loading = false;
        self.saving = false;
        self.saving_key = false;
        self.initializing_state = false;
        self.initializing_git = false;
        self.preferring_meta = false;
        self.refusal = Some(message);
    }

    /// The user sent another settings command: the last refusal is old news.
    pub(crate) fn clear_refusal(&mut self) {
        self.refusal = None;
        self.state_refused = false;
    }

    /// `.polywright/` now exists.
    pub(crate) fn state_ready(&mut self) {
        self.initializing_state = false;
        if let Some(report) = self.report.as_mut() {
            report.project_state = true;
        }
    }

    /// Forget everything waiting on the worker, which has stopped.
    pub(crate) fn worker_stopped(&mut self) {
        let report = self.report.take();
        *self = Self {
            report,
            ..Self::default()
        };
    }
}

/// Everything `report` says is missing, in the order to fix it.
pub(crate) fn missing(report: &SetupReport) -> Vec<Missing> {
    let mut missing = Vec::new();
    if report.credentials.found.is_none() {
        missing.push(Missing {
            what: "Connect a model so the Project Agent can talk with you.",
            detail: report.credentials.detail.clone(),
        });
    }
    match &report.backend {
        BackendStatus::NotInstalled { hint } => missing.push(Missing {
            what: "Install the task runner so specialists can make changes.",
            detail: hint.clone(),
        }),
        BackendStatus::NeedsAttention { problem, remedy } => missing.push(Missing {
            what: "The task runner needs attention before specialists can work.",
            detail: format!("{problem} {remedy}"),
        }),
        BackendStatus::Unknown | BackendStatus::Ready { .. } => {}
    }
    if !report.git_repo {
        missing.push(Missing {
            what: "Make this folder a git repository so every change stays reversible.",
            detail: git_detail(report),
        });
    }
    missing
}

/// Why the folder needs git, in a sentence: the worker's note when it has
/// one, such as the folder being inside another repository.
pub(crate) fn git_detail(report: &SetupReport) -> String {
    match &report.git_note {
        Some(note) => note.clone(),
        None => GIT_NEEDED.to_string(),
    }
}

/// Why a folder that is not a repository needs one.
pub(crate) const GIT_NEEDED: &str = "Specialists work on task branches, so the folder needs git.";

/// What setup says while the task runner has not been checked yet.
pub(crate) const CHECKING_BACKEND: &str = "Checking the task runner…";

/// Whether the report still waits for the task runner to be checked: the
/// worker reports the cheap checks at once and the runner's state after it.
pub(crate) fn checking_backend(report: &SetupReport) -> bool {
    report.backend == BackendStatus::Unknown
}

#[cfg(test)]
mod tests;
