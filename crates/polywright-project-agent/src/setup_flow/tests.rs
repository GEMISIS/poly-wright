use polywright_core::clock::Timestamp;
use polywright_core::conversation::CreatorMode;
use polywright_core::creation::CreationRecord;
use polywright_core::task::TaskResult;
use polywright_core::worker::CreationProgress;

use super::*;

/// A record of setting up in `mode`, through its jobs, with `done` over.
fn record(mode: CreatorMode, done: &[CreationStep]) -> CreationRecord {
    let mut record = CreationRecord {
        mode,
        jobs_first: true,
        ..CreationRecord::default()
    };
    for step in done {
        record.progressed(CreationProgress {
            step: *step,
            state: StepState::Done,
            detail: None,
            retries: Vec::new(),
        });
    }
    record
}

#[test]
fn a_project_goes_jobs_then_panels_then_review_whether_new_or_not() {
    use CreationStep::*;
    for mode in [CreatorMode::NewProject, CreatorMode::ExistingProject] {
        let mut steps: Vec<CreationStep> = Vec::new();
        let mut seen = Vec::new();
        for step in [Jobs, Panels, GapReview] {
            seen.push(next(&record(mode, &steps)));
            steps.push(step);
        }
        seen.push(next(&record(mode, &steps)));
        assert_eq!(
            seen,
            [Next::DeriveJobs, Next::Panels, Next::Review, Next::Finish],
            "{mode:?}"
        );
    }
    // A legacy record's slice steps, done or not, change nothing.
    let legacy = record(CreatorMode::NewProject, &[SlicePlan, SliceBuild]);
    assert_eq!(next(&legacy), Next::DeriveJobs);
    assert_eq!(shown_steps(), [Jobs, GapReview]);
}

#[test]
fn the_panels_and_the_gap_review_wait_for_an_agent_still_designed() {
    use polywright_core::creation::{AgentOutcome, SetupAgent};
    let mut waiting = record(
        CreatorMode::NewProject,
        &[CreationStep::Jobs, CreationStep::Panels],
    );
    waiting.agents.insert(
        "composer".to_string(),
        SetupAgent {
            name: "Composer".to_string(),
            proposal: serde_json::Value::Null,
            outcome: AgentOutcome::Designing,
        },
    );
    assert_eq!(next(&waiting), Next::Wait);
    // The panels wait for it too, and for nothing once it is over, made
    // or not.
    waiting
        .steps
        .retain(|known| known.step != CreationStep::Panels);
    assert_eq!(next(&waiting), Next::AwaitAgents);
    // A design waiting for the user's OK holds the panels too.
    let composer = waiting.agents.get_mut("composer").unwrap();
    composer.outcome = AgentOutcome::AwaitingApproval;
    assert_eq!(next(&waiting), Next::AwaitAgents);
    // Panels already started are never held back: their running row is
    // not turned back into waiting (a failed agent tried again, or a
    // restart).
    let mut running = waiting.clone();
    running.progressed(CreationProgress::new(
        CreationStep::Panels,
        StepState::Running,
        None,
    ));
    assert_eq!(next(&running), Next::Panels);
    let mut recorded = waiting.clone();
    recorded
        .tasks
        .insert(PANELS_TASK.to_string(), TaskId("d".to_string()));
    assert_eq!(next(&recorded), Next::Panels);
    let mut over = waiting.clone();
    over.finished = true;
    assert!(!panels_wait(&over));
    let composer = waiting.agents.get_mut("composer").unwrap();
    composer.outcome = AgentOutcome::Failed("its design failed".to_string());
    assert_eq!(next(&waiting), Next::Panels);
}

#[test]
fn a_running_deriver_is_waited_for() {
    let mut deriving = record(CreatorMode::ExistingProject, &[]);
    deriving
        .tasks
        .insert(JOBS_TASK.to_string(), TaskId("t".to_string()));
    assert_eq!(next(&deriving), Next::Wait);
}

#[test]
fn a_task_s_answer_is_read_only_when_it_succeeded() {
    let mut task = TaskRecord {
        id: TaskId("t".to_string()),
        conversation: None,
        specialist: "job-deriver".to_string(),
        title: String::new(),
        instructions: String::new(),
        constraints: Vec::new(),
        workdir: std::path::PathBuf::new(),
        branch: None,
        base: None,
        created_at: Timestamp::now(),
        status: TaskStatus::Succeeded,
        run_id: None,
        result: Some(TaskResult {
            summary: r#"{"jobs": []}"#.to_string(),
            ..TaskResult::default()
        }),
        disposition: polywright_core::task::TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
    };
    assert_eq!(answer::<JobsDerived>(&task), Some(JobsDerived::default()));
    task.status = TaskStatus::Cancelled;
    assert_eq!(answer::<JobsDerived>(&task), None);
    let request = panels_request(&CreationRecord::default());
    assert_eq!(request, FROM_JOBS);
}

#[test]
fn each_part_of_setting_up_runs_its_step() {
    use crate::record::step_of;
    assert_eq!(step_of(JOBS_TASK), Some(CreationStep::Jobs));
    assert_eq!(step_of("slice_plan"), None, "a legacy record's part");
    assert_eq!(step_of("slice_media_2"), None);
    assert_eq!(step_of("refresh_jobs"), None);
}

#[test]
fn the_deriver_is_given_the_accepted_proposal_without_the_designer_s_request() {
    let mut record = record(CreatorMode::NewProject, &[]);
    assert_eq!(accepted_proposal(&record), None, "no request kept");
    record.panels_request = Some("Plan some panels.".to_string());
    assert_eq!(accepted_proposal(&record), None, "no proposal in it");
    let lead = crate::generate::ACCEPTED_LEAD;
    record.panels_request = Some(format!(
        "{}\n\n{lead}\nName: Notes\nStarting setup: `make test` runs the tests.",
        crate::generate::STARTING_REQUEST
    ));
    assert_eq!(
        accepted_proposal(&record).as_deref(),
        Some(format!("{lead}\nName: Notes\nStarting setup: `make test` runs the tests.").as_str())
    );
}
