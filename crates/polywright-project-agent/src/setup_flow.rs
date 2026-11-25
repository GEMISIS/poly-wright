//! Setting a project up through its jobs: the jobs that recur, then panels
//! for those jobs, then a review of what they leave uncovered.
//!
//! Panels planned from a description guess at what the work needs; panels
//! planned from the project's jobs fit it. Once the interview ends (the
//! design accepted, its starting setup landed), a project goes through
//! these steps, each kept in its creation record so a restart picks it up
//! where it was ([`next`] decides from the record alone):
//!
//! 1. **Jobs** ([`CreationStep::Jobs`]): the job deriver, on open work,
//!    lists the jobs that recur, saved as the project's [`Jobs`], once the
//!    interview has ended: at once for a project with nothing to scaffold
//!    (one adopted in place reads its own files), and for one with a
//!    scaffold once the scaffold is in whole: not after one that failed,
//!    or whose landing is still being settled ([`crate::scaffold_wait`],
//!    issue #326). A job's commands come only from
//!    the project's own files and the starting setup the user accepted
//!    (its `proposal` input), and an empty tree names none: in live run 9
//!    (issue #308) the jobs, worked out beside the scaffolder, came back
//!    with no run or test line 44 seconds before the scaffold whose README
//!    named both, and setup left no button that builds, runs or tests. A
//!    job that runs a command and has none says why
//!    ([`polywright_core::jobs::Job::commandless`]), and needs no panel.
//! 2. **Panels** ([`CreationStep::Panels`]): the panel designer, planning
//!    from the jobs and the real items (its `jobs` input), and from the
//!    command items made of the jobs' commands just before it starts
//!    ([`crate::seed_commands`]), each a Run button. It waits until
//!    every agent the proposal names is made or could not be, a design
//!    waiting for the user's OK included ([`panels_wait`], said on the
//!    step as [`AWAITING_AGENTS`]): the last agent's end, or the user's OK
//!    on the last design, starts it ([`crate::setup_agents`]).
//! 3. **Gap review** ([`CreationStep::GapReview`], [`crate::gaps`]).
//!
//! A catalog with no job deriver sets projects up as before, panels
//! straight from the design, and its panels wait for the agents the same
//! way ([`Service::start_designer`]).
//!
//! The panels wait because a button or a status view naming an agent not
//! saved yet is rejected. In the live setup run of 2026-11-11 (a Godot
//! scaffold on OpenRouter) the panel designer started a minute and a half
//! before the first agent was saved, every agent button it wrote was
//! rejected ("No agent named composer exists in the project"), and the gap
//! review then reported a missing button for each of the six agents.

use std::sync::{Arc, PoisonError};

use polywright_backend::SpecialistDefinition;
use polywright_backend::tools::DispatchArgs;
use polywright_core::creation::{CreationRecord, JOBS_TASK, PANELS_TASK};
use polywright_core::jobs::{Jobs, JobsDerived, Seen};
use polywright_core::task::{TaskRecord, TaskStatus};
use polywright_core::worker::{CreationStep, Event, StepState};
use polywright_core::{ConversationId, TaskId};

use crate::generate::{Designer, Generation};
use crate::service::Service;
use crate::tasks::{After, Caller, Launch};
use crate::turn::conversation;

/// What setting up does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Next {
    /// Work out the jobs.
    DeriveJobs,
    /// Plan and build the panels from the jobs.
    Panels,
    /// Review what the panels leave uncovered.
    Review,
    /// Say setting up is over.
    Finish,
    /// Wait for the agents the proposal names before planning the panels.
    AwaitAgents,
    /// Wait for a task or the user.
    Wait,
}

/// The steps setting up through the jobs shows besides the first ones.
pub(crate) fn shown_steps() -> [CreationStep; 2] {
    [CreationStep::Jobs, CreationStep::GapReview]
}

/// What setting up does next, by `record` alone.
pub(crate) fn next(record: &CreationRecord) -> Next {
    let pending = |step: CreationStep| !record.settled(step);
    if pending(CreationStep::Jobs) {
        return match record.task(JOBS_TASK).is_some() {
            true => Next::Wait,
            false => Next::DeriveJobs,
        };
    }
    if pending(CreationStep::Panels) {
        return match panels_wait(record) {
            true => Next::AwaitAgents,
            false => Next::Panels,
        };
    }
    // The gap review waits for an agent still being designed (one tried
    // again after the panels): it would have no panel planned for it.
    if pending(CreationStep::GapReview) {
        return match record.agents_over() {
            true => Next::Review,
            false => Next::Wait,
        };
    }
    Next::Finish
}

