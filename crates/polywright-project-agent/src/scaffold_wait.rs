//! A scaffold whose landing was settled late.
//!
//! A scaffold that landed with some of its files also changed in the
//! project is settled by the conflict resolver or by the user. When the
//! last file is settled ([`Service::finish_landing`]), a setup past its
//! interview is looked at again, since that finishes a task the user
//! started: landed whole, its step says it is in, and the live view client
//! the proposal asked for starts (held while starts are withheld after a
//! reopen, [`crate::setup_pause`]).
//!
//! Nothing here starts work on load or refresh.

use std::sync::Arc;

use polywright_core::creation::SCAFFOLD_TASK;
use polywright_core::task::{TaskDisposition, TaskRecord, TaskStatus};
use polywright_core::worker::{CreationStep, StepState};

use crate::service::Service;

/// Whether the scaffold whose task record is `task` is in the project
/// whole: its task succeeded and landed, nothing of it left to settle.
pub(crate) fn whole(task: &TaskRecord) -> bool {
    task.disposition == TaskDisposition::Landed && task.status == TaskStatus::Succeeded
}

impl Service {
    /// The task `task` finished landing, or being undone, its last file
    /// settled: when it is the scaffold of a setup past its interview and
    /// is in whole, its step says it is in and the live view client the
    /// proposal asked for starts (held while starts are withheld), as at a
    /// scaffold's end that landed whole.
    pub(crate) fn scaffold_settled(self: &Arc<Self>, task: &TaskRecord) {
        let agent = self.with_record(|record| {
            let ours = record.task(SCAFFOLD_TASK) == Some(&task.id) && !record.finished;
            record.agent.clone().filter(|_| ours)
        });
        let Some(agent) = agent.flatten() else {
            return;
        };
        if whole(task) {
            self.progress(CreationStep::Scaffold, StepState::Done, None);
            if !self.hold_live_view() {
                self.start_live_view(&agent);
            }
        }
    }
}

#[cfg(test)]
mod tests;
