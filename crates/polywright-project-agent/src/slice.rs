//! Setting a project up slice first: design, then a small working slice,
//! then the jobs that recur, then panels for those jobs, then a review of
//! what they leave uncovered.
//!
//! Panels planned from a description guess at what the work needs; panels
//! planned from a real slice of the project fit it. Once the interview
//! ends (the design accepted, its starting setup landed), a new project
//! goes through these steps, each kept in its creation record so a restart
//! picks it up where it was ([`next`] decides from the record alone):
//!
//! 1. **Slice plan** ([`CreationStep::SlicePlan`]): the slice planner, on
//!    open work, plans the smallest version that works end to end, from the
//!    design and what its domain profile says a slice is
//!    ([`polywright_core::project_map::domains::DomainProfile::slice`]).
//!    PolyWright prices it from the models' catalog prices
//!    ([`crate::slice_build::cost`]).
//! 2. **Approval** ([`CreationStep::ApproveSlice`]), a spending decision
//!    that follows the user's autonomy ([`policy::ask_before_dispatch`]):
//!    Guide me and Balanced are asked, with the plan and its cost;
//!    Autonomous goes ahead and is told what it costs. The user can also
//!    skip the slice, or say what to change, which plans it again.
//! 3. **Slice build** ([`CreationStep::SliceBuild`], defined work): small
//!    pieces, each started as soon as what it reads is over
//!    ([`crate::slice_build`]).
//! 4. **Jobs** ([`CreationStep::Jobs`]): the job deriver, on open work,
//!    lists the jobs that recur, saved as the project's [`Jobs`].
//! 5. **Panels** ([`CreationStep::Panels`]): the panel designer, planning
//!    from the jobs and the real items (its `jobs` input).
//! 6. **Gap review** ([`CreationStep::GapReview`], [`crate::gaps`]).
//!
//! A project that already exists is its own slice: it starts at its jobs.
//! A catalog with no job deriver sets projects up as before, panels
//! straight from the design.

use std::sync::{Arc, PoisonError};

use polywright_backend::SpecialistDefinition;
use polywright_backend::tools::{DispatchArgs, SlicePlanned};
use polywright_core::conversation::{
    Answer, CreatorMode, MessageContent, NoticeTone, Question, QuestionOption, Role,
};
use polywright_core::creation::{CreationRecord, JOBS_TASK, SLICE_PART, SLICE_PLAN_TASK};
use polywright_core::decision::{DecisionCategory, DecisionStatus, Door, Impact};
use polywright_core::jobs::{Jobs, JobsDerived, Seen};
use polywright_core::project_map::domains;
use polywright_core::task::{TaskRecord, TaskStatus};
use polywright_core::worker::{CreationStep, StepState};
use polywright_core::{ConversationId, QuestionId, TaskId};

use crate::context;
use crate::generate::{Designer, Generation};
use crate::policy;
use crate::service::Service;
use crate::tasks::{After, Caller, Launch};
use crate::turn::conversation;

/// What setting up slice first does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Next {
    /// Plan the slice.
    PlanSlice,
    /// Ask for (or take) approval to build it.
    Approve,
    /// Start what building it needs next.
    Build,
    /// Work out the jobs.
    DeriveJobs,
    /// Plan and build the panels from the jobs.
    Panels,
    /// Review what the panels leave uncovered.
    Review,
    /// Say setting up is over.
    Finish,
    /// Wait for a task or the user.
    Wait,
}

/// The steps a slice-first setup shows besides the first three, for a new
/// project (`slice`) or one that already exists.
pub(crate) fn shown_steps(slice: bool) -> Vec<CreationStep> {
    let mut steps = Vec::new();
    if slice {
        steps.extend([
            CreationStep::SlicePlan,
            CreationStep::ApproveSlice,
            CreationStep::SliceBuild,
        ]);
    }
    steps.extend([CreationStep::Jobs, CreationStep::GapReview]);
    steps
}

