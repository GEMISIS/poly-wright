//! Tasks across a restart. Specialists run in Leviath, not in PolyWright, so
//! closing PolyWright leaves them running there: their records are left as
//! they are, with a note in their conversation. The first time the project
//! opens again (its first OpenConversation or LoadTasks), every task record
//! that has not ended is picked up: followed under its run id, working in
//! the workspace it had ([`polywright_core::landing::Lander::find`]), or,
//! when it never got one, marked failed with what it changed kept in its
//! workspace. A run Leviath could not be reached to follow keeps its record
//! as it is and is tried again on the next LoadSetup or LoadTasks.
//!
//! The same first time, round 4's tasks still waiting on their branches
//! are brought in ([`crate::migrate`]), conflicts left mid-resolution with
//! no resolver running wait for the user, and the workspaces of failed
//! tasks older than [`KEEP_FAILED_DAYS`] are closed.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use chrono::Utc;
use polywright_core::ActivityKind;
use polywright_core::conversation::{MessageContent, NoticeTone, Role};
use polywright_core::task::{TaskDisposition, TaskRecord};

use polywright_core::TaskId;

use crate::service::{Service, Target};
use crate::tasks::{Begin, LiveTask, task_label};
use crate::turn::conversation;

/// How long a failed task keeps its workspace, for "See what it did" and
/// "Land anyway", once PolyWright opens the project again.
pub(crate) const KEEP_FAILED_DAYS: i64 = 7;

/// Why conflicts wait for the user when PolyWright closed while they were
/// being resolved.
pub(crate) const INTERRUPTED: &str = "PolyWright closed while it was being settled.";

impl Service {
    /// The UI has gone: leave running tasks to the backend, and say so in
    /// each one's conversation.
    pub(crate) fn close(&self) {
        self.closing.store(true, Ordering::SeqCst);
        let mut state = self.state();
        let running: Vec<_> = state
            .tasks
            .values()
            .map(|live| live.record.clone())
            .collect();
        for record in running {
            let title = &record.title;
            let text = match &record.run_id {
                Some(run) => format!(
                    "PolyWright closed while \"{title}\" was running. It continues in Leviath as \
                     run {run}, and PolyWright follows it again when this project is reopened."
                ),
                None => format!(
                    "PolyWright closed before Leviath confirmed that \"{title}\" had started; it \
                     is checked when this project is reopened."
                ),
            };
            let task = &record.id.0;
            tracing::info!(%task, "PolyWright closed while a task was running");
            let open = record
                .conversation
                .as_ref()
                .filter(|id| state.conversations.contains_key(*id));
            if let Some(id) = open {
                let content = MessageContent::Notice {
                    text,
                    tone: NoticeTone::Warning,
                };
                self.post(id, conversation(&mut state, id), Role::System, content);
            }
        }
    }

    /// Pick up, once per session, the tasks that had not ended when
    /// PolyWright last closed.
    pub(crate) fn resume_tasks(self: &Arc<Self>) {
        if self.resumed.swap(true, Ordering::SeqCst) {
            return;
        }
        for record in self.store.load_tasks().unwrap_or_default() {
            if record.status.is_terminal() || self.state().tasks.contains_key(&record.id) {
                continue;
            }
            self.pick_up(record);
        }
        self.spawn(Box::new(|service| {
            service.migrate();
            service.tidy();
        }));
    }

    /// Settle what a restart left behind: conflicts no resolver is working
    /// on wait for the user, and old failed tasks' workspaces close.
    pub(crate) fn tidy(&self) {
        let records = self.store.load_tasks().unwrap_or_default();
        let resolving: Vec<&TaskId> = records
            .iter()
            .filter(|record| !record.status.is_terminal())
            .filter_map(|record| record.resolves.as_ref())
            .collect();
        let old = Utc::now() - chrono::Duration::days(KEEP_FAILED_DAYS);
        for mut record in records.iter().cloned() {
            match record.disposition {
                TaskDisposition::Resolving if !resolving.contains(&&record.id) => {
                    self.unresolve_all(&mut record, INTERRUPTED);
                }
                TaskDisposition::Pending
                    if record.status.is_terminal()
                        && record.branch.is_none()
                        && record.created_at < old
                        && self.lander.find(&record.id).is_some() =>
                {
                    self.close_workspace(&record);
                    record.disposition = TaskDisposition::Discarded;
                    self.save_and_show(&record);
                }
                _ => {}
            }
        }
    }

    /// Try again to follow the runs Leviath could not be reached for.
    pub(crate) fn retry_follows(self: &Arc<Self>) {
        let waiting = std::mem::take(&mut self.state().unfollowed);
        for record in waiting.into_values() {
            self.pick_up(record);
        }
    }

    /// Show a task left from last time as running, and follow its run; one
    /// that never got a run ends as failed.
    fn pick_up(self: &Arc<Self>, record: TaskRecord) {
        let begin = match record.run_id.clone() {
            Some(run) => Begin::Follow(run),
            None => Begin::Orphaned,
        };
        let label = task_label(&record.specialist, &record.title);
        let activity = self.announce(label, ActivityKind::Agent, true);
        let task = record.id.clone();
        {
            let mut state = self.state();
            state.targets.insert(activity, Target::Task(task.clone()));
            state.tasks.insert(
                task.clone(),
                LiveTask {
                    record,
                    activity,
                    caller: None,
                    scout: None,
                    filing: false,
                    interactions: BTreeMap::new(),
                    stopping: false,
                    accepts: None,
                },
            );
        }
        self.spawn_watcher(task, begin);
    }
}