/// Whether the panels of `record`'s setup wait for its agents: not yet
/// planned, nor started (no panel designer task recorded, the step not
/// running), while an agent the proposal names is still being designed
/// or its design waits for the user's OK. A step already started is never
/// held back, so a failed agent tried again, or a restart, can't turn a
/// running Panels row back into waiting.
pub(crate) fn panels_wait(record: &CreationRecord) -> bool {
    !panels_begun(record) && !record.agents_settled()
}

/// Whether the panels of `record`'s setup were planned, or have started
/// to be (a panel designer task recorded, or the step running), or setting
/// up is over: an agent made from now on is not in their plan.
pub(crate) fn panels_begun(record: &CreationRecord) -> bool {
    record.finished
        || record.settled(CreationStep::Panels)
        || record.task(PANELS_TASK).is_some()
        || record
            .step(CreationStep::Panels)
            .is_some_and(|known| known.state == StepState::Running)
}

/// What the job deriver is asked.
pub(crate) const JOBS_TASK_TEXT: &str = "List the jobs that recur in this project: what its \
    user does again and again, how often, and whether each needs a panel (eyes or hands) or \
    only a request to an agent. The panels are planned from them.";

/// How the panel designer's request goes on when it plans from the jobs.
pub(crate) const FROM_JOBS: &str = "Plan the panels from `jobs`, the jobs that recur in this \
    project and its real items, not from the description: every job that needs a panel gets \
    one, and each panel's editors bind to the real items.";

/// What the Panels step says while it waits for the agents the proposal
/// names.
pub(crate) const AWAITING_AGENTS: &str = "Waiting for the agents to be made";

/// The Jobs step's failure when no jobs came back.
pub(crate) const NO_JOBS: &str = "The job deriver didn't hand back the project's jobs, so the \
    panels are planned from the design instead.";

impl Service {
    /// Whether projects are set up through their jobs: the catalog has a
    /// job deriver, and still makes panels the retired way
    /// ([`crate::retired_panels`]).
    pub(crate) fn jobs_first(&self) -> bool {
        self.legacy_panels() && !self.catalog.job_deriver.graph.is_null()
    }

    /// Show the steps setting up through the jobs adds, pending.
    pub(crate) fn announce_setup_steps(&self) {
        for step in shown_steps() {
            self.progress(step, StepState::Pending, None);
        }
    }

    /// Carry setting up on from where its record says it is: start what
    /// comes next, or wait for what is running. Nothing when the project
    /// is not set up through its jobs, or the interview has not ended.
    pub(crate) fn advance_setup(self: &Arc<Self>) {
        let _advancing = self
            .advancing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let record = self.creation_record().filter(|record| record.jobs_first);
        let found = record.and_then(|record| Some((record.agent.clone()?, record)));
        let Some((home, record)) = found.filter(|(_, record)| !record.finished) else {
            return;
        };
        match next(&record) {
            Next::DeriveJobs => {
                // How the scaffold stands, read once for this start
                // ([`crate::scaffold_wait`]): one not yet in the project
                // whole holds them.
                let scaffold = self.scaffold_standing(&record);
                if self.scaffold_holds(&record, scaffold) {
                    return;
                }
                // Read back, the jobs wait for the user to continue.
                if !self.withhold() {
                    self.derive_jobs(&home, scaffold.proposal_counts());
                }
            }
            Next::Panels => self.panels_from_jobs(&home, &record),
            Next::Review => self.review_gaps(&home, &record),
            Next::Finish => self.finish_creation(home),
            Next::AwaitAgents => self.await_agents(&record),
            Next::Wait => {}
        }
    }

