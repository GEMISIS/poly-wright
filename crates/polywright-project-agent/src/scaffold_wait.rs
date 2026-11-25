//! What holds a setup's end, and a scaffold whose landing was settled
//! late.
//!
//! Setting up ends with each kind's own panel ([`Service::own_panels`]),
//! and that waits, said on the Panels step ([`Service::panels_held`]):
//!
//! - **for its agents** ([`AWAITING_AGENTS`]): while an agent the proposal
//!   names is still being designed, or its design waits for the user's
//!   answer. The last agent's end, or the user's answer to the last
//!   design (accepted or declined), carries setting up on
//!   ([`crate::setup_agents`]). An agent tried again once the panels are
//!   made does not hold them back.
//! - **for its scaffold** ([`SCAFFOLD_SETTLING`]): while the scaffold
//!   landed with some of its files also changed in the project, and they
//!   are being settled, by the conflict resolver or by the user. Over
//!   before they are, setting up would never start the live view client
//!   the proposal asked for.
//!
//! When the last file is settled ([`Service::finish_landing`]), a setup
//! past its interview is looked at again, since that finishes a task the
//! user started: landed whole, its step says it is in, and the live view
//! client the proposal asked for starts (held while starts are withheld
//! after a reopen, [`crate::setup_pause`]); landed or undone, setting up
//! carries on to its end.
//!
//! Nothing here starts work on load or refresh.

use std::sync::Arc;

use polywright_core::creation::{CreationRecord, SCAFFOLD_TASK};
use polywright_core::task::{TaskDisposition, TaskRecord, TaskStatus};
use polywright_core::worker::{CreationStep, StepState};

use crate::service::Service;

/// What the Panels step says while it waits for the agents the proposal
/// names.
pub(crate) const AWAITING_AGENTS: &str = "Waiting for the agents to be made";

/// What the Panels step says while the scaffold's landing is settled.
pub(crate) const SCAFFOLD_SETTLING: &str = "Waiting for the starting setup's files to be settled";

/// Whether the scaffold whose task record is `task` is in the project
/// whole: its task succeeded and landed, nothing of it left to settle.
pub(crate) fn whole(task: &TaskRecord) -> bool {
    task.disposition == TaskDisposition::Landed && task.status == TaskStatus::Succeeded
}

/// Whether the scaffold whose task record is `task` is being settled:
/// landed, or being undone, but for files also changed in the project.
pub(crate) fn settling(task: &TaskRecord) -> bool {
    matches!(
        task.disposition,
        TaskDisposition::Resolving | TaskDisposition::NeedsYou
    )
}

impl Service {
    /// What the panels of `record`'s setup wait for, as the Panels step
    /// says it; `None` when they wait for nothing.
    pub(crate) fn panels_held(&self, record: &CreationRecord) -> Option<&'static str> {
        if !record.agents_settled() {
            return Some(AWAITING_AGENTS);
        }
        let scaffold = record
            .task(SCAFFOLD_TASK)
            .and_then(|id| self.task_record(id));
        scaffold
            .is_some_and(|task| settling(&task))
            .then_some(SCAFFOLD_SETTLING)
    }

    /// Say on the Panels step that it waits, for `why`, once.
    pub(crate) fn say_panels_held(&self, record: &CreationRecord, why: &str) {
        let said = record.step(CreationStep::Panels).is_some_and(|known| {
            known.state == StepState::Pending && known.detail.as_deref() == Some(why)
        });
        if !said {
            let detail = Some(why.to_string());
            self.progress(CreationStep::Panels, StepState::Pending, detail);
        }
    }

    /// The task `task` finished landing, or being undone, its last file
    /// settled: when it is the scaffold of a setup past its interview,
    /// setting up is looked at again. In whole, its step says it is in
    /// and the live view client the proposal asked for starts (held while
    /// starts are withheld), as at a scaffold's end that landed whole.
    /// Either way, its panels no longer wait for it.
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
        self.spawn(Box::new(move |service| service.own_panels(&agent)));
    }
}

#[cfg(test)]
mod tests;