/// What setting up does next, by `record` alone, where a new project builds
/// a slice when `slices` (the catalog has a slice planner).
pub(crate) fn next(record: &CreationRecord, slices: bool) -> Next {
    let slice = slices && record.mode == CreatorMode::NewProject;
    let pending = |step: CreationStep| !record.settled(step);
    let started = |part: &str| record.task(part).is_some();
    // A project that already exists is its own slice: its slice's steps
    // never run, and never show.
    if slice && pending(CreationStep::SlicePlan) {
        return match started(SLICE_PLAN_TASK) {
            true => Next::Wait,
            false => Next::PlanSlice,
        };
    }
    if slice && pending(CreationStep::ApproveSlice) {
        return match record.approval {
            Some(_) => Next::Wait,
            None => Next::Approve,
        };
    }
    if slice && pending(CreationStep::SliceBuild) {
        return Next::Build;
    }
    if pending(CreationStep::Jobs) {
        return match started(JOBS_TASK) {
            true => Next::Wait,
            false => Next::DeriveJobs,
        };
    }
    if pending(CreationStep::Panels) {
        return Next::Panels;
    }
    if pending(CreationStep::GapReview) {
        return Next::Review;
    }
    Next::Finish
}

/// What the slice planner is asked, for a project of `domain` (its
/// profile's slice, when one is known).
pub(crate) fn slice_task(domain: Option<&domains::DomainProfile>) -> String {
    let what = match domain {
        Some(domain) => format!(
            "For {} work, a slice is {}. Fit it to this project's design: its kinds, agents \
             and workflow.",
            domain.name, domain.slice
        ),
        None => "Its kind of work has no slice of its own in PolyWright: make it the smallest \
                 version of the design's main workflow, from its first step to its last, once."
            .to_string(),
    };
    format!("{SLICE_TASK}\n\n{what}")
}

/// How the slice planner's task starts.
pub(crate) const SLICE_TASK: &str = "Plan this new project's slice: the smallest version of it \
    that works end to end, with real items, real media made by its own agents at each part's \
    spec, and the code or files that make it run.";

/// What the job deriver is asked.
pub(crate) const JOBS_TASK_TEXT: &str = "List the jobs that recur in this project: what its \
    user does again and again, how often, and whether each needs a panel (eyes or hands) or \
    only a request to an agent. The panels are planned from them.";

/// How the panel designer's request goes on when it plans from the jobs.
pub(crate) const FROM_JOBS: &str = "Plan the panels from `jobs`, the jobs that recur in this \
    project and its real items, not from the description: every job that needs a panel gets \
    one, and each panel's editors bind to the real items.";

/// The approval's prompt starts so.
pub(crate) const APPROVE_PROMPT: &str = "Build a small working slice of the project first?";

/// What the ApproveSlice step says while it waits for the user.
pub(crate) const WAITING_APPROVAL: &str = "Waiting for you: approve the slice and its cost";

/// What the ApproveSlice step says when the user's autonomy approved it.
pub(crate) const AUTO_APPROVED: &str = "Approved, as your autonomy setting allows";

/// The SlicePlan step's failure when no plan came back.
pub(crate) const NO_SLICE: &str = "The slice planner didn't hand back a slice, so the panels \
    are planned from the design instead.";

/// The Jobs step's failure when no jobs came back.
pub(crate) const NO_JOBS: &str = "The job deriver didn't hand back the project's jobs, so the \
    panels are planned from the design instead.";

/// Why a slice part could not start: there is no Project Agent
/// conversation yet.
pub(crate) const NO_HOME: &str = "Setting up has no conversation to run in yet.";

impl Service {
    /// Whether projects are set up slice first: the catalog has a job
    /// deriver.
    pub(crate) fn slice_first(&self) -> bool {
        !self.catalog.job_deriver.graph.is_null()
    }

    /// Whether a new project builds a slice: the catalog has a slice
    /// planner.
    pub(crate) fn slices(&self) -> bool {
        !self.catalog.slice_planner.graph.is_null()
    }

    /// Show the steps a slice-first setup adds, pending, for a project
    /// set up in `mode`.
    pub(crate) fn announce_slice_steps(&self, mode: CreatorMode) {
        let slice = self.slices() && mode == CreatorMode::NewProject;
        for step in shown_steps(slice) {
            self.progress(step, StepState::Pending, None);
        }
    }

