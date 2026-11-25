//! Setting a project up, as it is kept while it runs, so that a window
//! closed or a crash mid-setup picks up where it was the next time the
//! project opens: it follows the runs still going, lands their work, starts
//! what comes next, and never repeats a finished step.
//!
//! A new project starts blank. Setting it up saves its design (the
//! proposal), designs its agents, has the scaffolder set up its toolchain
//! and at most a hello-world skeleton, then works out the jobs that recur
//! in it, plans panels for those jobs and reviews what they leave
//! uncovered. No content is made: the user's own requests make that later.
//! A project that already exists goes the same way from its jobs.
//!
//! The record lives in `.polywright/local/creation.json`, which is git
//! ignored (it belongs to this machine). Every field is optional on disk, so
//! a later version can add its own (the panels planner's briefs, say)
//! without breaking a record an earlier one wrote.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::agents::Spend;
use crate::conversation::CreatorMode;
use crate::spend::{CallSpend, cost_words};
use crate::{ConversationId, TaskId};

/// One step of setting a project up after the user accepts the Project
/// Creator's proposal, in the order they run (as the module says).
///
/// Version control is not one of them: the Project Creator asks about it
/// during the interview, and only when the evidence says it is needed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CreationStep {
    /// Saving the project's configuration with its code.
    SaveConfig,
    /// Designing the project's model: its kinds, each part's contract and
    /// spec, and their links, as structured data.
    DesignModel,
    /// Reviewing the model against the request and the contracts, sending
    /// it back to be designed again until it is approved.
    ReviewModel,
    /// Setting up the project's agents: the agent creator designs each one
    /// the proposal names, all at once, beside the scaffolder and the job
    /// deriver once the model is approved. A failed one can be tried again
    /// on its own ([`CreationProgress::retries`]).
    Agents,
    /// The scaffolder setting up a new project's toolchain and, at most,
    /// its hello-world skeleton.
    Scaffold,
    /// Legacy: a record written before 2026-11 may hold it; never emitted.
    SlicePlan,
    /// Legacy: a record written before 2026-11 may hold it; never emitted.
    ApproveSlice,
    /// Legacy: a record written before 2026-11 may hold it; never emitted.
    SliceBuild,
    /// Working out the jobs that recur in the project.
    Jobs,
    /// The Project Agent choosing the workspace's first panels.
    Panels,
    /// Checking every kind, file, agent and job has a place in the panels.
    GapReview,
    /// The coder adding the app's live view client, which the accepted
    /// proposal asked for, started once the starting setup has landed.
    /// It is part of the setup the user approved, so the card shows it and
    /// what it cost: in the live run of 2026-11-10 it was $4.90 of a
    /// $13.50 setup, and the card said nothing of it. "Is set up" does not
    /// wait for it (the live view is an addition the panel gets once it
    /// lands); the card keeps showing it until it ends. Absent when no
    /// live view was approved.
    LiveView,
}

/// Where a [`CreationStep`] stands.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    /// Not started yet.
    Pending,
    /// Working now.
    Running,
    /// Finished.
    Done,
    /// It failed, for this reason in plain words.
    Failed(String),
    /// Not needed for this project.
    Skipped,
}

/// Why setting a project up paused ([`crate::worker::Event::CreationPaused`]):
/// only the user's Continue setting up carries it on from there.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum SetupPause {
    /// It was read back as the project opened, and came to a step that
    /// had not started: opening a project starts none.
    #[default]
    ReadBack,
    /// Its starting setup didn't make it into the project (the scaffolder
    /// failed, was stopped or never started, or its files could not land),
    /// so it stopped before working out the project's commands, in the
    /// session it began in too.
    StartingSetup,
}

/// News about one step of setting a project up.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CreationProgress {
    /// The step.
    pub step: CreationStep,
    /// Where it stands.
    pub state: StepState,
    /// More about it: what a running step is doing now, what a finished one
    /// came to (such as "3 panels"), or the technical detail behind a failure.
    pub detail: Option<String>,
    /// The parts of the step that failed and can each be tried again on
    /// their own, from the user's own gesture: the agents that could not be
    /// made, for [`CreationStep::Agents`]. Empty for any other step.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub retries: Vec<StepRetry>,
}

impl CreationProgress {
    /// News of `step`, standing at `state`, with `detail` and nothing to
    /// try again on its own.
    pub fn new(step: CreationStep, state: StepState, detail: Option<String>) -> Self {
        Self {
            step,
            state,
            detail,
            retries: Vec::new(),
        }
    }
}

/// A part of a step the user acts on by itself: one that failed and can
/// be tried again, or (`awaiting`) one whose design waits for the user's
/// OK, reviewed where its proposal is.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct StepRetry {
    /// Its id: an agent's, for [`CreationStep::Agents`].
    pub id: String,
    /// What the user calls it.
    pub name: String,
    /// It did not fail: its design waits for the user's OK, in the
    /// proposal in the Project Agent's conversation.
    #[serde(default)]
    pub awaiting: bool,
}

