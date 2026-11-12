//! `/land`, `/discard` and `/undo`: what to do with a task that finished.

use polywright_core::Command;
use polywright_core::task::TaskDisposition;

use super::{ChatState, Plan, Reply, Wait};

/// What `/land` or `/discard` says with no finished task waiting.
pub(super) const NO_FINISHED_TASK: &str = "No finished task is waiting for /land or /discard. \
     /tasks loads the list.\n";

/// What `/undo` says with no landed task.
pub(super) const NO_LANDED_TASK: &str = "No landed task to /undo. /tasks loads the list.\n";

/// What `/land`, `/discard` and `/undo` do with a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Settle {
    /// Land what it changed.
    Land,
    /// Throw what it changed away.
    Discard,
    /// Undo its landing.
    Undo,
}

impl ChatState {
    /// `/land`, `/discard` or `/undo`: the task named (by its id or the end
    /// of it), or else the latest one it applies to: a finished task that
    /// did not land, or for `/undo` a landed one.
    pub(super) fn finished_task_plan(&self, named: Option<&str>, settle: Settle) -> Plan {
        let mut fits = self.tasks.values().filter(|task| match settle {
            Settle::Undo => task.disposition == TaskDisposition::Landed,
            Settle::Land | Settle::Discard => {
                task.status.is_terminal() && task.disposition == TaskDisposition::Pending
            }
        });
        let chosen = match named {
            Some(named) => {
                let named = named.trim_start_matches('#');
                fits.find(|task| task.id.0.ends_with(named))
            }
            None => fits.next_back(),
        };
        match (chosen, settle) {
            (Some(task), _) => {
                let id = task.id.clone();
                let command = match settle {
                    Settle::Land => Command::LandTask(id.clone()),
                    Settle::Discard => Command::StopTask(id.clone()),
                    Settle::Undo => Command::UndoTask(id.clone()),
                };
                Plan::send(command, Wait::Reply(Reply::Task(id)))
            }
            (None, Settle::Undo) => Plan::Say(NO_LANDED_TASK.to_string()),
            (None, _) => Plan::Say(NO_FINISHED_TASK.to_string()),
        }
    }
}
