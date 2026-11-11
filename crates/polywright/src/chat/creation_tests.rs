use super::*;

fn progress(step: CreationStep, state: StepState, detail: Option<&str>) -> CreationProgress {
    CreationProgress {
        step,
        state,
        detail: detail.map(str::to_string),
        retries: Vec::new(),
    }
}

fn doing(stage: Option<&str>, tool: Option<&str>) -> Doing {
    Doing {
        stage: stage.map(str::to_string),
        tool: tool.map(str::to_string),
    }
}

#[test]
fn a_step_prints_each_time_it_changes_and_never_twice_alike() {
    let mut creation = Creation::default();
    assert!(!creation.running());
    let running = progress(CreationStep::Scaffold, StepState::Running, None);
    assert_eq!(
        creation.progressed(running.clone()),
        "setup: Scaffold: running\n"
    );
    assert!(creation.running());
    assert_eq!(creation.progressed(running), "");
    assert_eq!(
        creation.progressed(progress(
            CreationStep::Panels,
            StepState::Running,
            Some("Building panels · 2 of 4 left")
        )),
        "setup: Panels: running (Building panels · 2 of 4 left)\n"
    );
    assert_eq!(
        creation.progressed(progress(
            CreationStep::Scaffold,
            StepState::Failed("no files".to_string()),
            Some("")
        )),
        "setup: Scaffold: failed: no files\n"
    );
}

#[test]
fn what_a_step_is_doing_prints_only_when_it_changes() {
    let mut creation = Creation::default();
    let step = CreationStep::Jobs;
    let building = doing(Some("build"), Some("write_file"));
    assert_eq!(
        creation.doing(step, &building),
        "  Jobs: Building, writing files\n"
    );
    assert_eq!(creation.doing(step, &building), "");
    assert_eq!(creation.doing(step, &doing(None, None)), "");
    assert_eq!(
        creation.doing(step, &doing(Some("verify"), None)),
        "  Jobs: Checking\n"
    );
    // Once the step is over, the same words are news again.
    creation.progressed(progress(step, StepState::Done, None));
    assert_eq!(
        creation.doing(step, &doing(Some("verify"), None)),
        "  Jobs: Checking\n"
    );
    // A step still running keeps what it was doing.
    creation.progressed(progress(step, StepState::Running, Some("reading")));
    assert_eq!(creation.doing(step, &doing(Some("verify"), None)), "");
}

#[test]
fn a_resumed_setup_says_where_it_was_and_finishing_sums_it_up() {
    let mut creation = Creation::default();
    let text = creation.resumed(vec![
        progress(CreationStep::SaveConfig, StepState::Done, None),
        progress(CreationStep::Jobs, StepState::Pending, None),
    ]);
    assert_eq!(
        text,
        "Setting the project up carries on where it was:\n  Save the configuration: done\n  Jobs: waiting\n"
    );
    assert!(creation.running());
    creation.progressed(progress(CreationStep::Jobs, StepState::Skipped, None));
    creation.progressed(progress(
        CreationStep::Panels,
        StepState::Done,
        Some("3 panels"),
    ));
    assert_eq!(
        creation.finished(&[]),
        "Setup finished:\n  Save the configuration: done\n  Jobs: skipped\n  Panels: done (3 panels)\n"
    );
    // What it made follows how each step ended.
    let made = ["Agents: Artist".to_string(), "Panels: Board".to_string()];
    assert_eq!(
        creation.finished(&made),
        "Setup finished:\n  Save the configuration: done\n  Jobs: skipped\n  Panels: done (3 \
         panels)\nWhat it made:\n  Agents: Artist\n  Panels: Board\n"
    );
    assert!(!creation.running());
}

#[test]
fn every_step_has_a_name() {
    let names: Vec<&str> = [
        CreationStep::SaveConfig,
        CreationStep::DesignModel,
        CreationStep::ReviewModel,
        CreationStep::Agents,
        CreationStep::Scaffold,
        CreationStep::SlicePlan,
        CreationStep::ApproveSlice,
        CreationStep::SliceBuild,
        CreationStep::Jobs,
        CreationStep::Panels,
        CreationStep::GapReview,
        CreationStep::LiveView,
    ]
    .into_iter()
    .map(step_name)
    .collect();
    assert_eq!(
        names,
        [
            "Save the configuration",
            "Design the model",
            "Review the model",
            "Agents",
            "Scaffold",
            "Plan the slice",
            "Approve the slice",
            "Build the slice",
            "Jobs",
            "Panels",
            "Gap review",
            "Live view client"
        ]
    );
}
