//! The Project Agent's tools for the tasks it runs, beside
//! dispatch_specialist: where each task stands (task_status), stopping one
//! (stop_task), and starting one from another's result (follow_up_task).
//!
//! A dispatched task runs on its own ([`crate::tasks`]): its call is told
//! at once that it started, the conversation goes on, and the task's card
//! is posted when it finishes. Every turn's `tasks` context
//! ([`crate::context::tasks_block`]) says where each task stands, so the
//! agent can talk about them; these tools say more, and act on them.

use std::sync::Arc;

use polywright_backend::tools::{DispatchArgs, FollowUpTaskArgs, StopTaskArgs, TaskStatusArgs};
use polywright_core::clock::Timestamp;
use polywright_core::store::StoreError;
use polywright_core::task::{TaskRecord, TaskStatus};
use polywright_core::{Command, ConversationId, TaskId};

use crate::context::{self, status_label};
use crate::service::Service;
use crate::tasks::task_report;

/// The most tasks task_status lists when asked for all of them, besides
/// any still going.
pub(crate) const ALL_TASKS: usize = 50;

/// What a dispatch's call is told: the task started, and runs on its own.
pub(crate) fn started(title: &str, task: &TaskId) -> String {
    format!("Started “{title}” (task {})", task.0)
}

/// How a dispatch began: its task started, or it is held until the user
/// connects a model that handles its content
/// ([`Service::hold`](crate::service::Service::hold)). The call is told
/// which either way ([`Began::words`]): it never waits on the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Began {
    /// Its task started.
    Started(TaskId),
    /// It is held for a model.
    Held,
    /// Its task started on a model PolyWright can't vouch for, which these
    /// words say ([`crate::media_edit::editors`]).
    Noted(TaskId, String),
    /// Nothing started, and nothing waits: no model set up can do it, and
    /// the user is asked to connect one, as these words say.
    Unmet(String),
}

impl Began {
    /// What the call that dispatched `title` is told.
    pub(crate) fn words(&self, title: &str) -> String {
        match self {
            Self::Started(task) => started(title, task),
            Self::Held => crate::capabilities::held(title),
            Self::Noted(task, note) => format!("{} {note}", started(title, task)),
            Self::Unmet(words) => words.clone(),
        }
    }

    /// The task that started, if one did.
    pub(crate) fn task(self) -> Option<TaskId> {
        match self {
            Self::Started(task) | Self::Noted(task, _) => Some(task),
            Self::Held | Self::Unmet(_) => None,
        }
    }
}

impl Service {
    /// Guide me's dispatch, once the user said to run it: start it, and tell
    /// its call it started, or that it is held for a model.
    pub(crate) fn dispatch_confirmed(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        args: DispatchArgs,
    ) {
        let title = args.title.clone();
        let (output, failed) = match self.begin_task(id, call, args, None) {
            Ok(began) => (began.words(&title), false),
            Err(problem) => (problem, true),
        };
        self.complete(id, call, output, failed);
    }

    /// task_status: one task in full, with what a running one wrote lately
    /// and whether it takes messages, or every task in a line each.
    pub(crate) fn task_status(&self, args: TaskStatusArgs) -> Result<String, String> {
        let tasks = self.task_records()?;
        let Some(task) = args.task else {
            return Ok(context::tasks_list(&tasks, ALL_TASKS));
        };
        let record = find(&tasks, &task)?;
        let mut report = status_report(record, Timestamp::now());
        report.push_str(&self.live_detail(&record.id));
        Ok(report)
    }

    /// stop_task: stop a running task the way its card's Stop does. One that
    /// is not running is refused, saying how it ended.
    pub(crate) fn stop_task_call(self: &Arc<Self>, args: StopTaskArgs) -> Result<String, String> {
        let task = TaskId(args.task);
        let title = self
            .state()
            .tasks
            .get(&task)
            .map(|live| live.record.title.clone());
        let Some(title) = title else {
            let tasks = self.task_records()?;
            let record = find(&tasks, &task.0)?;
            let (title, status) = (&record.title, status_label(&record.status));
            return Err(format!(
                "“{title}” [{}] is not running: it {status}. Nothing was stopped.",
                task.0
            ));
        };
        self.handle(Command::StopTask(task.clone()));
        Ok(format!(
            "Stopping “{title}” [{}]. What it did so far is discarded. Its card in the \
             conversation shows when it has stopped.",
            task.0
        ))
    }

