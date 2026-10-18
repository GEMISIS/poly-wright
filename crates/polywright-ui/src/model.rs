//! The shell's state, and the pure reducer that applies the worker's events
//! and the UI's own commands to it.
//!
//! Nothing here draws or does I/O, so every rule about what the user sees and
//! hears is unit-tested directly.

use polywright_core::{Command, Event, ProjectSummary};

use crate::activity::Activities;
use crate::widgets::Feedback;

/// Where the project summary is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SummaryState {
    /// Asked for; the worker is reading the folder.
    Loading,
    /// Read.
    Loaded(ProjectSummary),
    /// It could not be read, for this reason.
    Failed(String),
}

/// What the shell knows.
#[derive(Debug)]
pub(crate) struct Model {
    /// The project summary.
    pub(crate) summary: SummaryState,
    /// Work in flight and recently finished.
    pub(crate) activities: Activities,
}

/// What the shell says when the worker has gone away.
pub(crate) const WORKER_STOPPED: &str = "PolyWright's background worker has stopped, so the \
    project cannot be read. Restart PolyWright to try again.";

impl Default for Model {
    fn default() -> Self {
        Self {
            summary: SummaryState::Loading,
            activities: Activities::default(),
        }
    }
}

impl Model {
    /// Apply one event from the worker, received at `now`, queueing any cue
    /// it deserves.
    pub(crate) fn apply(&mut self, event: Event, now: f64, feedback: &mut Feedback) {
        match event {
            Event::ActivityStarted {
                id,
                label,
                kind,
                cancellable,
            } => self.activities.start(id, label, kind, cancellable, now),
            Event::ActivityFinished { id, outcome } => {
                if let Some(cue) = self.activities.finish(id, outcome, now) {
                    feedback.push(cue);
                }
            }
            Event::SummaryLoaded(Ok(summary)) => self.summary = SummaryState::Loaded(summary),
            Event::SummaryLoaded(Err(message)) => self.summary = SummaryState::Failed(message),
            _ => {}
        }
    }

    /// Show the pending state of `command` at once, before the worker answers.
    pub(crate) fn sent(&mut self, command: &Command) {
        match command {
            Command::LoadSummary => self.summary = SummaryState::Loading,
            Command::Cancel(id) => {
                self.activities.request_cancel(*id);
            }
            _ => {}
        }
    }

    /// Undo the pending state of `command`: the worker has stopped and will
    /// never answer it.
    pub(crate) fn send_failed(&mut self, command: &Command) {
        match command {
            Command::LoadSummary => self.summary = SummaryState::Failed(WORKER_STOPPED.to_string()),
            Command::Cancel(id) => self.activities.cancel_failed(*id),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
