//! Specialist tasks: dispatching one to the backend in its own git worktree,
//! following its events, and settling its changes.
//!
//! Each task has a watcher on its own blocking task. The backend's sink only
//! queues events for it, so they are handled in order, and when the task
//! finishes its result goes back to the tool call that dispatched it, which
//! resumes the conversation's loop.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use chrono::Utc;
use polywright_backend::tools::DispatchArgs;
use polywright_backend::{
    BackendStatus, Interaction, InteractionAnswer, InteractionKind, TaskEvent, TaskRequest,
    TaskSink,
};
use polywright_core::conversation::{MessageContent, Question, QuestionOption, Role};
use polywright_core::decision::{
    DecidedBy, DecisionCategory, DecisionRecord, DecisionStatus, Door, Impact,
};
use polywright_core::task::{TaskDisposition, TaskRecord, TaskResult, TaskStatus};
use polywright_core::worker::Event;
use polywright_core::{
    ActivityId, ActivityKind, ActivityOutcome, ConversationId, DecisionId, QuestionId, TaskId,
};

use crate::calls::NO_STATE;
use crate::context;
use crate::conversation::{Outstanding, Purpose};
use crate::policy;
use crate::service::{Service, Target};
use crate::turn::conversation;

/// What the Project Agent is told when the folder is not a git repository.
pub(crate) const NOT_A_REPO: &str = "This folder is not a git repository yet, and specialists \
    work on their own git branch. Ask the user to initialize git in Settings (it commits what is \
    here now), then try again.";

/// What the user is told about a task that is not running.
pub(crate) const NOT_RUNNING: &str = "That task is not running any more.";

/// What a task's result says when the backend stopped reporting on it.
pub(crate) const LOST_CONTACT: &str = "The backend stopped reporting on this task before it \
    finished; check Leviath for its run.";

/// A task that is still running.
#[derive(Debug, Clone)]
pub(crate) struct LiveTask {
    /// Its record, as last saved.
    pub(crate) record: TaskRecord,
    /// Its activity.
    pub(crate) activity: ActivityId,
    /// The conversation that dispatched it.
    pub(crate) conversation: ConversationId,
    /// The tool call waiting for its result.
    pub(crate) call: String,
    /// Its git branch.
    pub(crate) branch: String,
    /// What it asked the user, by the backend's id.
    pub(crate) interactions: BTreeMap<String, Interaction>,
    /// For the Project Creator's scaffolder: the new project's name. The
    /// creator interview ends when it finishes.
    pub(crate) creator: Option<String>,
}

impl Service {
    /// dispatch_specialist: check it can run, ask first under Guide me, then
    /// start it. Its result arrives when it finishes.
    pub(crate) fn dispatch(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        args: DispatchArgs,
    ) -> Result<Option<String>, String> {
        if let Some(problem) = self.dispatch_problem(&args.specialist) {
            return Err(problem);
        }
        if policy::ask_before_dispatch(&self.preferences()) {
            self.pose(id, call, dispatch_question(&args), Purpose::Dispatch(args));
            return Ok(None);
        }
        self.start_task(id, call, args, None).map(|()| None)
    }

    /// Why `specialist` cannot run now, in words that say what to do.
    pub(crate) fn dispatch_problem(&self, specialist: &str) -> Option<String> {
        if self.catalog.specialist(specialist).is_none() {
            let known: Vec<&str> = self
                .catalog
                .specialists
                .iter()
                .map(|known| known.id.as_str())
                .collect();
            let known = known.join(", ");
            return Some(format!(
                "There is no specialist called \"{specialist}\". Choose one of: {known}."
            ));
        }
        if !self.store.exists() {
            return Some(NO_STATE.to_string());
        }
        if !self.vcs.is_repo() {
            return Some(NOT_A_REPO.to_string());
        }
        backend_problem(&self.runtime.block_on(self.backend.probe()))
    }

