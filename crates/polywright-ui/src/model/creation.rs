//! Setting a project up after the Project Creator's proposal is accepted:
//! where each step stands, and whether it is over.

use polywright_core::worker::{CreationProgress, CreationStep, StepState};

/// The steps of setting a project up, as the creator flow lists them.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Creation {
    /// The latest news of each step that has reported, in the order the
    /// steps run.
    pub(crate) steps: Vec<CreationProgress>,
    /// Whether setting up is over: the workspace is ready, even if a step
    /// failed.
    pub(crate) finished: bool,
}

/// Where `step` runs among the others.
fn order(step: CreationStep) -> u8 {
    match step {
        CreationStep::SaveConfig => 0,
        CreationStep::VersionControl => 1,
        CreationStep::Scaffold => 2,
        CreationStep::Panels => 3,
    }
}

/// What the creator flow calls `step`.
pub(crate) fn step_label(step: CreationStep) -> &'static str {
    match step {
        CreationStep::SaveConfig => "Save project configuration",
        CreationStep::VersionControl => "Set up version control",
        CreationStep::Scaffold => "Scaffold the project",
        CreationStep::Panels => "Generate the workspace panels",
    }
}

impl Creation {
    /// A step moved on: replace what was known about it.
    pub(crate) fn progressed(&mut self, progress: CreationProgress) {
        self.steps.retain(|known| known.step != progress.step);
        self.steps.push(progress);
        self.steps.sort_by_key(|known| order(known.step));
    }

    /// Whether any step has failed.
    pub(crate) fn failed(&self) -> bool {
        self.steps
            .iter()
            .any(|known| matches!(known.state, StepState::Failed(_)))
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
        creation.progressed(progress(CreationStep::VersionControl, StepState::Done));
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
                (CreationStep::VersionControl, StepState::Done),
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
    fn every_step_has_a_label() {
        assert_eq!(
            step_label(CreationStep::SaveConfig),
            "Save project configuration"
        );
        assert_eq!(
            step_label(CreationStep::VersionControl),
            "Set up version control"
        );
        assert_eq!(step_label(CreationStep::Scaffold), "Scaffold the project");
        assert_eq!(
            step_label(CreationStep::Panels),
            "Generate the workspace panels"
        );
    }
}
