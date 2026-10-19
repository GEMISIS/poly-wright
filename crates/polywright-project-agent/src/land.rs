//! Applying a task's changes without asking: only a brand-new project's
//! first scaffold and its starting panels, which the user accepted with the
//! project. Every other task waits in Changes for the user.
//!
//! It goes the way Changes → Apply goes: the task branch is merged, the
//! worktree removed, the record marked applied, and the ledger says so. When
//! the merge cannot happen (a conflict, or uncommitted changes in the way),
//! nothing changes and the task waits in Changes after all.

use chrono::Utc;
use polywright_core::DecisionId;
use polywright_core::decision::{
    DecidedBy, DecisionCategory, DecisionRecord, DecisionStatus, Door, Impact,
};
use polywright_core::task::{TaskDisposition, TaskRecord};
use polywright_core::worker::Event;

use crate::service::Service;
use crate::tasks::uncommitted;

/// The ledger's summary for the first scaffold, applied at once.
pub(crate) const FIRST_SCAFFOLD: &str =
    "Applied the starting setup, since you accepted the project";

/// The ledger's summary for the starting panels, applied at once.
pub(crate) const STARTING_PANELS: &str =
    "Applied the starting panels, since you accepted the project";

impl Service {
    /// Apply `record`'s changes as the user accepted them with the project,
    /// recording `summary` in the ledger, and mark it applied. Says why when
    /// it cannot, and then nothing changed.
    pub(crate) fn land(&self, record: &mut TaskRecord, summary: &str) -> Result<(), String> {
        if let Some(notes) = uncommitted(record) {
            return Err(notes);
        }
        let branch = record.branch.clone().unwrap_or_default();
        self.vcs.apply(&branch).map_err(|error| error.to_string())?;
        self.land_local_panels(record);
        record.disposition = TaskDisposition::Applied;
        self.save_task(record);
        if let Err(error) = self.vcs.remove_worktree(&record.workdir) {
            let title = &record.title;
            self.warn(format!(
                "Applied \"{title}\", but its worktree could not be removed: {error}"
            ));
        }
        self.record_decision(&mut self.state(), accepted(record, &branch, summary));
        self.emit(Event::TaskUpdated(Box::new(record.clone())));
        Ok(())
    }
}

/// The ledger entry for applying `record`'s `branch` because the user
/// accepted the project.
fn accepted(record: &TaskRecord, branch: &str, summary: &str) -> DecisionRecord {
    DecisionRecord {
        id: DecisionId::generate(),
        at: Utc::now(),
        conversation: record.conversation.clone(),
        task: Some(record.id.clone()),
        summary: summary.to_string(),
        choice: format!("Merge {branch} into the project"),
        rationale: "You accepted the project, which this is part of setting up.".to_string(),
        door: Door::TwoWay,
        category: DecisionCategory::Code,
        impact: Impact::High,
        decided_by: DecidedBy::User,
        status: DecisionStatus::Accepted,
        revert: Some("git revert the merge".to_string()),
    }
}