/// How an agent the accepted proposal names has come out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentOutcome {
    /// The agent creator is designing it.
    Designing,
    /// Its design is proposed, and waits for the user's OK: nothing runs
    /// for it, and setting up does not finish waiting for it, but its
    /// panels do ([`CreationRecord::agents_settled`]).
    AwaitingApproval,
    /// It is saved in the project.
    Made,
    /// It could not be made, for this reason in plain words.
    Failed(String),
}

/// An agent the accepted proposal names, as setting up keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupAgent {
    /// Its name.
    pub name: String,
    /// The proposal's brief for it, as the agent creator was given it, so
    /// a failed one is tried again with the same brief.
    pub proposal: serde_json::Value,
    /// How it has come out.
    pub outcome: AgentOutcome,
}

/// The work an accepted proposal set out, as setting up keeps it
/// ([`CreationRecord::accepted`]). Each agent's brief is kept once, in
/// [`CreationRecord::agents`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AcceptedWork {
    /// Its workflow steps, as the Project Creator wrote them: their type is
    /// the backend's, which this crate does not see.
    pub steps: Vec<serde_json::Value>,
    /// The ids of the agents it sets up, in the proposal's order.
    pub agents: Vec<String>,
    /// The ids of the agents the proposal named and the user left out of
    /// the plan as they accepted it. Its steps still name them, so the
    /// workflow reads whole; nothing is set up for them, and they are no
    /// step of setting up ([`CreationRecord::agents`] has none of them).
    /// None in a record written before 2026-11-18.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<String>,
}

/// What one task of setting up cost, as the record keeps it, so the setup
/// card's sums read back the same after a restart without walking every
/// task the project has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskSpend {
    /// The step its cost counts toward.
    pub step: CreationStep,
    /// What its run cost, in millionths of a US dollar, as far as it was
    /// priced; `None` while it runs, or, in a record written before
    /// 2026-11-11, once it ended with no cost said at all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub micros: Option<u64>,
    /// Whether part of what its run cost was not priced, so `micros` is a
    /// floor. None in a record written before 2026-11-11.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unpriced: bool,
    /// What the calls PolyWright made for it itself cost (its looks),
    /// kept apart from its run's cost: a look that ends after the task
    /// replaces this, and never what the run cost.
    #[serde(default, skip_serializing_if = "CallSpend::is_empty")]
    pub calls: CallSpend,
    /// Whether it has ended.
    #[serde(default)]
    pub ended: bool,
}

impl TaskSpend {
    /// What it cost: its run, and its calls.
    fn spend(&self) -> Spend {
        let run = Spend {
            priced_micros: self.micros.unwrap_or(0),
            unpriced: self.ended && (self.micros.is_none() || self.unpriced),
            read: self.ended,
        };
        run.and(self.calls.spend())
    }
}

/// What one step's tasks have cost between them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepSpend {
    /// The step.
    pub step: CreationStep,
    /// What its ended tasks cost, in millionths of a US dollar.
    pub micros: u64,
    /// Whether one of its tasks ended with no cost reported, so `micros`
    /// is a floor.
    pub unknown: bool,
    /// Whether one of its tasks still runs.
    pub running: bool,
    /// Its tasks, so the card can tell a request one of them waits on
    /// (the live view client's coder asking to run a command).
    pub tasks: Vec<TaskId>,
}

/// What setting up has cost so far, step by step, from its tasks' own
/// costs, and the setup conversation's turns ([`CreationRecord::spend`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SetupSpend {
    /// Each step that started a task, in the order the steps run.
    pub steps: Vec<StepSpend>,
    /// The turns of the setup conversation: the Project Creator's
    /// interview, and the Project Agent's turns while setting up runs.
    pub turns: CallSpend,
}

impl SetupSpend {
    /// What `step`'s tasks cost, when it started any.
    pub fn step(&self, step: CreationStep) -> Option<&StepSpend> {
        self.steps.iter().find(|known| known.step == step)
    }

    /// What every ended task and every turn cost, in millionths of a US
    /// dollar.
    pub fn total(&self) -> u64 {
        let tasks: u64 = self.steps.iter().map(|step| step.micros).sum();
        tasks.saturating_add(self.turns.priced_micros)
    }

    /// Whether a task of setting up still runs, so the total is so far.
    pub fn running(&self) -> bool {
        self.steps.iter().any(|step| step.running)
    }

    /// Whether a task ended with no cost reported, or a turn could not be
    /// priced, so the total is a floor.
    pub fn unknown(&self) -> bool {
        self.turns.unpriced || self.steps.iter().any(|step| step.unknown)
    }

