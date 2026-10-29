use polywright_backend::tools::{SaveItemArgs, SliceCode, SliceDeferred, SliceMedia};
use polywright_core::creation::CreationRecord;
use polywright_core::task::TaskResult;
use polywright_core::worker::CreationProgress;

use super::*;

/// A record of setting up in `mode`, slice first, with `done` over.
fn record(mode: CreatorMode, done: &[CreationStep]) -> CreationRecord {
    let mut record = CreationRecord {
        mode,
        slice_first: true,
        ..CreationRecord::default()
    };
    for step in done {
        record.progressed(CreationProgress {
            step: *step,
            state: StepState::Done,
            detail: None,
        });
    }
    record
}

#[test]
fn a_new_project_goes_slice_then_jobs_then_panels_then_review() {
    use CreationStep::*;
    let mut steps: Vec<CreationStep> = Vec::new();
    let mut seen = Vec::new();
    for step in [SlicePlan, ApproveSlice, SliceBuild, Jobs, Panels, GapReview] {
        seen.push(next(&record(CreatorMode::NewProject, &steps), true));
        steps.push(step);
    }
    seen.push(next(&record(CreatorMode::NewProject, &steps), true));
    assert_eq!(
        seen,
        [
            Next::PlanSlice,
            Next::Approve,
            Next::Build,
            Next::DeriveJobs,
            Next::Panels,
            Next::Review,
            Next::Finish
        ]
    );
}

#[test]
fn a_running_planner_deriver_or_question_is_waited_for() {
    let mut planning = record(CreatorMode::NewProject, &[]);
    planning
        .tasks
        .insert(SLICE_PLAN_TASK.to_string(), TaskId("t".to_string()));
    assert_eq!(next(&planning, true), Next::Wait);
    let mut asking = record(CreatorMode::NewProject, &[CreationStep::SlicePlan]);
    asking.approval = Some(QuestionId("q".to_string()));
    assert_eq!(next(&asking, true), Next::Wait);
    let mut deriving = record(CreatorMode::ExistingProject, &[]);
    deriving
        .tasks
        .insert(JOBS_TASK.to_string(), TaskId("t".to_string()));
    assert_eq!(next(&deriving, true), Next::Wait);
}

#[test]
fn an_existing_project_or_a_catalog_with_no_planner_starts_at_the_jobs() {
    let existing = record(CreatorMode::ExistingProject, &[]);
    assert_eq!(next(&existing, true), Next::DeriveJobs);
    let unsliced = record(CreatorMode::NewProject, &[]);
    assert_eq!(next(&unsliced, false), Next::DeriveJobs);
    assert_eq!(
        shown_steps(true),
        [
            CreationStep::SlicePlan,
            CreationStep::ApproveSlice,
            CreationStep::SliceBuild,
            CreationStep::Jobs,
            CreationStep::GapReview
        ]
    );
    assert_eq!(
        shown_steps(false),
        [CreationStep::Jobs, CreationStep::GapReview]
    );
}

#[test]
fn the_planner_is_told_what_a_slice_is_for_its_kind_of_work() {
    let game = slice_task(domains::profile("game"));
    assert!(game.starts_with(SLICE_TASK));
    assert!(game.contains("For game work, a slice is one playable level"));
    let unknown = slice_task(None);
    assert!(unknown.contains("has no slice of its own"));
}

#[test]
fn the_slice_reads_in_words_with_its_cost() {
    let plan = SlicePlanned {
        summary: " One level. ".to_string(),
        items: vec![SaveItemArgs {
            kind: "enemy".to_string(),
            item: "slime".to_string(),
            ..SaveItemArgs::default()
        }],
        media: vec![SliceMedia {
            item: "enemy/slime".to_string(),
            agent: "artist".to_string(),
            what: " A slime. ".to_string(),
            ..SliceMedia::default()
        }],
        code: vec![SliceCode {
            what: "The level.".to_string(),
            files: Vec::new(),
        }],
        // Live run 9's request named a hit sound the slice never planned:
        // one it leaves for later is said, with why.
        deferred: vec![SliceDeferred {
            what: "hit sound effect ".to_string(),
            why: " the slice has no hits".to_string(),
        }],
        ..SlicePlanned::default()
    };
    assert_eq!(
        plan_words(&plan, "about $0.10"),
        "One level.\nItems: enemy/slime.\n- enemy/slime (artist): A slime.\n- Code: The \
         level.\n- Later: hit sound effect (the slice has no hits)\nEstimated cost: about $0.10"
    );
    assert_eq!(plan_words(&SlicePlanned::default(), ""), "");
    let question = approval_question("words");
    assert!(question.prompt.ends_with("\n\nwords"));
    assert_eq!(question.category, DecisionCategory::Spending);
    assert_eq!(question.door, Door::OneWay, "spending is a one-way door");
    assert!(question.allow_free_text);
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
        created_at: chrono::Utc::now(),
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
    assert_eq!(step_of(SLICE_PLAN_TASK), Some(CreationStep::SlicePlan));
    assert_eq!(step_of("slice_media_2"), Some(CreationStep::SliceBuild));
    assert_eq!(step_of("refresh_jobs"), None);
}
