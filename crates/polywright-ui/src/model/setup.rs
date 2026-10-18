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
    /// A report arrived: everything waiting on one is settled.
    pub(crate) fn loaded(&mut self, report: SetupReport) {
        *self = Self {
            report: Some(report),
            ..Self::default()
        };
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
            what: "No API key",
            detail: report.credentials.detail.clone(),
        });
    }
    match &report.backend {
        BackendStatus::NotInstalled { hint } => missing.push(Missing {
            what: "Leviath is not installed",
            detail: hint.clone(),
        }),
        BackendStatus::NeedsAttention { problem, remedy } => missing.push(Missing {
            what: "Leviath needs attention",
            detail: format!("{problem} {remedy}"),
        }),
        BackendStatus::Unknown | BackendStatus::Ready { .. } => {}
    }
    if !report.git_repo {
        missing.push(Missing {
            what: "Not a git repository",
            detail: "Specialists work on task branches, so the folder needs git.".to_string(),
        });
    }
    missing
}

#[cfg(test)]
mod tests;