    /// Whether nothing has cost anything yet: no task started and no turn
    /// was taken.
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty() && self.turns.is_empty()
    }

    /// What setting up has cost, as the setup card's foot and `polywright
    /// chat` both say it: "so far" while it is not `finished` or a task of
    /// it still runs, the cost as [`crate::spend::spend_words`] says one;
    /// none while nothing was spent and nothing is unknown.
    pub fn said(&self, finished: bool) -> Option<String> {
        let cost = cost_words(self.total(), self.unknown())?;
        Some(match !finished || self.running() {
            true => format!("Setup so far: {cost}"),
            false => format!("Setup: {cost}"),
        })
    }
}

/// The steps a record written before 2026-11-10 may hold that no longer
/// run: measuring the media models with a sample each. Each was over
/// before anything after it ran, so it is read as done, and left out.
const RETIRED_STEPS: [&str; 1] = ["measure_media"];

/// One step's news as a record holds it, its step not read yet.
#[derive(Deserialize)]
struct KeptProgress {
    /// The step's name.
    step: String,
    /// Where it stood.
    state: StepState,
    /// More about it.
    detail: Option<String>,
    /// What can be tried again on its own; none in a record written
    /// before 2026-11-10.
    #[serde(default)]
    retries: Vec<StepRetry>,
}

/// Read a record's steps, leaving out the ones that no longer run
/// ([`RETIRED_STEPS`]); any other name a step does not have is refused,
/// naming it.
fn read_steps<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<CreationProgress>, D::Error> {
    let kept = Vec::<KeptProgress>::deserialize(deserializer)?;
    let running = kept
        .into_iter()
        .filter(|one| !RETIRED_STEPS.contains(&one.step.as_str()));
    running
        .map(|one| {
            let name = serde::de::value::StrDeserializer::<D::Error>::new(&one.step);
            Ok(CreationProgress {
                step: CreationStep::deserialize(name)?,
                state: one.state,
                detail: one.detail,
                retries: one.retries,
            })
        })
        .collect()
}

/// The record's file, relative to `.polywright/`.
pub const CREATION_FILE: &str = "local/creation.json";

/// The scaffolder's part, in [`CreationRecord::tasks`].
pub const SCAFFOLD_TASK: &str = "scaffold";

/// The Panels step's part, in [`CreationRecord::tasks`]: the panel
/// designer's task, in a record an older build wrote. Each kind's own
/// panel is made with no task.
pub const PANELS_TASK: &str = "panels";

/// The model designer's part, in [`CreationRecord::tasks`].
pub const MODEL_TASK: &str = "model";

/// The retired job deriver's part, in [`CreationRecord::tasks`] of a
/// record an older build wrote.
pub const JOBS_TASK: &str = "jobs";

/// The live view client's coder's part ([`CreationStep::LiveView`]).
pub const LIVE_VIEW_TASK: &str = "live_view";

/// The retired gap review's second panel designer part, in a record an
/// older build wrote.
pub const GAP_PANELS_TASK: &str = "gap_panels";

/// Setting a project up, as far as it has come.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CreationRecord {
    /// Which Project Creator set it up.
    pub mode: CreatorMode,
    /// The project's name, as the accepted proposal gave it.
    pub name: String,
    /// The Project Creator's interview.
    pub interview: ConversationId,
    /// The proposal's tool call in the interview, which the scaffolder's
    /// result answers.
    pub call: String,
    /// The Project Agent's conversation, once the interview has ended.
    pub agent: Option<ConversationId>,
    /// Each step's latest news, in the order the steps run.
    #[serde(deserialize_with = "read_steps")]
    pub steps: Vec<CreationProgress>,
    /// The tasks setting up runs, by their part in it: [`SCAFFOLD_TASK`],
    /// [`PANELS_TASK`], and whatever parts later steps add.
    pub tasks: BTreeMap<String, TaskId>,
    /// What the retired panel designer was to be asked for. Still written
    /// when a proposal is accepted; nothing reads it.
    pub panels_request: Option<String>,
    /// How the accepted proposal said the project's work flows, with the
    /// agents it sets up, in words, as they stood when it was accepted.
    pub workflow: Option<String>,
    /// The work the accepted proposal set out: its workflow steps and the
    /// order of the agents it sets up. The workflow the agent creator is
    /// told is built from it when it is read, with each agent as
    /// [`Self::agents`] has it then, since [`Self::workflow`] says each is
    /// still being set up (issue #215). None in a record written before
    /// 2026-11-11, which has only those words.
    pub accepted: Option<AcceptedWork>,
    /// The live view the accepted proposal asked for, until the coder that
    /// adds the app's client has started.
    pub live_view: Option<String>,
    /// The panels' briefs, as their planner wrote them.
    pub briefs: Vec<serde_json::Value>,
    /// The panels that have landed in the project, by id.
    pub panels: Vec<String>,
    /// Whether setting up is over.
    pub finished: bool,
    /// Whether it is set up through its jobs: the jobs that recur, then
    /// panels for those jobs and a gap review. Kept so a restart goes on
    /// the same way. Written as `slice_first` by versions before 2026-11.
    #[serde(alias = "slice_first")]
    pub jobs_first: bool,
    /// How many times the panels went back to their planner with what the
    /// gap review found.
    pub gap_rounds: u32,
    /// The agents the accepted proposal names, by id, and how each came
    /// out. None in a record written before 2026-11-10: its agents were
    /// not followed as a step.
    pub agents: BTreeMap<String, SetupAgent>,
    /// Each task setting up started, by its id, with the step its cost
    /// counts toward and what it cost once it ended. None in a record
    /// written before 2026-11-10.
    pub spent: BTreeMap<String, TaskSpend>,
    /// What the setup conversation's turns cost ([`SetupSpend::turns`]).
    /// None in a record written before 2026-11-11.
    pub turns: CallSpend,
}