    /// Start a task for `call` in a new worktree, and follow it.
    pub(crate) fn start_task(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        args: DispatchArgs,
        creator: Option<String>,
    ) -> Result<(), String> {
        let specialist = self
            .catalog
            .specialist(&args.specialist)
            .cloned()
            .expect("dispatches are checked against the catalog first");
        let task = TaskId::generate();
        let workdir = self.store.worktree_path(&task);
        let branch = self
            .vcs
            .create_task_worktree(&task, &workdir)
            .map_err(|error| format!("Could not create a git worktree for the task: {error}"))?;
        let record = TaskRecord {
            id: task.clone(),
            conversation: Some(id.clone()),
            specialist: args.specialist.clone(),
            title: args.title.clone(),
            instructions: args.task.clone(),
            constraints: args.constraints.clone(),
            workdir: workdir.clone(),
            branch: Some(branch.name.clone()),
            base: Some(branch.base.clone()),
            created_at: Utc::now(),
            status: TaskStatus::Queued,
            run_id: None,
            result: None,
            disposition: TaskDisposition::Pending,
        };
        self.store
            .save_task(&record)
            .map_err(|error| format!("Could not save the task record: {error}"))?;
        let project = context::project_block(self.manifest().as_ref(), &self.project.name);
        let metadata = BTreeMap::from([
            ("polywright.project".to_string(), self.project.name.clone()),
            ("polywright.task".to_string(), task.0.clone()),
            ("polywright.conversation".to_string(), id.0.clone()),
        ]);
        let mut state = self.state();
        let activity = state.ids.allocate();
        state.targets.insert(activity, Target::Task(task.clone()));
        let conversation = conversation(&mut state, id);
        let requests = context::latest_requests(&conversation.records);
        conversation
            .outstanding
            .retain(|waiting| waiting.call != call);
        conversation.outstanding.push(Outstanding {
            call: call.to_string(),
            asked: None,
        });
        self.emit(Event::TaskUpdated(record.clone()));
        self.post(
            id,
            conversation,
            Role::System,
            MessageContent::TaskStarted {
                task: task.clone(),
                specialist: args.specialist.clone(),
                title: args.title.clone(),
            },
        );
        let label = format!("{}: {}", args.specialist, args.title);
        self.emit(Event::ActivityStarted {
            id: activity,
            label,
            kind: ActivityKind::Agent,
            cancellable: true,
        });
        state.tasks.insert(
            task.clone(),
            LiveTask {
                record,
                activity,
                conversation: id.clone(),
                call: call.to_string(),
                branch: branch.name,
                interactions: BTreeMap::new(),
                creator,
            },
        );
        drop(state);
        let request = TaskRequest {
            task: task.clone(),
            specialist: args.specialist,
            title: args.title,
            instructions: args.task,
            constraints: args.constraints,
            acceptance: args.acceptance,
            workdir,
            graph: specialist.graph,
            context: vec![
                ("project".to_string(), project),
                ("request".to_string(), requests),
            ],
            metadata,
            unattended: !specialist.read_only,
        };
        let (sender, events) = std::sync::mpsc::channel();
        let sink: TaskSink = Arc::new(move |event| {
            let _ = sender.send(event);
        });
        self.spawn(Box::new(move |service| {
            service.watch(&task, request, sink, &events);
        }));
        Ok(())
    }

    /// Start the task on the backend and follow its events until it finishes.
    fn watch(
        self: &Arc<Self>,
        task: &TaskId,
        request: TaskRequest,
        sink: TaskSink,
        events: &Receiver<TaskEvent>,
    ) {
        if let Err(error) = self.runtime.block_on(self.backend.start(request, sink)) {
            let message = error.to_string();
            return self.task_finished(task, TaskStatus::Failed { message }, None);
        }
        for event in events {
            if self.task_event(task, event) {
                return;
            }
        }
        let message = LOST_CONTACT.to_string();
        self.task_finished(task, TaskStatus::Failed { message }, None);
    }

