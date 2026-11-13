//! The jobs of a scaffolded project wait for its scaffold, whole (issue
//! #326).
//!
//! The job deriver reads a job's commands from the project's files and
//! the starting setup the user accepted, so it starts only once the
//! scaffold is in the project whole: its task succeeded and landed,
//! nothing of it left to settle ([`crate::land::landing_outcome`] is
//! `Ok`). Whether it is comes from what is kept (the setup's record and
//! the scaffold's task record), read once per start, so a project
//! reopened in any of these states does what one that stayed open does:
//!
//! - **Whole**: the jobs are worked out at once, with the proposal, as
//!   before. A project with nothing to scaffold (one adopted in place)
//!   counts as whole.
//! - **Settling**: some of its files (or, for an undo of it, some of its
//!   files put back) also changed in the project and are being settled,
//!   by the conflict resolver or by the user. The Jobs step says it waits
//!   ([`SCAFFOLD_SETTLING`]). When the last file is settled
//!   ([`Service::finish_landing`]) setting up is looked at again by
//!   itself, since that finishes a task the user started: landed, the
//!   live view client the proposal asked for starts and the jobs are
//!   worked out; undone, it is not in. Read back after a reopen, those
//!   starts are withheld like any other ([`crate::setup_pause`]).
//! - **Not in**: the scaffold failed, was stopped, could not land, never
//!   started, or was undone. No jobs are worked out from the proposal
//!   alone: setting up pauses before the project's commands
//!   ([`polywright_core::worker::SetupPause::StartingSetup`]) and the Jobs step says how it goes on
//!   ([`NOT_IN_LANDABLE`] when its copy was kept, else [`NOT_IN`]).
//!   Continue setting up works the commands out from the project as it
//!   is, without the proposal, so a line only the proposal names is not
//!   counted. Landing a kept copy of a scaffold that succeeded makes it
//!   whole (Continue then hands the proposal over); a copy of one that
//!   did not succeed is in the project as it was (**landed as it was**):
//!   it holds nothing, but the proposal is not handed over for it.
//!
//! Nothing here starts work on load or refresh: the only starts are the
//! deriver and live view client of the setup the user began, once its
//! scaffold is whole, or once the user continues.

use std::sync::Arc;

use polywright_core::creation::{CreationRecord, SCAFFOLD_TASK};
use polywright_core::task::{TaskDisposition, TaskRecord, TaskStatus};
use polywright_core::worker::{CreationStep, StepState};

use crate::service::Service;

/// What the Jobs step says while the scaffold's landing is settled.
pub(crate) const SCAFFOLD_SETTLING: &str = "Waiting for the starting setup's files to be settled";

/// What the Jobs step says while the scaffold is not in the project and
/// its copy was kept.
pub(crate) const NOT_IN_LANDABLE: &str = "Land the starting setup's kept copy from its task if \
    you want it, then continue setting up to work the commands out.";

/// What the Jobs step says while the scaffold is not in the project and
/// there is nothing of it to land.
pub(crate) const NOT_IN: &str =
    "Continue setting up to work the commands out from the project as it is.";

/// How a setup's scaffold stands, for its jobs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scaffold {
    /// Its task succeeded and is in the project whole, or there was
    /// nothing to scaffold.
    Whole,
    /// Its task did not succeed, and the user landed its kept copy: in
    /// the project as it was.
    AsItWas,
    /// Landed (or undone) but for files still being settled.
    Settling,
    /// Failed, stopped, could not land, never started, or undone; whether
    /// a kept copy of it waits to be landed.
    NotIn {
        /// A copy the user can land from its task.
        landable: bool,
    },
}

impl Scaffold {
    /// Whether the proposal is handed to the deriver: only beside the
    /// scaffold made from it, whole.
    pub(crate) fn proposal_counts(self) -> bool {
        self == Scaffold::Whole
    }
}