    /// Say on the Panels step that it waits for the agents, once.
    pub(crate) fn await_agents(&self, record: &CreationRecord) {
        let said = record.step(CreationStep::Panels).is_some_and(|known| {
            known.state == StepState::Pending && known.detail.as_deref() == Some(AWAITING_AGENTS)
        });
        if !said {
            let detail = Some(AWAITING_AGENTS.to_string());
            self.progress(CreationStep::Panels, StepState::Pending, detail);
        }
    }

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
    /// handed back, then carry on. A part already taken is not taken again.
    pub(crate) fn setup_part_ended(self: &Arc<Self>, part: &str, task: &TaskRecord) {
        if part == crate::gaps::REFRESH_JOBS {
            return self.jobs_refreshed(task);
        }
        if part.starts_with(crate::limit_scout::LIMIT_PART) {
            return self.limit_scouted(part, task);
        }
        if part == polywright_core::creation::MODEL_TASK {
            return self.model_designed(task);
        }
        let Some(record) = self.creation_record() else {
            return;
        };
        if !record.jobs_first {
            return;
        }
        // The panel designer's end is the generation's
        // ([`Service::designer_finished`]), which carries setting up on.
        match part {
            JOBS_TASK if !record.settled(CreationStep::Jobs) => self.jobs_derived(task),
            _ => return,
        }
        self.advance_setup();
    }

    /// Start the job deriver, on the project as it is (the scaffold in,
    /// when there is one), in `home`, the Project Agent's conversation,
    /// with the proposal the user accepted ([`accepted_proposal`]) when
    /// `with_proposal`: its starting setup says what the scaffolder was
    /// told to make runnable. Only beside the scaffold made from it,
    /// whole: with its starting setup not in the project (the user
    /// continued anyway), a line only it names would be counted as it
    /// stands ([`crate::scaffold_wait`]).
    pub(crate) fn derive_jobs(self: &Arc<Self>, home: &ConversationId, with_proposal: bool) {
        let args = setup_args(
            &self.catalog.job_deriver.id,
            "Work out the project's jobs",
            JOBS_TASK_TEXT.to_string(),
        );
        let mut context = vec![
            ("kinds".to_string(), self.kinds_input()),
            ("workflow".to_string(), self.workflow_input()),
        ];
        let record = self.creation_record().filter(|_| with_proposal);
        let proposal = record.as_ref().and_then(accepted_proposal);
        context.extend(proposal.map(|text| (PROPOSAL_INPUT.to_string(), text)));
        let definition = self.catalog.job_deriver.clone();
        self.progress(CreationStep::Jobs, StepState::Running, None);
        if let Err(problem) = self.launch_in(home, JOBS_TASK, args, definition, context) {
            let failed = StepState::Failed(NO_JOBS.to_string());
            self.progress(CreationStep::Jobs, failed, Some(problem));
            self.advance_after_lock();
        }
    }

    /// Carry on once the lock held by the caller's caller is let go.
    fn advance_after_lock(self: &Arc<Self>) {
        self.spawn(Box::new(|service| service.advance_setup()));
    }

    /// The job deriver ended: keep the project's jobs, or say there are
    /// none.
    fn jobs_derived(&self, task: &TaskRecord) {
        let derived = answer::<JobsDerived>(task).filter(|derived| !derived.jobs.is_empty());
        let Some(derived) = derived else {
            let failed = StepState::Failed(NO_JOBS.to_string());
            let detail = crate::context::status_label(&task.status);
            return self.progress(CreationStep::Jobs, failed, Some(detail));
        };
        // The jobs are worked out while the agents the proposal named are
        // still being designed: those count as seen, so none of them is
        // "added" once it lands, and no panel update is offered for it.
        let jobs = Jobs::derived(derived, self.seen_with_planned());
        let problems = jobs.problems();
        if let Err(error) = self.store.save_jobs(&jobs) {
            self.store_failed(&error);
        }
        let panels = jobs.panel_jobs().count();
        let mut detail = format!("{} jobs, {panels} need panels", jobs.jobs.len());
        if !problems.is_empty() {
            detail.push_str(&format!(" ({})", problems.join(" ")));
        }
        self.progress(CreationStep::Jobs, StepState::Done, Some(detail));
    }

