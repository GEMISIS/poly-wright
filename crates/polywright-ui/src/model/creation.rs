//! Setting a project up after the Project Creator's proposal is accepted:
//! where each step stands, what its agent is doing, and whether it is over.

use std::collections::BTreeMap;

use polywright_core::conversation::CreatorMode;
use polywright_core::progress::Doing;
use polywright_core::worker::{CreationProgress, CreationStep, StepState};

/// Every step, in the order they run.
pub(crate) const STEPS: [CreationStep; 3] = [
    CreationStep::SaveConfig,
    CreationStep::Scaffold,
    CreationStep::Panels,
];

/// The steps of setting a project up, as the creator flow lists them.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Creation {
    /// The latest news of each step that has reported, in the order the
    /// steps run.
    pub(crate) steps: Vec<CreationProgress>,
    /// What the agent behind each running step is doing now.
    pub(crate) doing: BTreeMap<CreationStep, Doing>,
    /// Whether setting up is over: the workspace is ready, even if a step
    /// failed.
    pub(crate) finished: bool,
    /// Setting up was picked back up after a restart, by the creator in
    /// this mode, until the window shows its progress.
    pub(crate) resumed: Option<CreatorMode>,
}

/// What the creator flow calls `step`.
pub(crate) fn step_label(step: CreationStep) -> &'static str {
    match step {
        CreationStep::SaveConfig => "Save project configuration",
        CreationStep::Scaffold => "Set up the project",
        CreationStep::Panels => "Generate the workspace panels",
    }
}

/// What `step` is called while it runs, in a word or two, as Recent says
/// it: "Setting up · Starting setup".
pub(crate) fn step_now(step: CreationStep) -> &'static str {
    match step {
        CreationStep::SaveConfig => "Saving",
        CreationStep::Scaffold => "Starting setup",
        CreationStep::Panels => "Building panels",
    }
}

impl Creation {
    /// A step moved on: replace what was known about it. A step that is not
    /// running any more is doing nothing.
    pub(crate) fn progressed(&mut self, progress: CreationProgress) {
        if progress.state != StepState::Running {
            self.doing.remove(&progress.step);
        }
        self.steps.retain(|known| known.step != progress.step);
        self.steps.push(progress);
        self.steps.sort_by_key(|known| known.step);
    }

    /// The agent behind `step` moved on.
    pub(crate) fn doing_now(&mut self, step: CreationStep, doing: Doing) {
        self.doing.insert(step, doing);
    }

    /// Setting up was picked back up after a restart, by the creator in
    /// `mode`, as far as `steps` say.
    pub(crate) fn resumed(&mut self, mode: CreatorMode, steps: Vec<CreationProgress>) {
        self.resumed = Some(mode);
        self.finished = false;
        for step in steps {
            self.progressed(step);
        }
    }

    /// Whether any step has failed.
    pub(crate) fn failed(&self) -> bool {
        self.steps
            .iter()
            .any(|known| matches!(known.state, StepState::Failed(_)))
    }

    /// Whether setting up has begun and is not over.
    pub(crate) fn under_way(&self) -> bool {
        !self.finished && !self.steps.is_empty()
    }

    /// The step running now, or the first not yet over.
    pub(crate) fn current(&self) -> Option<CreationStep> {
        let state = |step| {
            self.steps
                .iter()
                .find(|known| known.step == step)
                .map(|known| &known.state)
        };
        STEPS
            .into_iter()
            .find(|step| matches!(state(*step), Some(StepState::Running)))
            .or_else(|| {
                STEPS
                    .into_iter()
                    .find(|step| matches!(state(*step), None | Some(StepState::Pending)))
            })
    }

    /// How far setting up has come, from 0 to 1: each step over counts
    /// whole, the one running counts half.
    pub(crate) fn fraction(&self) -> f32 {
        let done: f32 = self
            .steps
            .iter()
            .map(|known| match known.state {
                StepState::Done | StepState::Failed(_) | StepState::Skipped => 1.0,
                StepState::Running => 0.5,
                StepState::Pending => 0.0,
            })
            .sum();
        (done / STEPS.len() as f32).clamp(0.0, 1.0)
    }

