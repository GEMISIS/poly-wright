//! Specialist tasks: their records, the input they wait for, their diffs,
//! and the actions the user has asked for.

use std::collections::{BTreeMap, BTreeSet};

use polywright_audio::Cue;
use polywright_core::TaskId;
use polywright_core::TaskStatus;
use polywright_core::decision::Door;
use polywright_core::task::{TaskDisposition, TaskRecord};

use crate::diff::{self, DiffLine};
use crate::widgets::Feedback;

/// A specialist's request for the user, such as a tool approval.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NeedsInput {
    /// The backend's id for the request.
    pub(crate) interaction: String,
    /// What it asks.
    pub(crate) prompt: String,
    /// How reversible saying yes is.
    pub(crate) door: Door,
}

/// What the user asked to do with a finished task's changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TaskAction {
    /// Merge them into the project.
    Apply,
    /// Throw them away.
    Discard,
}

/// Where a task's diff is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DiffState {
    /// Asked for.
    Loading,
    /// Read, and split into lines.
    Loaded(Vec<DiffLine>),
    /// It could not be read, for this reason.
    Failed(String),
}

/// What the shell knows about tasks.
#[derive(Debug, Default)]
pub(crate) struct Tasks {
    /// Every task record, in the order the worker reported them.
    pub(crate) records: Vec<TaskRecord>,
    /// Whether the records were asked for and have not arrived.
    pub(crate) loading: bool,
    /// Requests for the user, by task.
    pub(crate) needs_input: BTreeMap<TaskId, NeedsInput>,
    /// Tasks whose request the user answered, until the worker moves on.
    pub(crate) answering: BTreeSet<TaskId>,
    /// Tasks the user asked to cancel.
    pub(crate) cancelling: BTreeSet<TaskId>,
    /// Apply or Discard sent, until the record changes or a notice says why
    /// not.
    pub(crate) acting: BTreeMap<TaskId, TaskAction>,
    /// Diffs, by task.
    pub(crate) diffs: BTreeMap<TaskId, DiffState>,
}

impl Tasks {
    /// The record of `task`, if the shell has it.
    pub(crate) fn get(&self, task: &TaskId) -> Option<&TaskRecord> {
        self.records.iter().find(|record| &record.id == task)
    }

    /// Every record arrived at once.
    pub(crate) fn loaded(&mut self, records: Vec<TaskRecord>) {
        self.records = records;
        self.loading = false;
    }

    /// A record changed, queueing the cue the change deserves: Done when a
    /// task succeeds, Error when one fails, and Confirm when its changes
    /// were applied.
    pub(crate) fn updated(&mut self, record: TaskRecord, feedback: &mut Feedback) {
        let index = self.records.iter().position(|old| old.id == record.id);
        let old = index.and_then(|index| self.records.get(index));
        if let Some(cue) = change_cue(old, &record) {
            feedback.push(cue);
        }
        let id = record.id.clone();
        if !matches!(record.status, TaskStatus::NeedsAttention { .. }) {
            self.needs_input.remove(&id);
            self.answering.remove(&id);
        }
        if record.status.is_terminal() {
            self.cancelling.remove(&id);
        }
        if record.disposition != TaskDisposition::Pending {
            self.acting.remove(&id);
        }
        match index {
            Some(index) => self.records[index] = record,
            None => self.records.push(record),
        }
    }

    /// A specialist asked the user something.
    pub(crate) fn needs(&mut self, task: TaskId, request: NeedsInput) {
        self.answering.remove(&task);
        self.needs_input.insert(task, request);
    }

    /// A diff arrived, or the reason it could not be read, which sounds an
    /// error.
    pub(crate) fn diff(
        &mut self,
        task: TaskId,
        diff: Result<String, String>,
        feedback: &mut Feedback,
    ) {
        let state = match diff {
            Ok(text) => DiffState::Loaded(diff::parse(&text)),
            Err(message) => {
                feedback.push(Cue::Error);
                DiffState::Failed(message)
            }
        };
        self.diffs.insert(task, state);
    }

    /// A notice arrived. Apply and Discard answer only by changing the
    /// record, so a notice in their place says why they could not.
    pub(crate) fn notice(&mut self) {
        self.acting.clear();
    }

    /// Forget everything waiting on the worker, which has stopped.
    pub(crate) fn worker_stopped(&mut self) {
        self.loading = false;
        self.answering.clear();
        self.cancelling.clear();
        self.acting.clear();
        self.diffs
            .retain(|_, state| !matches!(state, DiffState::Loading));
    }
}

/// The cue a change from `old` to `new` deserves, if any: Done when it
/// succeeds, Error when it fails, and Confirm when its changes are applied.
pub(crate) fn change_cue(old: Option<&TaskRecord>, new: &TaskRecord) -> Option<Cue> {
    match old {
        Some(old) if old.status == new.status => {
            let applied = old.disposition == TaskDisposition::Pending
                && new.disposition == TaskDisposition::Applied;
            applied.then_some(Cue::Confirm)
        }
        _ => match new.status {
            TaskStatus::Succeeded => Some(Cue::Done),
            TaskStatus::Failed { .. } => Some(Cue::Error),
            _ => None,
        },
    }
}

#[cfg(test)]
mod tests;
