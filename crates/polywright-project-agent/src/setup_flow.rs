//! Setting a project up, past its interview: the tasks it starts, and how
//! it ends.
//!
//! Once the interview ends (the design accepted, its starting setup
//! landed), each kind gets its own panel ([`Service::own_panels`]) and
//! setting up is said to be over ([`Service::finish_creation`]). Its
//! tasks (the model designer, the limit scout) are started with no call
//! waiting ([`Service::launch_in`]) and taken by the part they play
//! ([`Service::setup_part_ended`]).
//!
//! A setup an older build began through its jobs (the job deriver, the
//! panel designer planning from the jobs, then a gap review) is carried on
//! the same way: its Jobs and Gap review steps stay as its record has
//! them, and nothing more of them runs.

use std::sync::Arc;

use polywright_backend::SpecialistDefinition;
use polywright_backend::tools::DispatchArgs;
use polywright_core::creation::CreationRecord;
use polywright_core::jobs::Seen;
use polywright_core::task::{TaskRecord, TaskStatus};
use polywright_core::worker::Event;
use polywright_core::{ConversationId, TaskId};

use crate::service::Service;
use crate::tasks::{After, Caller, Launch};

impl Service {
    /// Setting up is over: say so, with what it made, then offer a new
    /// project its first step ([`crate::first_step`]). While an agent the
    /// proposal names is still being designed it is not over yet: the
    /// last agent's end finishes it ([`crate::setup_agents`]). Nor while
    /// its live view client's coder is held: that is a start withheld,
    /// so setting up is paused, and continuing it starts the coder,
    /// then finishes ([`crate::setup_pause`]).
    pub(crate) fn finish_creation(&self, home: ConversationId) {
        if self.with_record(CreationRecord::live_view_held) == Some(true) {
            self.withhold();
            return;
        }
        let Some(record) = self.finish_record() else {
            return;
        };
        self.unpause();
        if let Some(record) = &record {
            self.say_set_up(&home, record);
        }
        let made = self.setup_made();
        self.emit(Event::CreationFinished {
            conversation: home.clone(),
            made,
        });
        self.offer_first_step(&home);
    }

    /// Start a task that plays `part` in setting up, or in updating the
    /// panels, in the conversation `home`, with no call waiting for it.
    pub(crate) fn launch_in(
        self: &Arc<Self>,
        home: &ConversationId,
        part: &str,
        args: DispatchArgs,
        definition: SpecialistDefinition,
        context: Vec<(String, String)>,
    ) -> Result<TaskId, String> {
        let home = home.clone();
        if let Some(problem) = self.run_problem() {
            return Err(problem);
        }
        let project = crate::context::project_block(self.manifest().as_ref(), &self.project.name);
        let mut context = context;
        context.push(("project".to_string(), project));
        self.launch_task(Launch {
            args,
            definition,
            conversation: home.clone(),
            caller: Some(Caller {
                conversation: home,
                call: format!("setup-{part}"),
                after: After::Setup(part.to_string()),
            }),
            scout: None,
            context,
            allow: Vec::new(),
            filing: false,
            resolving: None,
        })
    }

    /// A task of setting up ended while nobody was following it as such
    /// (picked up after a restart): carry on from it, by the part the
    /// record says it plays.
    pub(crate) fn setup_task_ended(self: &Arc<Self>, task: &TaskRecord) {
        let Some(record) = self.creation_record() else {
            return;
        };
        let part = record
            .tasks
            .iter()
            .find(|(_, id)| **id == task.id)
            .map(|(part, _)| part.clone());
        if let Some(part) = part {
            self.setup_part_ended(&part, task);
        }
    }

    /// The task `task`, playing `part` in setting up, ended: take what it
    /// handed back. A part of an older setup (its jobs, its panel
    /// designer) is not carried on.
    pub(crate) fn setup_part_ended(self: &Arc<Self>, part: &str, task: &TaskRecord) {
        if part.starts_with(crate::limit_scout::LIMIT_PART) {
            return self.limit_scouted(part, task);
        }
        if part == polywright_core::creation::MODEL_TASK {
            self.model_designed(task);
        }
    }

    /// The project's kinds and agents now, by id.
    pub(crate) fn seen(&self) -> Seen {
        let kinds = self.store.load_kinds().unwrap_or_default();
        Seen {
            kinds: kinds.iter().map(|kind| kind.id.to_string()).collect(),
            agents: self
                .project_specialists()
                .into_iter()
                .map(|agent| agent.id)
                .collect(),
        }
    }
}

/// What a setup task is dispatched with.
pub(crate) fn setup_args(specialist: &str, title: &str, task: String) -> DispatchArgs {
    DispatchArgs {
        copy: Vec::new(),
        repairing: None,
        specialist: specialist.to_string(),
        title: title.to_string(),
        task,
        constraints: Vec::new(),
        acceptance: Vec::new(),
        live_view: false,
        items: Vec::new(),
        target: None,
        new_panels: Vec::new(),
        focus: None,
        ambiguous: false,
        animation: None,
        slot: None,
        count: None,
        missing: false,
        file: None,
        inputs: Default::default(),
    }
}

/// What a task handed back, read as `T`, when it succeeded.
pub(crate) fn answer<T: serde::de::DeserializeOwned>(task: &TaskRecord) -> Option<T> {
    let result = task
        .result
        .as_ref()
        .filter(|_| task.status == TaskStatus::Succeeded)?;
    serde_json::from_str(result.summary.trim()).ok()
}

#[cfg(test)]
mod tests;