    /// Handle one event; `true` once the task has finished.
    fn task_event(self: &Arc<Self>, task: &TaskId, event: TaskEvent) -> bool {
        match event {
            TaskEvent::Accepted { run_id, .. } => {
                self.update_task(task, &mut |live| {
                    live.record.run_id = Some(run_id.clone());
                    None
                });
            }
            TaskEvent::Status { status, .. } => {
                let detail = context::status_label(&status);
                self.update_task(task, &mut |live| {
                    live.record.status = status.clone();
                    Some(detail.clone())
                });
            }
            TaskEvent::Activity { detail, .. } => {
                let id = self.state().tasks[task].activity;
                self.emit(Event::ActivityUpdated { id, detail });
            }
            TaskEvent::NeedsInput { interaction, .. } => self.needs_input(task, interaction),
            TaskEvent::Finished { status, result, .. } => {
                self.task_finished(task, status, result);
                return true;
            }
        }
        false
    }

    /// Change a running task's record, save it and show it; `change` returns
    /// what the task's activity is doing now, if that changed.
    /// Nothing happens when the task has finished meanwhile.
    pub(crate) fn update_task(
        &self,
        task: &TaskId,
        change: &mut dyn FnMut(&mut LiveTask) -> Option<String>,
    ) {
        let updated = self.state().tasks.get_mut(task).map(|live| {
            let detail = change(live);
            (live.record.clone(), live.activity, detail)
        });
        let Some((record, activity, detail)) = updated else {
            return;
        };
        if let Err(error) = self.store.save_task(&record) {
            self.store_failed(&error);
        }
        self.emit(Event::TaskUpdated(record));
        if let Some(detail) = detail {
            self.emit(Event::ActivityUpdated {
                id: activity,
                detail,
            });
        }
    }

    /// The specialist needs the user: always a one-way door.
    fn needs_input(&self, task: &TaskId, interaction: Interaction) {
        let prompt = match &interaction.tool {
            Some(tool) => format!("{}\n{tool}", interaction.prompt),
            None => interaction.prompt.clone(),
        };
        self.emit(Event::TaskNeedsInput {
            task: task.clone(),
            interaction: interaction.id.clone(),
            prompt: prompt.clone(),
            door: policy::interaction_door(),
        });
        self.update_task(task, &mut |live| {
            live.interactions
                .insert(interaction.id.clone(), interaction.clone());
            live.record.status = TaskStatus::NeedsAttention {
                reason: prompt.clone(),
            };
            Some(format!("Waiting for you: {prompt}"))
        });
    }

    /// Commit the task's work, store its result, and return it to the call
    /// that dispatched it.
    fn task_finished(
        self: &Arc<Self>,
        task: &TaskId,
        status: TaskStatus,
        result: Option<TaskResult>,
    ) {
        let live = {
            let mut state = self.state();
            let live = state
                .tasks
                .remove(task)
                .expect("a watched task stays live until it finishes");
            state.targets.remove(&live.activity);
            live
        };
        let mut notes = Vec::new();
        let message = format!("polywright: {}", live.record.title);
        if let Err(error) = self.vcs.commit_task(&live.record.workdir, &message) {
            notes.push(format!(
                "PolyWright could not commit the task's changes: {error}"
            ));
        }
        let changed = match self
            .vcs
            .changed_files(live.record.base.as_deref(), &live.branch)
        {
            Ok(files) => files,
            Err(error) => {
                notes.push(format!(
                    "PolyWright could not list the changed files: {error}"
                ));
                Vec::new()
            }
        };
        let mut result = result.unwrap_or_default();
        result.changed_files = changed;
        let mut record = live.record;
        record.status = status.clone();
        record.result = Some(result.clone());
        if let Err(error) = self.store.save_task(&record) {
            self.store_failed(&error);
        }
        self.emit(Event::TaskUpdated(record.clone()));
        let report = task_report(&record, &result, &notes);
        let id = &live.conversation;
        let (open, next) = {
            let mut state = self.state();
            self.post(
                id,
                conversation(&mut state, id),
                Role::System,
                MessageContent::TaskFinished {
                    task: task.clone(),
                    status: status.clone(),
                    summary: result.summary,
                },
            );
            self.emit(Event::ActivityFinished {
                id: live.activity,
                outcome: activity_outcome(&status),
            });
            let failed = status != TaskStatus::Succeeded;
            self.complete_locked(&mut state, id, &live.call, report, failed);
            let open = match live.creator {
                Some(name) => self.end_creator(&mut state, id, &name, &status),
                None => id.clone(),
            };
            let next = self.decide(&mut state, &open);
            (open, next)
        };
        self.resume(&open, next);
    }