/// How a scaffold whose task record is `task` stands.
pub(crate) fn standing(task: &TaskRecord) -> Scaffold {
    match task.disposition {
        TaskDisposition::Landed if task.status == TaskStatus::Succeeded => Scaffold::Whole,
        TaskDisposition::Landed => Scaffold::AsItWas,
        TaskDisposition::Resolving | TaskDisposition::NeedsYou => Scaffold::Settling,
        TaskDisposition::Pending => Scaffold::NotIn {
            landable: task.status.is_terminal(),
        },
        _ => Scaffold::NotIn { landable: false },
    }
}

impl Service {
    /// How the scaffold of `record`'s setup stands, from the scaffold's
    /// task record; with none, from its step: failed (it never started)
    /// is not in, anything else had nothing to scaffold.
    pub(crate) fn scaffold_standing(&self, record: &CreationRecord) -> Scaffold {
        let none = Scaffold::NotIn { landable: false };
        match record.task(SCAFFOLD_TASK) {
            Some(task) => self.task_record(task).map_or(none, |task| standing(&task)),
            None => match record
                .step(CreationStep::Scaffold)
                .map(|known| &known.state)
            {
                Some(StepState::Failed(_)) => none,
                _ => Scaffold::Whole,
            },
        }
    }

    /// Whether the jobs of `record`'s setup, about to be worked out, are
    /// held for its scaffold, standing as `scaffold`; said on the Jobs
    /// step when they are. One not in the project pauses setting up,
    /// unless the user just continued it ([`Service::pause_here`] answers
    /// that, under one lock): then the jobs are worked out from the
    /// project as it is.
    pub(crate) fn scaffold_holds(&self, record: &CreationRecord, scaffold: Scaffold) -> bool {
        let words = match scaffold {
            Scaffold::Whole | Scaffold::AsItWas => {
                self.unsay_scaffold_wait(record);
                return false;
            }
            Scaffold::Settling => SCAFFOLD_SETTLING,
            // Paused or not is one decision, under the pause's lock: the
            // user just continued, and it is not.
            Scaffold::NotIn { .. } if !self.pause_here() => return false,
            Scaffold::NotIn { landable: true } => NOT_IN_LANDABLE,
            Scaffold::NotIn { landable: false } => NOT_IN,
        };
        if jobs_detail(record) != Some(words) {
            let detail = Some(words.to_string());
            self.progress(CreationStep::Jobs, StepState::Pending, detail);
        }
        true
    }

    /// The scaffold no longer holds the jobs: the Jobs step no longer
    /// says it waits for it.
    fn unsay_scaffold_wait(&self, record: &CreationRecord) {
        let waits = [SCAFFOLD_SETTLING, NOT_IN_LANDABLE, NOT_IN];
        if jobs_detail(record).is_some_and(|detail| waits.contains(&detail)) {
            self.progress(CreationStep::Jobs, StepState::Pending, None);
        }
    }

    /// The task `task` finished landing, or being undone, its last file
    /// settled: when it is the scaffold of a setup past its interview,
    /// setting up is looked at again. Landed whole, its step says it is
    /// in and the live view client the proposal asked for starts (held
    /// while starts are withheld), as at a scaffold's end that landed
    /// whole.
    pub(crate) fn scaffold_settled(self: &Arc<Self>, task: &TaskRecord) {
        let agent = self.with_record(|record| {
            let ours = record.task(SCAFFOLD_TASK) == Some(&task.id) && !record.finished;
            record.agent.clone().filter(|_| ours)
        });
        let Some(agent) = agent.flatten() else {
            return;
        };
        if standing(task) == Scaffold::Whole {
            self.progress(CreationStep::Scaffold, StepState::Done, None);
            if !self.hold_live_view() {
                self.start_live_view(&agent);
            }
        }
        self.spawn(Box::new(|service| service.advance_setup()));
    }
}

/// What the Jobs step of `record` says now, if anything.
fn jobs_detail(record: &CreationRecord) -> Option<&str> {
    let jobs = record.step(CreationStep::Jobs)?;
    jobs.detail.as_deref()
}

#[cfg(test)]
mod tests;