impl CreationRecord {
    /// A record for setting up `name` with the creator in `mode`, from the
    /// proposal `call` in the `interview`.
    pub fn started(mode: CreatorMode, name: &str, interview: &ConversationId, call: &str) -> Self {
        Self {
            mode,
            name: name.to_string(),
            interview: interview.clone(),
            call: call.to_string(),
            ..Self::default()
        }
    }

    /// A step moved on: replace what was known about it, keeping the steps
    /// in the order they run.
    pub fn progressed(&mut self, progress: CreationProgress) {
        self.steps.retain(|known| known.step != progress.step);
        self.steps.push(progress);
        self.steps.sort_by_key(|known| known.step);
    }

    /// The latest news of `step`, if it has reported.
    pub fn step(&self, step: CreationStep) -> Option<&CreationProgress> {
        self.steps.iter().find(|known| known.step == step)
    }

    /// Whether `step` is over: done, failed or skipped.
    pub fn settled(&self, step: CreationStep) -> bool {
        self.step(step).is_some_and(|known| {
            matches!(
                known.state,
                StepState::Done | StepState::Failed(_) | StepState::Skipped
            )
        })
    }

    /// The task with `part` in setting up, if it has started.
    pub fn task(&self, part: &str) -> Option<&TaskId> {
        self.tasks.get(part)
    }

    /// Whether setting up has begun and is not over.
    pub fn under_way(&self) -> bool {
        !self.finished && !self.steps.is_empty()
    }

    /// Whether every agent the proposal names has come out, made or not:
    /// none is still being designed.
    pub fn agents_over(&self) -> bool {
        self.agents
            .values()
            .all(|agent| agent.outcome != AgentOutcome::Designing)
    }

    /// Whether every agent the proposal names is made or could not be: none
    /// is still being designed, and none waits for the user's OK. The
    /// panels wait for this, so each agent button they plan names an agent
    /// that is saved.
    pub fn agents_settled(&self) -> bool {
        self.agents
            .values()
            .all(|agent| matches!(agent.outcome, AgentOutcome::Made | AgentOutcome::Failed(_)))
    }

    /// Whether the live view client's coder is still to end: setting up
    /// shows it until it does, even once the project is set up. Reopening
    /// the project settles one whose coder ended or was lost meanwhile, so
    /// a record is never kept open by it for good.
    pub fn live_view_open(&self) -> bool {
        self.step(CreationStep::LiveView).is_some() && !self.settled(CreationStep::LiveView)
    }

    /// Whether the live view client's coder is held: the proposal asked
    /// for it and its turn came while setting up was paused (the project
    /// reopened, the user not yet having continued), so its step waits
    /// and nothing of it has started. Continuing setup starts it.
    pub fn live_view_held(&self) -> bool {
        let waits = |known: &CreationProgress| known.state == StepState::Pending;
        self.live_view.is_some() && self.step(CreationStep::LiveView).is_some_and(waits)
    }

    /// Note that `task` started, its cost counting toward `step`.
    pub fn task_started(&mut self, task: &TaskId, step: CreationStep) {
        let spend = TaskSpend {
            step,
            micros: None,
            unpriced: false,
            calls: CallSpend::default(),
            ended: false,
        };
        self.spent.insert(task.0.clone(), spend);
    }

    /// Note that `task` ended, its run having cost `run` and the calls
    /// made for it `calls`, kept apart. Whether it is one of setting up's
    /// that had not ended yet.
    pub fn task_ended(&mut self, task: &TaskId, run: &Spend, calls: CallSpend) -> bool {
        let Some(spend) = self.spent.get_mut(&task.0).filter(|spend| !spend.ended) else {
            return false;
        };
        spend.ended = true;
        spend.micros = Some(run.priced_micros);
        spend.unpriced = run.unpriced;
        spend.calls = calls;
        true
    }

