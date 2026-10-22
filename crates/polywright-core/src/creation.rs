//! Setting a project up, as it is kept while it runs, so that a window
//! closed or a crash mid-setup picks up where it was the next time the
//! project opens: it follows the runs still going, lands their work, starts
//! what comes next, and never repeats a finished step.
//!
//! The record lives in `.polywright/local/creation.json`, which is git
//! ignored (it belongs to this machine). Every field is optional on disk, so
//! a later version can add its own (the panels planner's briefs, say)
//! without breaking a record an earlier one wrote.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::conversation::CreatorMode;
use crate::worker::{CreationProgress, CreationStep, StepState};
use crate::{ConversationId, TaskId};

/// The record's file, relative to `.polywright/`.
pub const CREATION_FILE: &str = "local/creation.json";

/// The scaffolder's part, in [`CreationRecord::tasks`].
pub const SCAFFOLD_TASK: &str = "scaffold";

/// The panel designer's part, in [`CreationRecord::tasks`].
pub const PANELS_TASK: &str = "panels";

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
    }
}
