//! What PolyWright needs to be ready, as the worker last reported it, and
//! the setup changes the user is waiting on.

use std::collections::BTreeMap;

use polywright_core::setup::{BackendStatus, ProviderCredential, SetupReport};

/// What the user is waiting on for one provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProviderPending {
    /// Its key is being stored.
    SavingKey,
    /// The user is signing in, in the browser.
    SigningIn,
    /// Its key or sign-in is being forgotten.
    Forgetting,
    /// It is becoming the provider the Project Agent runs on.
    MakingDefault,
    /// It is being added to Leviath's provider preference.
    Preferring,
}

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
    /// What each provider waits on, by its id.
    pub(crate) providers: BTreeMap<String, ProviderPending>,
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
    /// A report arrived: everything waiting on one is settled, except a
    /// sign-in the report does not show granted yet, which waits for the
    /// grant or a refusal. A refusal stays on show, since the worker sends
    /// a fresh report after one.
    pub(crate) fn loaded(&mut self, report: SetupReport) {
        let mut providers = std::mem::take(&mut self.providers);
        providers.retain(|id, pending| {
            *pending == ProviderPending::SigningIn && !signed_in(&report, id)
        });
        *self = Self {
            report: Some(report),
            providers,
            refusal: self.refusal.take(),
            state_refused: self.state_refused,
            ..Self::default()
        };
    }

    /// `provider` now waits on `pending`.
    pub(crate) fn wait_on(&mut self, provider: &str, pending: ProviderPending) {
        self.providers.insert(provider.to_string(), pending);
    }

    /// What `provider` waits on, if anything.
    pub(crate) fn pending(&self, provider: &str) -> Option<ProviderPending> {
        self.providers.get(provider).copied()
    }

    /// A settings or setup command was refused: nothing waits on it any
    /// more, and the reason shows until the user tries again.
    pub(crate) fn refused(&mut self, message: String) {
        self.state_refused = self.initializing_state;
        self.loading = false;
        self.saving = false;
        self.providers.clear();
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
        *self = Self {
            report,
            ..Self::default()
        };
    }
}

/// Whether `report` shows `provider` signed in.
fn signed_in(report: &SetupReport, provider: &str) -> bool {
    report
        .providers
        .iter()
        .any(|row| row.id == provider && matches!(row.state, ProviderCredential::Grant { .. }))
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
