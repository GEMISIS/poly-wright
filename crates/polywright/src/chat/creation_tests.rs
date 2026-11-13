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
    assert!(!creation.in_hand());
    let running = progress(CreationStep::Scaffold, StepState::Running, None);
    assert_eq!(
        creation.progressed(running.clone()),
        "setup: Scaffold: running\n"
    );
    assert!(creation.in_hand());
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
    let text = creation.resumed(
        vec![
            progress(CreationStep::SaveConfig, StepState::Done, None),
            progress(CreationStep::Jobs, StepState::Pending, None),
        ],
        false,
        SetupSpend::default(),
    );
    assert_eq!(
        text,
        "Setting the project up, where it was left:\n  Save the configuration: done\n  Jobs: waiting\n"
    );
    assert!(creation.in_hand());
    creation.progressed(progress(CreationStep::Jobs, StepState::Skipped, None));
    creation.progressed(progress(
        CreationStep::Panels,
        StepState::Done,
        Some("3 panels"),
    ));
    assert_eq!(
        creation.finished(&[]),
        "Setup finished (workspace ready):\n  Save the configuration: done\n  Jobs: skipped\n  Panels: done (3 panels)\n"
    );
    // What it made follows how each step ended.
    let made = ["Agents: Artist".to_string(), "Panels: Board".to_string()];
    assert_eq!(
        creation.finished(&made),
        "Setup finished (workspace ready):\n  Save the configuration: done\n  Jobs: skipped\n  Panels: done (3 \
         panels)\nWhat it made:\n  Agents: Artist\n  Panels: Board\n"
    );
    assert!(!creation.in_hand());
}

/// What setting up cost: the setup conversation's calls at `micros`, one
/// more unknown when `unknown`.
fn turns(micros: u64, unknown: bool) -> SetupSpend {
    let mut spend = SetupSpend::default();
    spend.turns = polywright_core::spend::CallSpend {
        priced_micros: micros,
        calls: 1 + u64::from(unknown),
        unpriced: unknown,
    };
    spend
}

#[test]
fn a_spend_before_any_news_is_so_far_and_a_resumed_finished_setup_is_whole() {
    let mut creation = Creation::default();
    assert!(!creation.in_hand());
    assert_eq!(
        creation.spent(turns(420_000, false)),
        "Setup so far: $0.42\n",
        "starting, not over"
    );
    let mut over = Creation::default();
    let text = over.resumed(Vec::new(), true, turns(420_000, false));
    assert!(text.ends_with("Setup: $0.42\n"), "{text}");
    // A task of it still running keeps it "so far", as the card says.
    let mut running = turns(420_000, false);
    running.steps.push(polywright_core::creation::StepSpend {
        step: CreationStep::LiveView,
        micros: 0,
        unknown: false,
        running: true,
        tasks: Vec::new(),
    });
    assert_eq!(over.spent(running), "Setup so far: $0.42\n");
    // Read as every total reads: nothing priced but something unknown.
    assert_eq!(
        Creation::default().spent(turns(0, true)),
        "Setup so far: cost unknown\n"
    );
    assert_eq!(Creation::default().spent(SetupSpend::default()), "");
}

#[test]
fn what_setting_up_cost_prints_when_it_changes_and_when_it_ends() {
    let mut creation = Creation::default();
    let text = creation.resumed(Vec::new(), false, turns(300_000, false));
    assert!(text.ends_with("Setup so far: $0.30\n"), "{text}");
    assert_eq!(creation.spent(turns(300_000, false)), "", "said already");
    assert_eq!(creation.spent(SetupSpend::default()), "", "nothing yet");
    assert_eq!(
        creation.spent(turns(420_000, true)),
        "Setup so far: at least $0.42\n"
    );
    // Setting up ends: the whole of it, once.
    assert_eq!(
        creation.finished(&[]),
        "Setup finished (workspace ready):\nSetup: at least $0.42\n"
    );
    assert_eq!(
        creation.finished(&[]),
        "Setup finished (workspace ready):\n"
    );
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

#[test]
fn a_setup_read_back_pauses_where_a_step_would_start_and_moves_once_continued() {
    let mut creation = Creation::default();
    creation.resumed(
        vec![
            progress(CreationStep::SaveConfig, StepState::Done, None),
            progress(CreationStep::Jobs, StepState::Pending, None),
        ],
        false,
        SetupSpend::default(),
    );
    // Until it is over or paused it is in hand, as any setup is, and
    // there is nothing to continue.
    assert!(!creation.paused());
    assert!(creation.in_hand());
    assert_eq!(creation.continued(), Act::Say(NOT_PAUSED.to_string()));
    // Its jobs would start: they wait, which is said with how to go on.
    assert_eq!(
        creation.pause(SetupPause::ReadBack),
        "Setting up is paused. PolyWright closed before setting up was over. Nothing \
         new starts until you continue. /continue carries setting up on.\n"
    );
    assert!(creation.paused());
    assert!(creation.under_way());
    assert!(!creation.in_hand(), "nothing of it moves");
    // /continue is the gesture: the one command, once.
    assert_eq!(
        creation.continued(),
        Act::Send(vec![Command::ContinueSetup], CONTINUING.to_string())
    );
    assert!(!creation.paused());
    assert!(creation.in_hand(), "it goes on as any setup does");
    assert_eq!(creation.continued(), Act::Say(NOT_PAUSED.to_string()));
}

#[test]
fn a_paused_setup_follows_the_runs_it_had_and_its_end_lifts_the_pause() {
    let mut creation = Creation::default();
    creation.resumed(
        vec![
            progress(CreationStep::Panels, StepState::Running, None),
            progress(CreationStep::GapReview, StepState::Pending, None),
        ],
        false,
        SetupSpend::default(),
    );
    let note = paused_note(SetupPause::ReadBack, true);
    assert_eq!(
        creation.pause(SetupPause::ReadBack),
        format!("Setting up is paused. {note} {CONTINUE_HOW}\n")
    );
    assert!(creation.in_hand(), "its panel designer still runs");
    creation.progressed(progress(CreationStep::Panels, StepState::Done, None));
    assert!(!creation.in_hand(), "the review after it waits");
    assert!(creation.paused());
    // A review with nothing to send back ends setting up, paused or not.
    creation.finished(&[]);
    assert!(!creation.paused());
    // A setup read back over says its end, and is not paused.
    let mut over = Creation::default();
    let text = over.resumed(Vec::new(), true, SetupSpend::default());
    assert!(text.starts_with("Setup finished"), "{text}");
    assert!(!over.paused());
}