    /// AnswerTask: pass the user's answer to the backend; the task is then
    /// running again.
    pub(crate) fn answer_task(
        self: &Arc<Self>,
        task: TaskId,
        interaction: String,
        approve: bool,
        note: Option<String>,
    ) {
        let known = self
            .state()
            .tasks
            .get(&task)
            .map(|live| live.interactions.get(&interaction).cloned());
        let Some(asked) = known else {
            return self.warn(NOT_RUNNING.to_string());
        };
        let answer = interaction_answer(asked.as_ref(), approve, note);
        self.spawn(Box::new(move |service| {
            let answered =
                service
                    .runtime
                    .block_on(service.backend.answer(task.clone(), interaction, answer));
            match answered {
                Ok(()) => service.update_task(&task, &mut |live| {
                    live.record.status = TaskStatus::Running { stage: None };
                    Some(context::status_label(&live.record.status))
                }),
                Err(error) => {
                    service.failure(format!("Could not pass your answer to the task: {error}"));
                }
            }
        }));
    }

    /// CancelTask: ask the backend to stop the task. Its Finished event
    /// follows.
    pub(crate) fn cancel_task(self: &Arc<Self>, task: &TaskId) {
        if !self.state().tasks.contains_key(task) {
            return self.warn(NOT_RUNNING.to_string());
        }
        let task = task.clone();
        self.spawn(Box::new(move |service| {
            if let Err(error) = service.runtime.block_on(service.backend.cancel(task)) {
                service.failure(format!("Could not cancel the task: {error}"));
            }
        }));
    }

    /// The saved record of `task`.
    fn task_record(&self, task: &TaskId) -> Option<TaskRecord> {
        self.store
            .load_tasks()
            .unwrap_or_default()
            .into_iter()
            .find(|record| record.id == *task)
    }

    /// LoadDiff: the task branch's changes, on its own task.
    pub(crate) fn load_diff(self: &Arc<Self>, task: TaskId) {
        self.spawn(Box::new(move |service| {
            let record = service.task_record(&task);
            let base = record.as_ref().and_then(|record| record.base.clone());
            let branch = record.and_then(|record| record.branch);
            let diff = match branch {
                Some(branch) => service
                    .vcs
                    .diff(base.as_deref(), &branch)
                    .map_err(|error| error.to_string()),
                None => Err(format!("There are no changes to show for task {}.", task.0)),
            };
            service.emit(Event::Diff { task, diff });
        }));
    }

    /// ApplyTask (`apply`) or DiscardTask, for a finished task whose changes
    /// are still pending.
    pub(crate) fn settle_task(&self, task: &TaskId, apply: bool) {
        let pending = self.task_record(task).filter(|record| {
            record.status.is_terminal() && record.disposition == TaskDisposition::Pending
        });
        let Some(mut record) = pending else {
            return self.warn(
                "Only a finished task whose changes are still pending can be applied or \
                 discarded."
                    .to_string(),
            );
        };
        let branch = record.branch.clone().unwrap_or_default();
        let (verb, settled, disposition) = if apply {
            ("apply", self.vcs.apply(&branch), TaskDisposition::Applied)
        } else {
            (
                "discard",
                self.vcs.discard(&branch, &record.workdir),
                TaskDisposition::Discarded,
            )
        };
        if let Err(error) = settled {
            let title = record.title;
            return self.failure(format!("Could not {verb} \"{title}\": {error}"));
        }
        record.disposition = disposition;
        if let Err(error) = self.store.save_task(&record) {
            self.store_failed(&error);
        }
        if apply {
            self.record_decision(&mut self.state(), applied(&record, &branch));
        }
        self.emit(Event::TaskUpdated(record));
    }
}

