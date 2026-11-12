//! The record of setting the project up ([`CreationRecord`]), kept as it
//! runs: each step's news, the tasks it started and the conversations it
//! went through, saved in `.polywright/local/creation.json` once the project
//! has state. [`crate::resume`] reads it back after a restart.
//!
//! The record lives in its own lock, never taken while it waits for the
//! state's, so a step can be recorded from code that holds the state.

use std::sync::PoisonError;

use polywright_core::TaskId;
use polywright_core::creation::{
    CreationRecord, JOBS_TASK, LIVE_VIEW_TASK, PANELS_TASK, SCAFFOLD_TASK,
};
use polywright_core::worker::CreationStep;

use crate::live_view::LIVE_VIEW_CALL;
use crate::panels::PANEL_DESIGNER;
use crate::service::Service;
use crate::tasks::{After, Caller};

/// The tasks' parts in setting up, with the step each one runs.
pub(crate) const STEP_PARTS: [(&str, CreationStep); 4] = [
    (SCAFFOLD_TASK, CreationStep::Scaffold),
    (PANELS_TASK, CreationStep::Panels),
    (JOBS_TASK, CreationStep::Jobs),
    (LIVE_VIEW_TASK, CreationStep::LiveView),
];

/// The step a task playing `part` in setting up runs; none for a part no
/// step runs (the model designer, or a legacy record's slice piece).
pub(crate) fn step_of(part: &str) -> Option<CreationStep> {
    STEP_PARTS
        .into_iter()
        .find(|(known, _)| *known == part)
        .map(|(_, step)| step)
}

impl Service {
    /// Start recording setting the project up with `record`. Nothing of
    /// it is withheld: a pause left by a setup read back earlier in the
    /// session is not this one's ([`crate::setup_pause`]).
    pub(crate) fn begin_record(&self, record: CreationRecord) {
        *self.record.lock().unwrap_or_else(PoisonError::into_inner) = Some(record);
        self.unpause();
    }

    /// Change the record with `change` while setting up is recorded, and
    /// save it once the project has state.
    pub(crate) fn change_record(&self, change: &mut dyn FnMut(&mut CreationRecord)) {
        let mut slot = self.record.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(record) = slot.as_mut() else {
            return;
        };
        change(record);
        if self.store.exists()
            && let Err(error) = self.store.save_creation(record)
        {
            self.store_failed(&error);
        }
    }

    /// `read` of the record as it stands, without copying it, while setting
    /// up is recorded.
    pub(crate) fn with_record<T>(&self, read: impl FnOnce(&CreationRecord) -> T) -> Option<T> {
        let slot = self.record.lock().unwrap_or_else(PoisonError::into_inner);
        slot.as_ref().map(read)
    }

    /// Mark setting up finished, under the record's lock, when it is not
    /// yet and none of its agents is still being designed. Only the caller
    /// that marks it finishes it: two creators ending at once on two
    /// threads say it once. `Some` with the record as it was finished (or
    /// `None` when nothing is recorded); `None` when this caller must not
    /// finish it.
    pub(crate) fn finish_record(&self) -> Option<Option<CreationRecord>> {
        let mut slot = self.record.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(record) = slot.as_mut() else {
            return Some(None);
        };
        if record.finished || !record.agents_over() {
            return None;
        }
        record.finished = true;
        if self.store.exists()
            && let Err(error) = self.store.save_creation(record)
        {
            self.store_failed(&error);
        }
        Some(Some(record.clone()))
    }

    /// The record as it stands, while setting up is recorded.
    pub(crate) fn creation_record(&self) -> Option<CreationRecord> {
        self.record
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The step of setting up the task `task` runs, while that step is under
    /// way.
    pub(crate) fn creation_step_of(&self, task: &TaskId) -> Option<CreationStep> {
        let record = self.creation_record()?;
        record
            .tasks
            .iter()
            .filter(|(_, id)| *id == task)
            .find_map(|(part, _)| step_of(part))
            .filter(|step| !record.settled(*step))
    }
}

/// The part a task of `specialist`, whose result goes back to `caller`,
/// plays in setting up: the scaffolder's, a piece of setting up slice first
/// ([`After::Setup`]), the live view client's coder (its own call), or the
/// panel designer's when setting up starts it (with no call waiting for it).
pub(crate) fn part_of<'a>(caller: Option<&'a Caller>, specialist: &str) -> Option<&'a str> {
    match caller.map(|caller| (&caller.after, caller.call.as_str())) {
        Some((After::Scaffold(_), _)) => Some(SCAFFOLD_TASK),
        Some((After::Setup(part), _)) => Some(part.as_str()),
        Some((After::Report, LIVE_VIEW_CALL)) => Some(LIVE_VIEW_TASK),
        None if specialist == PANEL_DESIGNER => Some(PANELS_TASK),
        _ => None,
    }
}