    /// Whether `task` is one of setting up's, and has ended.
    pub fn task_over(&self, task: &TaskId) -> bool {
        self.spent.get(&task.0).is_some_and(|spend| spend.ended)
    }

    /// `task`, ended, has calls that cost `calls` in all after all: one
    /// made for it ended after it did. Only the calls' part changes: what
    /// its run cost, as its end took it, is never lost. Nothing for a task
    /// not setting up's or still running.
    pub fn task_recosted(&mut self, task: &TaskId, calls: CallSpend) {
        if let Some(spend) = self.spent.get_mut(&task.0).filter(|spend| spend.ended) {
            spend.calls = calls;
        }
    }

    /// Whether a turn of `conversation` counts toward setting up: it is the
    /// setup conversation's, the interview or the Project Agent's, and
    /// setting up is not over.
    pub fn counts_turns_of(&self, conversation: &ConversationId) -> bool {
        let setup = self.interview == *conversation || self.agent.as_ref() == Some(conversation);
        setup && !self.finished
    }

    /// A turn of `conversation` made calls that cost `spent`: counted when
    /// it counts toward setting up ([`Self::counts_turns_of`]).
    pub fn turn_spent(&mut self, conversation: &ConversationId, spent: CallSpend) {
        if self.counts_turns_of(conversation) {
            self.turns = self.turns.and(spent);
        }
    }

    /// What setting up has cost so far, step by step.
    pub fn spend(&self) -> SetupSpend {
        let mut steps: BTreeMap<CreationStep, StepSpend> = BTreeMap::new();
        for (id, task) in &self.spent {
            let step = steps.entry(task.step).or_insert(StepSpend {
                step: task.step,
                micros: 0,
                unknown: false,
                running: false,
                tasks: Vec::new(),
            });
            step.tasks.push(TaskId(id.clone()));
            let cost = task.spend();
            step.micros += cost.priced_micros;
            step.unknown |= cost.unpriced;
            step.running |= !task.ended;
        }
        SetupSpend {
            steps: steps.into_values().collect(),
            turns: self.turns,
        }
    }

