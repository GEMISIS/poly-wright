//! What PolyWright needs to be ready, as the worker last reported it, and
//! the setup changes the user is waiting on.

mod agents;
mod providers;

use std::collections::BTreeMap;

use polywright_core::setup::{BackendStatus, SetupReport};

pub(crate) use agents::AgentsInLeviath;

pub(crate) use providers::{
    KEY_NOT_FOUND, NoteKind, ProviderNote, ProviderPending, SIGN_IN_NOT_SEEN, STOPPED_WAITING,
};

/// What the shell knows about setup.
#[derive(Debug, Default)]
pub(crate) struct SetupState {
    /// The last report, once one has arrived.
    pub(crate) report: Option<SetupReport>,
    /// Whether a report was asked for and has not arrived.
    pub(crate) loading: bool,
    /// Whether a settings change (autonomy, model) waits for the worker to
    /// report it saved.
    pub(crate) saving: bool,
    /// What each provider waits on, by its id. Only that provider's
    /// command ends it: its [`Event::ProviderDone`](polywright_core::Event::ProviderDone)
    /// or a refusal about it, never another report.
    pub(crate) providers: BTreeMap<String, ProviderPending>,
    /// What to tell the user about each provider, by its id, until they
    /// act on it again.
    pub(crate) notes: BTreeMap<String, ProviderNote>,
    /// Whether `.polywright/` is being created.
    pub(crate) initializing_state: bool,
    /// Whether the project is being made a git repository.
    pub(crate) initializing_git: bool,
    /// Why the last settings or setup command was refused, until the user
    /// sends another.
    pub(crate) refusal: Option<String>,
    /// Whether that refusal ended a pending `.polywright/` set-up, so the
    /// consent banner shows it as well as Settings.
    pub(crate) state_refused: bool,
    /// PolyWright's built-in agents in Leviath, once the user checked.
    pub(crate) agents: AgentsInLeviath,
    /// How long each media model's sound or clip can run, once Models &
    /// media asked.
    pub(crate) media_limits: Option<MediaLimits>,
}

/// How long each media model's sound or clip can run, as the worker said.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct MediaLimits {
    /// A row per model.
    pub(crate) rows: Vec<polywright_core::capability::limits::MediaLimit>,
    /// Whether the user agreed to web research, which looking one up needs.
    pub(crate) web_research: bool,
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
    /// A report arrived: the settings changes waiting on one are settled.
    /// What each provider waits on is not: only its own command ends it. A
    /// note asking to check again goes once the report shows its provider
    /// connected. A refusal stays on show, since the worker sends a fresh
    /// report after one.
    pub(crate) fn loaded(&mut self, report: SetupReport) {
        let mut notes = std::mem::take(&mut self.notes);
        notes.retain(|id, note| {
            note.kind != NoteKind::CheckAgain || !providers::connected_in(&report, id)
        });
        *self = Self {
            report: Some(report),
            providers: std::mem::take(&mut self.providers),
            notes,
            refusal: self.refusal.take(),
            state_refused: self.state_refused,
            agents: std::mem::take(&mut self.agents),
            ..Self::default()
        };
    }

    /// A settings or setup command was refused: nothing waits on it any
    /// more, and the reason shows until the user tries again.
    pub(crate) fn refused(&mut self, message: String) {
        self.state_refused = self.initializing_state;
        self.loading = false;
        self.saving = false;
        self.initializing_state = false;
        self.initializing_git = false;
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
        let mut agents = std::mem::take(&mut self.agents);
        agents.worker_stopped();
        *self = Self {
            report,
            agents,
            ..Self::default()
        };
    }
}

/// Everything `report` says is missing, in the order to fix it.
pub(crate) fn missing(report: &SetupReport) -> Vec<Missing> {
    let mut missing = Vec::new();
    if !report.connected {
        missing.push(Missing {
            what: "Connect a model so the Project Agent can talk with you.",
            detail: polywright_core::providers::connect_sentence(),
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
        // With nothing connected, connecting a model above is the remedy.
        BackendStatus::NeedsProvider { problem, remedy } if report.connected => {
            missing.push(Missing {
                what: "The task runner needs a provider before specialists can work.",
                detail: format!("{problem} {remedy}"),
            });
        }
        BackendStatus::NeedsProvider { .. } => {}
        BackendStatus::Unknown | BackendStatus::Ready { .. } => {}
    }
    // Git is never missing: tasks land without it, and History undoes each.
    missing
}

/// What the version control row says of the folder, in a sentence: the
/// worker's note when it has one, such as the folder being inside another
/// repository.
pub(crate) fn git_detail(report: &SetupReport) -> String {
    match &report.git_note {
        Some(note) => note.clone(),
        None => GIT_OPTIONAL.to_string(),
    }
}

/// What the version control row says of a folder that is not a repository.
pub(crate) const GIT_OPTIONAL: &str = "Tasks land in the folder without git, and History undoes \
    each one; a repository adds commits you can share.";

/// What setup says while the task runner has not been checked yet.
pub(crate) const CHECKING_BACKEND: &str = "Checking the task runner…";

/// Whether the report still waits for the task runner to be checked: the
/// worker reports the cheap checks at once and the runner's state after it.
pub(crate) fn checking_backend(report: &SetupReport) -> bool {
    report.backend == BackendStatus::Unknown
}

#[cfg(test)]
mod tests;
