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

use crate::conversation::CreatorMode;
use crate::{ConversationId, QuestionId, TaskId};

/// The guided first step a blank project offers once it is set up: the
/// user describes what they are making, the Project Agent proposes a
/// structure, and nothing is created until they approve it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FirstStep {
    /// The offer is posted, as this question, and waits for an answer.
    Offered {
        /// The question in the Project Agent's conversation.
        question: QuestionId,
    },
    /// The user described what they are making; a proposal is on its way
    /// or waits for their approval.
    Described,
    /// The user approved a structure, or the step is otherwise over.
    Done,
}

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
            })
        })
        .collect()
}

/// The record's file, relative to `.polywright/`.
pub const CREATION_FILE: &str = "local/creation.json";

/// The scaffolder's part, in [`CreationRecord::tasks`].
pub const SCAFFOLD_TASK: &str = "scaffold";

/// The panel designer's part, in [`CreationRecord::tasks`].
pub const PANELS_TASK: &str = "panels";

/// The model designer's part, in [`CreationRecord::tasks`].
pub const MODEL_TASK: &str = "model";

/// The job deriver's part, in [`CreationRecord::tasks`].
pub const JOBS_TASK: &str = "jobs";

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
    #[serde(deserialize_with = "read_steps")]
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
    /// Whether it is set up through its jobs: the jobs that recur, then
    /// panels for those jobs and a gap review. Kept so a restart goes on
    /// the same way. Written as `slice_first` by versions before 2026-11.
    #[serde(alias = "slice_first")]
    pub jobs_first: bool,
    /// How many times the panels went back to their planner with what the
    /// gap review found.
    pub gap_rounds: u32,
    /// The guided first step a new project offers once it is set up.
    pub first_step: Option<FirstStep>,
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
        assert!(!later.jobs_first, "a record from before jobs");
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
        let offered = CreationRecord {
            first_step: Some(FirstStep::Offered {
                question: QuestionId("q_2".to_string()),
            }),
            ..CreationRecord::default()
        };
        let json = serde_json::to_string(&offered).unwrap();
        assert_eq!(
            serde_json::from_str::<CreationRecord>(&json).unwrap(),
            offered
        );
        for (text, step) in [
            ("\"described\"", FirstStep::Described),
            ("\"done\"", FirstStep::Done),
        ] {
            let record: CreationRecord =
                serde_json::from_str(&format!(r#"{{"first_step": {text}}}"#)).unwrap();
            assert_eq!(record.first_step, Some(step));
        }
    }
}