    /// The project's kinds and agents now, with the agents the accepted
    /// proposal is still having designed ([`Service::start_agents`]), by id.
    pub(crate) fn seen_with_planned(&self) -> Seen {
        let planned = self.state().starting_agents.keys().cloned().collect();
        self.seen().with(&Seen {
            kinds: Vec::new(),
            agents: planned,
        })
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

    /// Let the panel designer plan from the jobs: its generation, held
    /// until now, waits with the request, and starts. One that waits
    /// already is started again: it was kept waiting, for the user to
    /// continue or for an agent tried again meanwhile, and this is the
    /// one place a setup through its jobs comes back to its panels.
    fn panels_from_jobs(self: &Arc<Self>, home: &ConversationId, record: &CreationRecord) {
        let start = {
            let mut state = self.state();
            let conversation = conversation(&mut state, home);
            let generation = conversation.generation.get_or_insert(Generation {
                designer: Designer::Held,
            });
            match generation.designer {
                Designer::Held => {
                    let request = panels_request(record);
                    generation.designer = Designer::Waiting(request);
                    true
                }
                Designer::Waiting(_) => true,
                Designer::Working(_) | Designer::Ended(_) => false,
            }
        };
        if start {
            self.advance_designer(home.clone());
        }
    }

    /// Start the panel designer in `home` once the caller's lock is let go.
    pub(crate) fn advance_designer(self: &Arc<Self>, home: ConversationId) {
        self.spawn(Box::new(move |service| service.start_designer(&home)));
    }

    /// The project's `jobs` input for the panel designer: its jobs, then
    /// its real items but its commands, each with its parts and which of
    /// its values the code reads ([`crate::tuning`]); `None` before the
    /// jobs were worked out.
    pub(crate) fn jobs_input(&self) -> Option<String> {
        let jobs = self.store.load_jobs().ok().flatten()?;
        let items = self.store.load_all_items().unwrap_or_default();
        let mut text = format!("Jobs:\n{}", jobs.text());
        let tunable = self.tunable_fields();
        let root = &self.project.root;
        let texts = crate::tuning::code_texts(root);
        let none = std::collections::BTreeSet::new();
        let reads = self.store.load_reads().unwrap_or_default();
        let lines: Vec<String> = items
            .iter()
            // Commands are told in `workflow`, with what they run.
            .filter(|item| item.kind.as_str() != polywright_core::kind::COMMAND)
            .take(MAX_ITEMS)
            .map(|item| {
                let parts: Vec<&str> = item.parts.iter().map(|part| part.slot.as_str()).collect();
                let fields = tunable.get(item.kind.as_str()).unwrap_or(&none);
                let mut said = Vec::new();
                if !parts.is_empty() {
                    said.push(format!("parts: {}", parts.join(", ")));
                }
                let read = (!texts.is_empty())
                    .then(|| crate::tuning::read_fields(root, item, &texts, &reads));
                let values = crate::tuning::values_words(fields, read.as_ref());
                if !values.is_empty() {
                    said.push(values);
                }
                match said.is_empty() {
                    true => format!("- {}", item.key()),
                    false => format!("- {} ({})", item.key(), said.join("; ")),
                }
            })
            .collect();
        if !lines.is_empty() {
            text.push_str(&format!("\n\nReal items:\n{}", lines.join("\n")));
        }
        Some(text)
    }
}

/// The most items the `jobs` input lists.
pub(crate) const MAX_ITEMS: usize = 60;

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

/// The job deriver's input that holds the proposal the user accepted.
pub(crate) const PROPOSAL_INPUT: &str = "proposal";

/// The proposal the user accepted, as `record` keeps it in the panel
/// designer's request, with its starting setup: from its lead on
/// ([`crate::generate::ACCEPTED_LEAD`]), without what the designer is
/// asked. `None` when the record keeps none.
pub(crate) fn accepted_proposal(record: &CreationRecord) -> Option<String> {
    let request = record.panels_request.as_deref()?;
    let lead = crate::generate::ACCEPTED_LEAD;
    let (_, proposal) = request.split_once(lead)?;
    Some(format!("{lead}{proposal}"))
}

/// The panel designer's request once the jobs are in: the design the user
/// accepted, and to plan from the jobs.
pub(crate) fn panels_request(record: &CreationRecord) -> String {
    let design = record.panels_request.clone().unwrap_or_default();
    format!("{design}\n\n{FROM_JOBS}").trim_start().to_string()
}

#[cfg(test)]
mod tests;