    /// What the agent behind `step` is doing, while it runs.
    pub(crate) fn doing_in(&self, step: CreationStep) -> Option<&Doing> {
        self.doing.get(&step)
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
    fn steps_keep_their_latest_news_in_running_order() {
        let mut creation = Creation::default();
        creation.progressed(progress(CreationStep::Panels, StepState::Pending));
        creation.progressed(progress(CreationStep::SaveConfig, StepState::Running));
        creation.progressed(progress(CreationStep::Scaffold, StepState::Skipped));
        creation.progressed(progress(CreationStep::SaveConfig, StepState::Done));
        let steps: Vec<(CreationStep, StepState)> = creation
            .steps
            .iter()
            .map(|known| (known.step, known.state.clone()))
            .collect();
        assert_eq!(
            steps,
            [
                (CreationStep::SaveConfig, StepState::Done),
                (CreationStep::Scaffold, StepState::Skipped),
                (CreationStep::Panels, StepState::Pending),
            ]
        );
        assert!(!creation.failed());
        creation.progressed(progress(
            CreationStep::Panels,
            StepState::Failed("timed out".to_string()),
        ));
        assert!(creation.failed());
    }

    #[test]
    fn every_step_has_a_label_and_a_word_for_now() {
        let labels: Vec<(&str, &str)> = STEPS
            .iter()
            .map(|step| (step_label(*step), step_now(*step)))
            .collect();
        assert_eq!(
            labels,
            [
                ("Save project configuration", "Saving"),
                ("Set up the project", "Starting setup"),
                ("Generate the workspace panels", "Building panels"),
            ]
        );
    }

    #[test]
    fn what_a_step_s_agent_does_lasts_while_it_runs() {
        let mut creation = Creation::default();
        let doing = Doing {
            stage: Some("build".to_string()),
            tool: None,
        };
        creation.doing_now(CreationStep::Scaffold, doing.clone());
        creation.progressed(progress(CreationStep::Scaffold, StepState::Running));
        assert_eq!(creation.doing_in(CreationStep::Scaffold), Some(&doing));
        creation.progressed(progress(CreationStep::Scaffold, StepState::Done));
        assert_eq!(creation.doing_in(CreationStep::Scaffold), None);
    }

    #[test]
    fn where_setting_up_stands_and_how_far_it_has_come() {
        let mut creation = Creation::default();
        assert!(!creation.under_way());
        assert_eq!(creation.current(), Some(CreationStep::SaveConfig));
        assert_eq!(creation.fraction(), 0.0);
        creation.progressed(progress(CreationStep::SaveConfig, StepState::Done));
        creation.progressed(progress(CreationStep::Scaffold, StepState::Running));
        assert!(creation.under_way());
        assert_eq!(creation.current(), Some(CreationStep::Scaffold));
        assert_eq!(creation.fraction(), 0.5);
        creation.progressed(progress(CreationStep::Scaffold, StepState::Done));
        creation.progressed(progress(CreationStep::Panels, StepState::Pending));
        assert_eq!(creation.current(), Some(CreationStep::Panels));
        assert_eq!(
            creation.fraction(),
            2.0 / 3.0,
            "a pending step counts nothing"
        );
        creation.progressed(progress(
            CreationStep::Panels,
            StepState::Failed("no".to_string()),
        ));
        assert_eq!(creation.current(), None);
        assert_eq!(creation.fraction(), 1.0);
        creation.finished = true;
        assert!(!creation.under_way());
    }

    #[test]
    fn a_resumed_setup_shows_its_steps_again() {
        let mut creation = Creation {
            finished: true,
            ..Creation::default()
        };
        creation.resumed(
            CreatorMode::ExistingProject,
            vec![progress(CreationStep::SaveConfig, StepState::Done)],
        );
        assert_eq!(creation.resumed, Some(CreatorMode::ExistingProject));
        assert!(creation.under_way());
        assert_eq!(creation.steps.len(), 1);
    }
}