/// Why the backend cannot run specialists, or `None` when it is ready.
pub(crate) fn backend_problem(status: &BackendStatus) -> Option<String> {
    match status {
        BackendStatus::Ready { .. } => None,
        BackendStatus::NotInstalled { hint } => Some(format!(
            "Leviath, which runs specialists, is not installed: {hint}. Ask the user to install \
             it, then try again."
        )),
        BackendStatus::NeedsAttention { problem, remedy } => Some(format!(
            "Leviath needs attention before it can run specialists: {problem}. {remedy}"
        )),
        BackendStatus::Unknown => Some(
            "Leviath has not been checked yet. Ask the user to open Settings so PolyWright can \
             check it, then try again."
                .to_string(),
        ),
    }
}

/// Guide me's question before a dispatch.
pub(crate) fn dispatch_question(args: &DispatchArgs) -> Question {
    Question {
        id: QuestionId::generate(),
        prompt: format!(
            "Run the {} specialist on \"{}\"?\n\n{}",
            args.specialist, args.title, args.task
        ),
        options: vec![
            QuestionOption {
                label: "Run it".to_string(),
                description: "Start it now on its own git branch; you review the changes \
                              before they are applied."
                    .to_string(),
            },
            QuestionOption {
                label: "Not now".to_string(),
                description: "Don't run it; tell the Project Agent what to do instead.".to_string(),
            },
        ],
        recommended: Some(0),
        allow_free_text: true,
        door: Door::TwoWay,
        category: DecisionCategory::Code,
        impact: Impact::High,
    }
}

/// The user's answer to a specialist's request. Approving picks the first
/// option of a choice, and passes the note (or "Yes") for a free-text question.
pub(crate) fn interaction_answer(
    interaction: Option<&Interaction>,
    approve: bool,
    note: Option<String>,
) -> InteractionAnswer {
    if !approve {
        return InteractionAnswer::Deny { feedback: note };
    }
    let kind = interaction.map(|asked| (asked.kind, asked.options.first().cloned()));
    match kind {
        Some((InteractionKind::Choice, Some(first))) => InteractionAnswer::Choice(first),
        Some((InteractionKind::FreeText, _)) => {
            InteractionAnswer::Text(note.unwrap_or_else(|| "Yes".to_string()))
        }
        _ => InteractionAnswer::Approve,
    }
}

/// How a task's activity ended.
pub(crate) fn activity_outcome(status: &TaskStatus) -> ActivityOutcome {
    match status {
        TaskStatus::Succeeded => ActivityOutcome::Succeeded,
        TaskStatus::Cancelled => ActivityOutcome::Cancelled,
        other => ActivityOutcome::Failed {
            message: context::status_label(other),
        },
    }
}

/// The dispatch call's result: the status, the summary and the changed files.
pub(crate) fn task_report(record: &TaskRecord, result: &TaskResult, notes: &[String]) -> String {
    let status = context::status_label(&record.status);
    let summary = if result.summary.trim().is_empty() {
        "(the specialist gave no summary)"
    } else {
        result.summary.as_str()
    };
    let mut report = format!(
        "The {} task \"{}\" {status}.\nSummary: {summary}\n",
        record.specialist, record.title
    );
    if result.changed_files.is_empty() {
        report.push_str("Changed files: none\n");
    } else {
        report.push_str("Changed files:\n");
        for file in &result.changed_files {
            let change = format!("{:?}", file.change).to_lowercase();
            report.push_str(&format!("- {change} {}\n", file.path));
        }
    }
    for note in notes {
        report.push_str(&format!("Note: {note}\n"));
    }
    report.push_str("The changes are on the task's branch; the user reviews them in Changes.");
    report
}

/// The ledger entry for applying a task's changes.
fn applied(record: &TaskRecord, branch: &str) -> DecisionRecord {
    DecisionRecord {
        id: DecisionId::generate(),
        at: Utc::now(),
        conversation: record.conversation.clone(),
        task: Some(record.id.clone()),
        summary: format!("Applied \"{}\"", record.title),
        choice: format!("Merge {branch} into the project"),
        rationale: "The user reviewed and applied the task's changes.".to_string(),
        door: Door::TwoWay,
        category: DecisionCategory::Code,
        impact: Impact::High,
        decided_by: DecidedBy::User,
        status: DecisionStatus::Accepted,
        revert: Some("git revert the merge".to_string()),
    }
}

#[cfg(test)]
mod tests;