    /// Carry setting up slice first on from where its record says it is:
    /// start what comes next, or wait for what is running. Nothing when the
    /// project is not set up slice first, or the interview has not ended.
    pub(crate) fn advance_setup(self: &Arc<Self>) {
        let _advancing = self
            .advancing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let record = self.creation_record().filter(|record| record.slice_first);
        let found = record.and_then(|record| Some((record.agent.clone()?, record)));
        let Some((home, record)) = found.filter(|(_, record)| !record.finished) else {
            return;
        };
        // A live view that waited for the slice starts once it is built.
        let built = self.slices()
            && record.mode == CreatorMode::NewProject
            && record.settled(CreationStep::SliceBuild);
        if built && record.live_view.is_some() {
            self.start_live_view(&home);
        }
        match next(&record, self.slices()) {
            Next::PlanSlice => self.plan_slice(&record),
            Next::Approve => self.approve_slice(&home, &record),
            Next::Build => self.build_slice(&record),
            Next::DeriveJobs => self.derive_jobs(&record),
            Next::Panels => self.panels_from_jobs(&home, &record),
            Next::Review => self.review_gaps(&home, &record),
            Next::Finish => self.finish_setup(home),
            Next::Wait => {}
        }
    }

    /// Start a task that plays `part` in setting up, in the Project Agent's
    /// conversation, with no call waiting for it.
    pub(crate) fn launch_part(
        self: &Arc<Self>,
        part: &str,
        args: DispatchArgs,
        definition: SpecialistDefinition,
        context: Vec<(String, String)>,
    ) -> Result<TaskId, String> {
        let home = self.creation_record().and_then(|record| record.agent);
        let home = home.ok_or_else(|| NO_HOME.to_string())?;
        self.launch_in(&home, part, args, definition, context)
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
        let project = context::project_block(self.manifest().as_ref(), &self.project.name);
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
        if part.starts_with(crate::probe::PROBE_PART) {
            return self.probe_ended(part, task);
        }
        if part == polywright_core::creation::MODEL_TASK {
            return self.model_designed(task);
        }
        let Some(record) = self.creation_record() else {
            return;
        };
        if !record.slice_first {
            return;
        }
        // The panel designer's end is the generation's
        // ([`Service::designer_finished`]), which carries setting up on.
        match part {
            SLICE_PLAN_TASK if !record.settled(CreationStep::SlicePlan) => {
                self.slice_planned(task);
            }
            JOBS_TASK if !record.settled(CreationStep::Jobs) => self.jobs_derived(task),
            piece if piece.starts_with(SLICE_PART) && piece != SLICE_PLAN_TASK => {
                self.piece_ended(piece, task);
            }
            _ => return,
        }
        self.advance_setup();
    }

    /// Start the slice planner.
    fn plan_slice(self: &Arc<Self>, record: &CreationRecord) {
        let kind = self.manifest().and_then(|manifest| manifest.kind);
        let map = self.project_map();
        let domain = map
            .domains
            .iter()
            .find_map(|found| domains::profile(&found.domain))
            .or_else(|| domains::named(kind.as_deref().unwrap_or_default()));
        let mut request = record.panels_request.clone().unwrap_or_default();
        if let Some(notes) = &record.slice_notes {
            request.push_str(&format!(
                "\n\nWhat the user asked to change about the last slice plan: {notes}"
            ));
        }
        let args = setup_args(
            &self.catalog.slice_planner.id,
            "Plan the project's slice",
            slice_task(domain),
        );
        let context = vec![
            ("request".to_string(), request),
            ("kinds".to_string(), self.kinds_input()),
            ("workflow".to_string(), self.workflow_input()),
        ];
        let definition = self.catalog.slice_planner.clone();
        self.progress(CreationStep::SlicePlan, StepState::Running, None);
        if let Err(problem) = self.launch_part(SLICE_PLAN_TASK, args, definition, context) {
            self.no_slice(&problem);
            self.advance_after_lock();
        }
    }

    /// No slice could be planned, for `problem`: the slice's steps are
    /// over, and the jobs come from the design.
    fn no_slice(&self, problem: &str) {
        let failed = StepState::Failed(NO_SLICE.to_string());
        self.progress(CreationStep::SlicePlan, failed, Some(problem.to_string()));
        self.progress(CreationStep::ApproveSlice, StepState::Skipped, None);
        self.progress(CreationStep::SliceBuild, StepState::Skipped, None);
    }

