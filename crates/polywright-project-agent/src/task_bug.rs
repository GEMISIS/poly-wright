//! A bug in PolyWright while it follows a task: the task's watcher caught
//! the panic ([`Service::spawn_watcher`]), and the task fails here, with its
//! run in Leviath stopped so it doesn't go on spending for a task no one
//! follows.

use std::sync::Arc;

use polywright_core::TaskId;

use crate::service::Service;
use crate::tasks::failed;

/// How a task's failure begins when PolyWright hit a bug following it.
pub(crate) const BUG_IN_TASK: &str = "PolyWright hit a bug while following this task";

/// How a task's failure for a bug in PolyWright ends.
pub(crate) const BUG_SAVED: &str = "A crash report was saved: Help > Report a Bug… can include it.";

impl Service {
    /// PolyWright hit a bug following `task`, which `panic` said: unless the
    /// task already ended, its run is stopped through the backend's cancel,
    /// so nothing goes on spending for a task no one follows, and the task
    /// fails, saying so.
    pub(crate) fn task_hit_bug(self: &Arc<Self>, task: &TaskId, panic: &str) {
        tracing::error!(task = %task.0, %panic, "a bug in following a task was contained");
        if !self.state().tasks.contains_key(task) {
            // A bug after the task ended, in handling its end: a plan it
            // was is let go, never left waiting ([`crate::spec_first`]).
            self.spec_plans().done(task);
            return;
        }
        let stopped = self.runtime.block_on(self.backend.cancel(task.clone()));
        let text = match stopped {
            Ok(()) => format!("{BUG_IN_TASK}, so it failed and its run was stopped. {BUG_SAVED}"),
            Err(error) => {
                tracing::warn!(task = %task.0, %error, "a task's run could not be stopped");
                format!(
                    "{BUG_IN_TASK}, so it failed, but its run couldn't be stopped ({error}); \
                     check Leviath for it. {BUG_SAVED}"
                )
            }
        };
        self.task_finished(task, failed(text), None);
    }
}