    /// The agents the proposal names that could not be made, by id.
    pub fn failed_agents(&self) -> Vec<&str> {
        self.agents
            .iter()
            .filter(|(_, agent)| matches!(agent.outcome, AgentOutcome::Failed(_)))
            .map(|(id, _)| id.as_str())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress(step: CreationStep, state: StepState) -> CreationProgress {
        CreationProgress::new(step, state, None)
    }

    #[test]
    fn a_record_keeps_each_step_s_latest_news_in_order() {
        let interview = ConversationId("conv_1".to_string());
        let mut record =
            CreationRecord::started(CreatorMode::NewProject, "web demo", &interview, "call_1");
        assert_eq!(record.name, "web demo");
        assert_eq!(record.interview, interview);
        assert_eq!(record.call, "call_1");
        assert!(!record.under_way(), "nothing has run yet");
        record.progressed(progress(CreationStep::Panels, StepState::Pending));
        record.progressed(progress(CreationStep::SaveConfig, StepState::Running));
        record.progressed(progress(CreationStep::SaveConfig, StepState::Done));
        record.progressed(progress(CreationStep::Scaffold, StepState::Running));
        let order: Vec<CreationStep> = record.steps.iter().map(|known| known.step).collect();
        assert_eq!(
            order,
            [
                CreationStep::SaveConfig,
                CreationStep::Scaffold,
                CreationStep::Panels
            ]
        );
        assert!(record.under_way());
        assert!(record.settled(CreationStep::SaveConfig));
        assert!(!record.settled(CreationStep::Scaffold));
        assert!(!record.settled(CreationStep::Panels));
        record.progressed(progress(
            CreationStep::Scaffold,
            StepState::Failed("no".to_string()),
        ));
        record.progressed(progress(CreationStep::Panels, StepState::Skipped));
        assert!(record.settled(CreationStep::Scaffold));
        assert!(record.settled(CreationStep::Panels));
        record.finished = true;
        assert!(!record.under_way());
    }

    #[test]
    fn the_agents_are_over_once_none_is_still_designed_and_read_back_with_their_retries() {
        let mut record = CreationRecord::default();
        assert!(record.agents_over(), "a record with no agents");
        let agent = |outcome| SetupAgent {
            name: "Composer".to_string(),
            proposal: serde_json::json!({"id": "composer"}),
            outcome,
        };
        record
            .agents
            .insert("composer".to_string(), agent(AgentOutcome::Designing));
        assert!(!record.agents_over());
        record
            .agents
            .insert("composer".to_string(), agent(AgentOutcome::Made));
        assert!(record.agents_over());
        record.agents.insert(
            "artist".to_string(),
            agent(AgentOutcome::Failed("cancelled".to_string())),
        );
        assert!(record.agents_over());
        record
            .agents
            .insert("coder".to_string(), agent(AgentOutcome::AwaitingApproval));
        assert!(record.agents_over(), "a design waiting for the user's OK");
        assert!(
            !record.agents_settled(),
            "the panels wait for the user's OK"
        );
        record
            .agents
            .insert("coder".to_string(), agent(AgentOutcome::Made));
        assert!(record.agents_settled(), "made or could not be");
        record
            .agents
            .insert("coder".to_string(), agent(AgentOutcome::AwaitingApproval));
        assert_eq!(record.failed_agents(), ["artist"]);
        record.progressed(CreationProgress {
            retries: vec![StepRetry {
                id: "artist".to_string(),
                name: "Sprite Artist".to_string(),
                awaiting: false,
            }],
            ..CreationProgress::new(
                CreationStep::Agents,
                StepState::Failed("no".to_string()),
                None,
            )
        });
        let json = serde_json::to_string(&record).unwrap();
        assert_eq!(
            serde_json::from_str::<CreationRecord>(&json).unwrap(),
            record
        );
        // The agents step runs between the model and the scaffold.
        assert!(CreationStep::ReviewModel < CreationStep::Agents);
        assert!(CreationStep::Agents < CreationStep::Scaffold);
        // A record from before 2026-11-10 has neither agents nor retries.
        let old: CreationRecord = serde_json::from_str(
            r#"{"steps": [{"step": "scaffold", "state": "done", "detail": null}]}"#,
        )
        .unwrap();
        assert!(old.agents.is_empty());
        assert!(old.steps[0].retries.is_empty());
    }

    #[test]
    fn the_live_view_is_open_from_its_start_until_it_ends() {
        let mut record = CreationRecord::default();
        assert!(!record.live_view_open(), "no live view was approved");
        record.progressed(progress(CreationStep::LiveView, StepState::Running));
        record.finished = true;
        assert!(record.live_view_open(), "set up, with its coder running");
        // It runs last, after every step that says the project is set up.
        assert!(CreationStep::GapReview < CreationStep::LiveView);
        record.progressed(progress(CreationStep::LiveView, StepState::Done));
        assert!(!record.live_view_open());
        let json = serde_json::to_string(&record).unwrap();
        assert!(json.contains(r#""step":"live_view""#), "{json}");
    }

    #[test]
    fn the_live_view_is_held_while_it_is_wanted_and_its_step_waits() {
        let mut record = CreationRecord::default();
        assert!(!record.live_view_held(), "no live view was approved");
        record.live_view = Some("The app's screen.".to_string());
        assert!(!record.live_view_held(), "its turn has not come");
        record.progressed(progress(CreationStep::LiveView, StepState::Pending));
        assert!(record.live_view_held());
        // Held, it is open: the record is read back for it.
        assert!(record.live_view_open());
        // Started: the request is taken, and the step runs.
        record.live_view = None;
        record.progressed(progress(CreationStep::LiveView, StepState::Running));
        assert!(!record.live_view_held());
        // A waiting step with no request left is not a held one.
        record.progressed(progress(CreationStep::LiveView, StepState::Pending));
        assert!(!record.live_view_held());
    }

    /// A cost of `micros`, all of it priced.
    fn known(micros: u64) -> Spend {
        Spend {
            priced_micros: micros,
            unpriced: false,
            read: true,
        }
    }

    /// A cost of at least `micros`: some part of it was not priced.
    fn floor(micros: u64) -> Spend {
        Spend {
            unpriced: true,
            ..known(micros)
        }
    }

    /// One call that cost `micros`, or that nothing priced.
    fn call(micros: Option<u64>) -> CallSpend {
        CallSpend {
            priced_micros: micros.unwrap_or(0),
            unpriced: micros.is_none(),
            calls: 1,
        }
    }

    /// No calls.
    fn none() -> CallSpend {
        CallSpend::default()
    }

    #[test]
    fn what_setting_up_cost_sums_each_step_s_tasks() {
        let mut record = CreationRecord::default();
        assert_eq!(record.spend(), SetupSpend::default());
        assert_eq!(record.spend().total(), 0);
        let task = |id: &str| TaskId(id.to_string());
        record.task_started(&task("a1"), CreationStep::Agents);
        record.task_started(&task("a2"), CreationStep::Agents);
        record.task_started(&task("view"), CreationStep::LiveView);
        assert!(record.task_ended(&task("a1"), &known(1_200_000), none()));
        assert!(
            !record.task_ended(&task("a1"), &known(9), none()),
            "taken once"
        );
        assert!(
            !record.task_ended(&task("other"), &known(9), none()),
            "not setting up's"
        );
        let spend = record.spend();
        let agents = spend.step(CreationStep::Agents).unwrap();
        assert_eq!((agents.micros, agents.running), (1_200_000, true));
        assert_eq!(agents.tasks, [task("a1"), task("a2")]);
        assert!(spend.running());
        assert!(!spend.unknown());
        assert_eq!(spend.step(CreationStep::Scaffold), None);
        record.task_ended(&task("a2"), &floor(0), none());
        record.task_ended(&task("view"), &known(4_900_000), none());
        let spend = record.spend();
        assert!(!spend.running());
        assert!(spend.unknown(), "a2 said nothing of its cost");
        assert_eq!(spend.total(), 6_100_000);
        // A task whose cost was partly priced keeps the priced part: the
        // step is a floor, never zero; its calls add apart.
        record.task_started(&task("s"), CreationStep::Scaffold);
        record.task_ended(&task("s"), &floor(3_000_000), call(Some(20_000)));
        let scaffold = record.spend();
        let scaffold = scaffold.step(CreationStep::Scaffold).unwrap();
        assert_eq!((scaffold.micros, scaffold.unknown), (3_020_000, true));
        assert_eq!(record.spend().total(), 9_120_000);
        // A task that never ran adds nothing, and nothing unknown.
        record.task_started(&task("j"), CreationStep::Jobs);
        record.task_ended(&task("j"), &Spend::default(), none());
        let jobs = record.spend();
        let jobs = jobs.step(CreationStep::Jobs).unwrap();
        assert_eq!((jobs.micros, jobs.unknown), (0, false));
        // A record written before the unpriced part was kept reads as it
        // did: a cost said whole, or none said at all, unknown.
        let old: TaskSpend =
            serde_json::from_str(r#"{"step":"agents","micros":5,"ended":true}"#).unwrap();
        assert!(!old.unpriced && old.calls.is_empty());
        assert_eq!(old.spend().micros(), Some(5));
        let unsaid: TaskSpend = serde_json::from_str(r#"{"step":"agents","ended":true}"#).unwrap();
        assert_eq!(unsaid.spend().micros(), None);
        let order: Vec<CreationStep> = spend.steps.iter().map(|step| step.step).collect();
        assert_eq!(order, [CreationStep::Agents, CreationStep::LiveView]);
        assert!(serde_json::to_string(&record).unwrap().contains("calls"));
        // The record keeps them, so a restart reads the same sums back.
        let json = serde_json::to_string(&record).unwrap();
        let back: CreationRecord = serde_json::from_str(&json).unwrap();
        assert_eq!(back.spend(), record.spend());
    }

    #[test]
    fn the_setup_conversation_s_turns_count_until_setting_up_is_over() {
        let interview = ConversationId("conv_1".to_string());
        let agent = ConversationId("conv_2".to_string());
        let mut record =
            CreationRecord::started(CreatorMode::NewProject, "web demo", &interview, "call_1");
        assert!(record.spend().is_empty());
        record.turn_spent(&interview, call(Some(300_000)));
        assert!(!record.counts_turns_of(&agent), "not the setup's yet");
        record.turn_spent(&agent, call(Some(9)));
        record.agent = Some(agent.clone());
        record.turn_spent(&agent, call(Some(200_000)));
        let spend = record.spend();
        assert!(!spend.is_empty());
        assert!(spend.steps.is_empty());
        assert_eq!((spend.turns.calls, spend.total()), (2, 500_000));
        assert!(!spend.unknown());
        assert!(!spend.running(), "a turn is no task");
        let a1 = TaskId("a1".to_string());
        record.task_started(&a1, CreationStep::Agents);
        record.task_recosted(&a1, call(Some(5)));
        assert!(!record.task_over(&a1), "still running: nothing to recost");
        record.task_ended(&a1, &known(1_000_000), none());
        assert!(record.task_over(&a1));
        assert_eq!(record.spend().total(), 1_500_000);
        // A call made for it that ended after it did adds to the run's
        // cost, which a recost never loses.
        record.task_recosted(&a1, call(Some(100_000)));
        assert_eq!(record.spend().total(), 1_600_000);
        record.task_recosted(&TaskId("other".to_string()), call(Some(9)));
        record.turn_spent(&agent, call(None));
        assert!(record.spend().unknown(), "a turn nothing priced");
        assert_eq!(record.spend().total(), 1_600_000, "and nothing lost");
        record.finished = true;
        assert!(!record.counts_turns_of(&agent), "setting up is over");
        record.turn_spent(&agent, call(Some(9)));
        assert_eq!(record.spend().turns.calls, 3);
        // Kept with the record, and a record from before reads none.
        let json = serde_json::to_string(&record).unwrap();
        let back: CreationRecord = serde_json::from_str(&json).unwrap();
        assert_eq!(back.spend(), record.spend());
        let old: CreationRecord = serde_json::from_str("{}").unwrap();
        assert!(old.spend().turns.is_empty());
        assert_eq!(old.spend().said(false), None, "nothing spent yet");
        assert_eq!(
            record.spend().said(true).as_deref(),
            Some("Setup: at least $1.60")
        );
        assert_eq!(
            record.spend().said(false).as_deref(),
            Some("Setup so far: at least $1.60")
        );
    }

    #[test]
    fn tasks_are_kept_by_their_part() {
        let mut record = CreationRecord::default();
        assert_eq!(record.task(SCAFFOLD_TASK), None);
        record
            .tasks
            .insert(SCAFFOLD_TASK.to_string(), TaskId("task_s".to_string()));
        assert_eq!(record.task(SCAFFOLD_TASK).unwrap().0, "task_s");
        assert_eq!(record.task(PANELS_TASK), None);
    }

    #[test]
    fn a_record_reads_back_and_tolerates_what_it_does_not_know() {
        let mut record = CreationRecord::default();
        record.progressed(progress(CreationStep::SaveConfig, StepState::Done));
        record.briefs.push(serde_json::json!({"id": "roadmap"}));
        let json = serde_json::to_string(&record).unwrap();
        assert_eq!(
            serde_json::from_str::<CreationRecord>(&json).unwrap(),
            record
        );
        let later: CreationRecord =
            serde_json::from_str(r#"{"name": "x", "builder": {"left": 2}}"#).unwrap();
        assert_eq!(later.name, "x");
        assert!(later.steps.is_empty());
        assert!(!later.jobs_first, "a record from before jobs");
        assert_eq!(
            later.accepted, None,
            "a record from before its work was kept"
        );
        // The work an accepted proposal set out reads back, and a part it
        // leaves out is empty.
        record.accepted = Some(AcceptedWork {
            steps: vec![serde_json::json!({"step": "draw", "by": "user"})],
            agents: vec!["artist".to_string()],
            left_out: Vec::new(),
        });
        let json = serde_json::to_string(&record).unwrap();
        assert!(!json.contains("left_out"), "none left out: {json}");
        let back: CreationRecord = serde_json::from_str(&json).unwrap();
        assert_eq!(back.accepted, record.accepted);
        let partial: CreationRecord =
            serde_json::from_str(r#"{"accepted": {"agents": ["artist"]}}"#).unwrap();
        let work = partial.accepted.unwrap();
        assert!(work.steps.is_empty());
        assert_eq!(work.agents, ["artist"]);
        assert!(work.left_out.is_empty(), "written before plans had parts");
        // The agents the user left out of the plan read back too.
        record.accepted.as_mut().unwrap().left_out = vec!["writer".to_string()];
        let json = serde_json::to_string(&record).unwrap();
        let back: CreationRecord = serde_json::from_str(&json).unwrap();
        assert_eq!(back.accepted.unwrap().left_out, ["writer"]);
        // A record a version before 2026-11 wrote, mid-slice: its slice
        // fields are ignored, its slice steps still read, and `slice_first`
        // still says the jobs flow.
        let old: CreationRecord = serde_json::from_str(
            r#"{"name": "x", "slice_first": true,
                "slice": {"summary": "one level"}, "slice_cost": "$1",
                "approval": "q_1", "approved": true,
                "slice_done": {"slice_wire": "done"},
                "steps": [{"step": "slice_plan", "state": "done", "detail": null},
                          {"step": "slice_build", "state": "skipped", "detail": null}]}"#,
        )
        .unwrap();
        assert!(old.jobs_first);
        assert_eq!(old.steps.len(), 2);
        assert!(old.settled(CreationStep::SlicePlan));
        // A record written while the media models were measured: that step
        // is over and left out; the rest read as they were.
        let measured: CreationRecord = serde_json::from_str(
            r#"{"steps": [{"step": "save_config", "state": "done", "detail": null},
                          {"step": "measure_media", "state": "running", "detail": "lyria-002"},
                          {"step": "design_model", "state": "pending", "detail": null}]}"#,
        )
        .unwrap();
        let steps: Vec<CreationStep> = measured.steps.iter().map(|known| known.step).collect();
        assert_eq!(steps, [CreationStep::SaveConfig, CreationStep::DesignModel]);
        let unknown = r#"{"steps": [{"step": "nothing_like_it", "state": "done"}]}"#;
        let error = serde_json::from_str::<CreationRecord>(unknown).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("unknown variant `nothing_like_it`, expected one of"),
            "{error}"
        );
        // A step that is no step at all is refused too.
        assert!(serde_json::from_str::<CreationRecord>(r#"{"steps": [1]}"#).is_err());
        // A first step written by versions before 2026-11-10 (the first
        // step was a question then) is ignored.
        let earlier = r#"{"first_step": {"offered": {"question": "q_2"}}, "name": "Slimes"}"#;
        let record: CreationRecord = serde_json::from_str(earlier).unwrap();
        assert_eq!(record.name, "Slimes");
    }
}