    /// The slice planner ended: keep its slice and what it would cost, or
    /// say there is none.
    fn slice_planned(&self, task: &TaskRecord) {
        let planned = answer::<SlicePlanned>(task);
        let Some(plan) = planned else {
            return self.no_slice(&crate::context::status_label(&task.status));
        };
        // A data part planned as a stub goes to the agent that makes it.
        let plan = self.real_data(plan);
        let cost = self.slice_cost(&plan);
        let value = serde_json::to_value(&plan).ok();
        self.change_record(&mut |record| {
            record.slice.clone_from(&value);
            record.slice_cost = Some(cost.clone());
        });
        let detail = format!(
            "{} items, {} media, {} code pieces",
            plan.items.len(),
            plan.media.len(),
            plan.code.len()
        );
        self.progress(CreationStep::SlicePlan, StepState::Done, Some(detail));
    }

    /// Ask the user to approve building the slice, or take their autonomy's
    /// approval and say what it costs.
    fn approve_slice(self: &Arc<Self>, home: &ConversationId, record: &CreationRecord) {
        let plan = record
            .slice
            .clone()
            .and_then(|slice| serde_json::from_value::<SlicePlanned>(slice).ok())
            .unwrap_or_default();
        let cost = record.slice_cost.clone().unwrap_or_default();
        let words = plan_words(&plan, &cost);
        if policy::ask_before_dispatch(&self.preferences(), true) {
            let question = approval_question(&words);
            let id = question.id.clone();
            {
                let mut state = self.state();
                let conversation = conversation(&mut state, home);
                let content = MessageContent::Question(question);
                self.post(home, conversation, Role::Agent, content);
            }
            self.change_record(&mut |record| record.approval = Some(id.clone()));
            let detail = Some(WAITING_APPROVAL.to_string());
            return self.progress(CreationStep::ApproveSlice, StepState::Running, detail);
        }
        self.notice(
            home,
            format!("Building a small working slice first.\n\n{words}"),
        );
        self.change_record(&mut |record| record.approved = true);
        let detail = Some(AUTO_APPROVED.to_string());
        self.progress(CreationStep::ApproveSlice, StepState::Done, detail);
        self.advance_after_lock();
    }

    /// Carry on once the lock held by the caller's caller is let go.
    fn advance_after_lock(self: &Arc<Self>) {
        self.spawn(Box::new(|service| service.advance_setup()));
    }

    /// Post `text` as a notice in the conversation `id`.
    pub(crate) fn notice(&self, id: &ConversationId, text: String) {
        let mut state = self.state();
        let conversation = conversation(&mut state, id);
        let tone = NoticeTone::Success;
        self.post(
            id,
            conversation,
            Role::System,
            MessageContent::Notice { text, tone },
        );
    }

    /// Whether `question` is the slice's approval, which setting up waits
    /// on.
    pub(crate) fn asks_approval(&self, question: &QuestionId) -> bool {
        self.creation_record()
            .and_then(|record| record.approval)
            .is_some_and(|asked| asked == *question)
    }

    /// The user answered the slice's approval in `id` with `answer` (in
    /// words, `choice`): build it, skip it, or plan it again with what they
    /// said.
    pub(crate) fn approval_answered(
        self: &Arc<Self>,
        id: &ConversationId,
        question: &Question,
        answer: &Answer,
        choice: &str,
    ) {
        let (status, detail) = match answer {
            Answer::Option(0) => {
                self.change_record(&mut |record| {
                    record.approval = None;
                    record.approved = true;
                });
                self.progress(CreationStep::ApproveSlice, StepState::Done, None);
                (DecisionStatus::Accepted, None)
            }
            Answer::Option(_) => {
                self.change_record(&mut |record| record.approval = None);
                let skipped = Some("Skipped".to_string());
                self.progress(CreationStep::ApproveSlice, StepState::Done, skipped);
                self.progress(CreationStep::SliceBuild, StepState::Skipped, None);
                (DecisionStatus::Rejected, None)
            }
            Answer::Text(words) => {
                let words = words.clone();
                self.change_record(&mut |record| {
                    record.approval = None;
                    record.slice = None;
                    record.slice_cost = None;
                    record.slice_notes = Some(words.clone());
                    record.tasks.remove(SLICE_PLAN_TASK);
                });
                self.progress(CreationStep::ApproveSlice, StepState::Pending, None);
                let again = Some("Planning it again with your changes".to_string());
                (DecisionStatus::Rejected, again)
            }
        };
        if detail.is_some() {
            self.progress(CreationStep::SlicePlan, StepState::Running, detail);
        }
        self.decided(id, question, choice, status);
        self.advance_setup();
    }

