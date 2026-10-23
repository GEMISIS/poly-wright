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
    CreationRecord, JOBS_TASK, PANELS_TASK, SCAFFOLD_TASK, SLICE_PART, SLICE_PLAN_TASK,
};
use polywright_core::worker::CreationStep;

use crate::panels::PANEL_DESIGNER;
use crate::service::Service;
use crate::tasks::{After, Caller};

/// The tasks' parts in setting up, with the step each one runs; every
/// piece of building the slice ([`SLICE_PART`]) runs [`CreationStep::SliceBuild`].
pub(crate) const STEP_PARTS: [(&str, CreationStep); 4] = [
    (SCAFFOLD_TASK, CreationStep::Scaffold),
    (PANELS_TASK, CreationStep::Panels),
    (SLICE_PLAN_TASK, CreationStep::SlicePlan),
    (JOBS_TASK, CreationStep::Jobs),
];

/// The step a task playing `part` in setting up runs.
pub(crate) fn step_of(part: &str) -> Option<CreationStep> {
    let known = STEP_PARTS.into_iter().find(|(known, _)| *known == part);
    match known {
        Some((_, step)) => Some(step),
        None => part
            .starts_with(SLICE_PART)
            .then_some(CreationStep::SliceBuild),
    }
}

impl Service {
    /// Start recording setting the project up with `record`.
    pub(crate) fn begin_record(&self, record: CreationRecord) {
        *self.record.lock().unwrap_or_else(PoisonError::into_inner) = Some(record);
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

    /// Note that `task` plays `part` in setting up, when it plays one.
    pub(crate) fn record_task(&self, part: Option<&str>, task: &TaskId) {
        if let Some(part) = part {
            self.change_record(&mut |record| {
                record.tasks.insert(part.to_string(), task.clone());
            });
        }
    }
}

/// The part a task of `specialist`, whose result goes back to `caller`,
/// plays in setting up: the scaffolder's, a piece of setting up slice first
/// ([`After::Setup`]), or the panel designer's when setting up starts it
/// (with no call waiting for it).
pub(crate) fn part_of<'a>(caller: Option<&'a Caller>, specialist: &str) -> Option<&'a str> {
    match caller.map(|caller| &caller.after) {
        Some(After::Scaffold(_)) => Some(SCAFFOLD_TASK),
        Some(After::Setup(part)) => Some(part.as_str()),
        None if specialist == PANEL_DESIGNER => Some(PANELS_TASK),
        _ => None,
    }
}