    /// follow_up_task: dispatch a new task that builds on a finished one,
    /// telling its specialist what the earlier task did. A task still
    /// running has no result to build on yet.
    pub(crate) fn follow_up(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        args: FollowUpTaskArgs,
    ) -> Result<Option<String>, String> {
        let tasks = self.task_records()?;
        let earlier = find(&tasks, &args.from)?;
        if !earlier.status.is_terminal() {
            let status = status_label(&earlier.status);
            return Err(format!(
                "“{}” [{}] is still {status}, so it has no result to build on yet. Wait for its \
                 card, or tell the user what you would follow up with once it finishes.",
                earlier.title, earlier.id.0
            ));
        }
        let specialist = args
            .specialist
            .unwrap_or_else(|| earlier.specialist.clone());
        // The same agent again works on the same items: what it was handed,
        // and the item its output fills, so a retry fills that item rather
        // than one named after the retry.
        let plan = earlier
            .landing
            .as_ref()
            .and_then(|landing| landing.items.as_ref())
            .filter(|plan| plan.agent == specialist);
        let items = plan.map_or_else(Vec::new, |plan| {
            plan.from.iter().map(ToString::to_string).collect()
        });
        // The media editor again changes the same file, whose item and
        // part it works out from the file itself.
        let file = earlier
            .landing
            .as_ref()
            .and_then(|landing| landing.edit.as_ref());
        let file = file.filter(|_| earlier.specialist == specialist);
        let file = file.map(|edit| edit.path.clone());
        let target = plan
            .and_then(|plan| plan.target.as_ref())
            .map(ToString::to_string)
            .filter(|_| file.is_none());
        // The same installed agent again takes the inputs it was given,
        // those named now replacing them; it takes nothing else.
        let mut inputs = match earlier.specialist == specialist {
            true => earlier.inputs.clone(),
            false => Default::default(),
        };
        inputs.extend(args.inputs);
        let installed = self.installed_agent(&specialist).is_some();
        // The media editor's task is its model's whole prompt: the new ask
        // alone, the file as it is now attached as what came before.
        let task = match file {
            Some(_) => args.task,
            None => format!("{}\n\n{}", args.task, seed(earlier)),
        };
        let dispatch = DispatchArgs {
            copy: Vec::new(),
            repairing: None,
            specialist,
            title: args.title,
            task,
            constraints: args.constraints,
            acceptance: args.acceptance,
            live_view: args.live_view,
            items: if installed { Vec::new() } else { items },
            target: target.filter(|_| !installed),
            new_panels: args.new_panels,
            focus: None,
            // A follow-up on an ambiguous task is still part of that work.
            ambiguous: earlier.ambiguous && !installed,
            animation: None,
            slot: None,
            count: None,
            missing: false,
            file,
            inputs,
        };
        self.dispatch(id, call, dispatch)
    }

    /// The saved records of every task, as the Project Agent reads them. A
    /// task being stopped is saved as running until its run reports the
    /// cancel, so it reads as cancelled here: the turn after a stop must not
    /// be told the task still runs.
    pub(crate) fn stored_tasks(&self) -> Result<Vec<TaskRecord>, StoreError> {
        let mut records = self.store.load_tasks()?;
        let state = self.state();
        for record in records.iter_mut().filter(|r| !r.status.is_terminal()) {
            if state
                .tasks
                .get(&record.id)
                .is_some_and(|live| live.stopping)
            {
                record.status = TaskStatus::Cancelled;
            }
        }
        Ok(records)
    }

    /// Every task record, or why they could not be read.
    pub(crate) fn task_records(&self) -> Result<Vec<TaskRecord>, String> {
        self.stored_tasks()
            .map_err(|error| format!("Could not read the task records: {error}"))
    }
}

/// The task `id` among `tasks`, or what to do instead.
pub(crate) fn find<'a>(tasks: &'a [TaskRecord], id: &str) -> Result<&'a TaskRecord, String> {
    tasks
        .iter()
        .find(|record| record.id.0 == id)
        .ok_or_else(|| {
            format!(
                "There is no task [{id}]. The `tasks` context shows each task's id in brackets, \
             and task_status without a task lists them all."
            )
        })
}

/// What a follow-up's specialist is told about the task before it.
pub(crate) fn seed(earlier: &TaskRecord) -> String {
    let result = earlier.result.clone().unwrap_or_default();
    format!(
        "This follows up on an earlier task [{}]. What it did:\n{}",
        earlier.id.0,
        task_report(earlier, &result)
    )
}

/// task_status's report on one task at `now`: who does it and since when,
/// then where it stands and what it was asked, or how it ended.
pub(crate) fn status_report(record: &TaskRecord, now: Timestamp) -> String {
    let minutes = (now - record.created_at).whole_minutes();
    let mut report = format!(
        "Task [{}]: “{}”, by the {} specialist, started {}.\n",
        record.id.0,
        record.title,
        record.specialist,
        ago(minutes)
    );
    match &record.result {
        Some(result) if record.status.is_terminal() => {
            report.push_str(&task_report(record, result));
        }
        _ => {
            report.push_str(&format!("Status: {}.\n", status_label(&record.status)));
            if record.sub_agents > 0 {
                report.push_str(&format!("Sub-agents running: {}.\n", record.sub_agents));
            }
            report.push_str(&format!("It was asked: {}", record.instructions));
        }
    }
    report
}

/// How long ago something `minutes` old happened, in words.
pub(crate) fn ago(minutes: i64) -> String {
    match minutes {
        ..=0 => "just now".to_string(),
        1 => "a minute ago".to_string(),
        2..=59 => format!("{minutes} minutes ago"),
        60..=119 => "an hour ago".to_string(),
        _ => format!("{} hours ago", minutes / 60),
    }
}

#[cfg(test)]
mod tests;