    /// Start the job deriver, on the slice or on the project as it is.
    fn derive_jobs(self: &Arc<Self>, record: &CreationRecord) {
        let args = setup_args(
            &self.catalog.job_deriver.id,
            "Work out the project's jobs",
            JOBS_TASK_TEXT.to_string(),
        );
        let context = vec![
            ("slice".to_string(), self.slice_words(record)),
            ("kinds".to_string(), self.kinds_input()),
            ("workflow".to_string(), self.workflow_input()),
        ];
        let definition = self.catalog.job_deriver.clone();
        self.progress(CreationStep::Jobs, StepState::Running, None);
        if let Err(problem) = self.launch_part(JOBS_TASK, args, definition, context) {
            let failed = StepState::Failed(NO_JOBS.to_string());
            self.progress(CreationStep::Jobs, failed, Some(problem));
            self.advance_after_lock();
        }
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
        let jobs = Jobs::derived(derived, self.seen());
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
    /// until now, waits with the request, and starts.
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
                _ => false,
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

    /// Setting up is over: say so.
    fn finish_setup(&self, home: ConversationId) {
        self.change_record(&mut |record| record.finished = true);
        let made = self.setup_made();
        self.emit(polywright_core::worker::Event::CreationFinished {
            conversation: home,
            made,
        });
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

/// The panel designer's request once the jobs are in: the design the user
/// accepted, and to plan from the jobs.
pub(crate) fn panels_request(record: &CreationRecord) -> String {
    let design = record.panels_request.clone().unwrap_or_default();
    format!("{design}\n\n{FROM_JOBS}").trim_start().to_string()
}

/// The slice in words, for the user: what it is, its pieces, and its cost.
pub(crate) fn plan_words(plan: &SlicePlanned, cost: &str) -> String {
    let mut lines = vec![plan.summary.trim().to_string()];
    let items: Vec<String> = plan
        .items
        .iter()
        .map(|item| format!("{}/{}", item.kind, item.item))
        .collect();
    if !items.is_empty() {
        lines.push(format!("Items: {}.", items.join(", ")));
    }
    for media in &plan.media {
        lines.push(format!(
            "- {} ({}): {}",
            media.item,
            media.agent,
            media.what.trim()
        ));
    }
    for code in &plan.code {
        lines.push(format!("- Code: {}", code.what.trim()));
    }
    for later in &plan.deferred {
        lines.push(format!(
            "- Later: {} ({})",
            later.what.trim(),
            later.why.trim()
        ));
    }
    if !cost.is_empty() {
        lines.push(format!("Estimated cost: {cost}"));
    }
    lines.join("\n")
}

/// The question asking to build the slice described in `words`: a spending
/// decision.
pub(crate) fn approval_question(words: &str) -> Question {
    Question {
        id: QuestionId::generate(),
        prompt: format!(
            "{APPROVE_PROMPT} Its panels are then planned from what it shows the work to \
             be.\n\n{words}"
        ),
        options: vec![
            QuestionOption {
                label: "Build it".to_string(),
                description: "Build the slice, its media at each part's spec, then plan the \
                              panels from it."
                    .to_string(),
            },
            QuestionOption {
                label: "Skip the slice".to_string(),
                description: "Plan the panels from the design alone, spending nothing on media."
                    .to_string(),
            },
        ],
        recommended: None,
        allow_free_text: true,
        long_answer: false,
        door: policy::door(DecisionCategory::Spending, Door::TwoWay),
        category: DecisionCategory::Spending,
        impact: Impact::High,
    }
}

#[cfg(test)]
mod tests;
