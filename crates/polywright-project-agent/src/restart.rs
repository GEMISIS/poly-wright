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
//!
//! Setting the project up, when it was under way, is picked up with them
//! ([`crate::resume`]): first its record and conversations, then the tasks,
//! with the scaffolder back in its place in the interview, then what comes
//! next.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use chrono::Utc;
use polywright_core::ActivityKind;
use polywright_core::TaskId;
use polywright_core::conversation::{MessageContent, NoticeTone, Role};
use polywright_core::pipeline::PanelPlan;
use polywright_core::progress::Doing;
use polywright_core::task::{TaskDisposition, TaskRecord};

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
        self.stop_pipeui();
        self.browser.stop();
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
    /// PolyWright last closed, and setting the project up with them.
    pub(crate) fn resume_tasks(self: &Arc<Self>) {
        if self.resumed.swap(true, Ordering::SeqCst) {
            return;
        }
        let creation = self.resume_creation();
        let mut plans: BTreeMap<TaskId, PanelPlan> = self
            .store
            .load_panel_plans()
            .unwrap_or_default()
            .into_iter()
            .map(|plan| (plan.task.clone(), plan))
            .collect();
        for record in self.store.load_tasks().unwrap_or_default() {
            if record.status.is_terminal() || self.state().tasks.contains_key(&record.id) {
                continue;
            }
            match plans.remove(&record.id) {
                Some(plan) => self.pick_up_panels(record, plan),
                None => self.pick_up(record),
            }
        }
        // What is left belongs to tasks that ended: nothing to pick up.
        for task in plans.keys() {
            if let Err(error) = self.store.remove_panel_plan(task) {
                tracing::debug!(%error, "a finished task's panel plan could not be removed");
            }
        }
        if let Some(creation) = creation {
            self.continue_creation(&creation);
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
    pub(crate) fn pick_up(self: &Arc<Self>, record: TaskRecord) {
        let begin = match record.run_id.clone() {
            Some(run) => Begin::Follow(run),
            None => Begin::Orphaned,
        };
        let task = record.id.clone();
        self.relive(record, true);
        self.spawn_watcher(task, begin);
    }

    /// Show `record`'s task as running again, as an activity that can be
    /// `cancellable`; the scaffolder of a project being set up goes back to
    /// its place in the interview.
    pub(crate) fn relive(&self, record: TaskRecord, cancellable: bool) {
        let label = task_label(&record.specialist, &record.title);
        let activity = self.announce(label, ActivityKind::Agent, cancellable);
        let task = record.id.clone();
        let caller = self.resumed_caller(&task);
        let mut state = self.state();
        state.targets.insert(activity, Target::Task(task.clone()));
        state.tasks.insert(
            task,
            LiveTask {
                record,
                activity,
                caller,
                scout: None,
                filing: false,
                interactions: BTreeMap::new(),
                doing: Doing::default(),
                stopping: false,
                accepts: None,
                retry: crate::retired::Retry::Never,
            },
        );
    }
}
