//! Setting a project up, as it is kept while it runs, so that a window
//! closed or a crash mid-setup picks up where it was the next time the
//! project opens: it follows the runs still going, lands their work, starts
//! what comes next, and never repeats a finished step.
//!
//! A new project is set up slice first: its design (the proposal), then a
//! small working slice of it with cheap real media, then the jobs that
//! recur in it, then panels for those jobs and a review of what they leave
//! uncovered. A project that already exists is its own slice: it starts at
//! its jobs.
//!
//! The record lives in `.polywright/local/creation.json`, which is git
//! ignored (it belongs to this machine). Every field is optional on disk, so
//! a later version can add its own (the panels planner's briefs, say)
//! without breaking a record an earlier one wrote.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::conversation::CreatorMode;
use crate::{ConversationId, QuestionId, TaskId};

/// One step of setting a project up after the user accepts the Project
/// Creator's proposal, in the order they run (slice first, as the module
/// says).
///
/// Version control is not one of them: the Project Creator asks about it
/// during the interview, and only when the evidence says it is needed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CreationStep {
    /// Saving the project's configuration with its code.
    SaveConfig,
    /// Measuring what each media model that has no record makes, one
    /// sample each, so the model is designed within it. Reported only when
    /// a model needs it.
    MeasureMedia,
    /// Designing the project's model: its kinds, each part's contract and
    /// spec, and their links, as structured data.
    DesignModel,
    /// Reviewing the model against the request and the contracts, sending
    /// it back to be designed again until it is approved.
    ReviewModel,
    /// The scaffolder creating a new project's first files.
    Scaffold,
    /// Planning a new project's smallest working slice, and its cost.
    SlicePlan,
    /// The user approving the slice's spending, as their autonomy says.
    ApproveSlice,
    /// Building the slice: items, code, cheap media, wiring, a smoke run.
    SliceBuild,
    /// Working out the jobs that recur in the project.
    Jobs,
    /// The Project Agent choosing the workspace's first panels.
    Panels,
    /// Checking every kind, file, agent and job has a place in the panels.
    GapReview,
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
}

/// The record's file, relative to `.polywright/`.
pub const CREATION_FILE: &str = "local/creation.json";

/// The scaffolder's part, in [`CreationRecord::tasks`].
pub const SCAFFOLD_TASK: &str = "scaffold";

/// The panel designer's part, in [`CreationRecord::tasks`].
pub const PANELS_TASK: &str = "panels";

/// The model designer's part, in [`CreationRecord::tasks`].
pub const MODEL_TASK: &str = "model";

/// The slice planner's part, in [`CreationRecord::tasks`].
pub const SLICE_PLAN_TASK: &str = "slice_plan";

/// The job deriver's part, in [`CreationRecord::tasks`].
pub const JOBS_TASK: &str = "jobs";

/// How the parts of building the slice start, in [`CreationRecord::tasks`]:
/// `slice_code`, `slice_media_1`, and, with no code, `slice_wire` and
/// `slice_smoke`.
pub const SLICE_PART: &str = "slice_";

/// The second panel designer's part, which the gap review sends back with
/// what the first left uncovered.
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
    pub steps: Vec<CreationProgress>,
    /// The tasks setting up runs, by their part in it: [`SCAFFOLD_TASK`],
    /// [`PANELS_TASK`], and whatever parts later steps add.
    pub tasks: BTreeMap<String, TaskId>,
    /// What the panel designer is asked for, until it starts.
    pub panels_request: Option<String>,
    /// How the accepted proposal said the project's work flows, with the
    /// agents it sets up, in words: the panel designer plans from it while
    /// setting up runs.
    pub workflow: Option<String>,
    /// The live view the accepted proposal asked for, until the coder that
    /// adds the app's client has started.
    pub live_view: Option<String>,
    /// The panels' briefs, as their planner wrote them.
    pub briefs: Vec<serde_json::Value>,
    /// The panels that have landed in the project, by id.
    pub panels: Vec<String>,
    /// Whether setting up is over.
    pub finished: bool,
    /// Whether it is set up slice first: a slice, its jobs, then panels
    /// for those jobs and a gap review. Kept so a restart goes on the same
    /// way.
    pub slice_first: bool,
    /// The slice its planner planned, as it answered.
    pub slice: Option<serde_json::Value>,
    /// What building the slice would cost, in words, as PolyWright worked
    /// it out from the models' prices.
    pub slice_cost: Option<String>,
    /// What the user asked to change about the slice's plan, for its
    /// planner's next run.
    pub slice_notes: Option<String>,
    /// The question asking the user to approve building the slice, while it
    /// waits for an answer.
    pub approval: Option<QuestionId>,
    /// Whether the user (or their autonomy) approved building the slice.
    pub approved: bool,
    /// Each piece of building the slice that is over, by its part, with
    /// how it went in a few words.
    pub slice_done: BTreeMap<String, String>,
    /// How many times the panels went back to their planner with what the
    /// gap review found.
    pub gap_rounds: u32,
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
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress(step: CreationStep, state: StepState) -> CreationProgress {
        CreationProgress {
            step,
            state,
            detail: None,
        }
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
        assert!(!later.slice_first, "a record from before slices");
        let mut sliced = CreationRecord {
            slice_first: true,
            slice: Some(serde_json::json!({"summary": "one level"})),
            approval: Some(QuestionId("q_1".to_string())),
            ..CreationRecord::default()
        };
        sliced
            .slice_done
            .insert(format!("{SLICE_PART}wire"), "done".to_string());
        let json = serde_json::to_string(&sliced).unwrap();
        assert_eq!(
            serde_json::from_str::<CreationRecord>(&json).unwrap(),
            sliced
        );
    }
}
