//! Setting a project up through its jobs across a restart: each phase picks
//! up where its record says, and nothing that finished runs again.

use polywright_core::conversation::CreatorMode;
use polywright_core::creation::{CreationRecord, JOBS_TASK, PANELS_TASK, SCAFFOLD_TASK};
use polywright_core::store::StateStore;
use polywright_core::task::{TaskResult, TaskStatus};
use polywright_core::worker::{CreationStep, StepState};
use polywright_core::{Command, TaskId};

use super::creator::finished;
use super::resume::{agent, record, reopen, resumable, task};
use super::support::*;
use crate::panels::PANEL_DESIGNER;

/// A new project's record, set up through its jobs, with `done` over,
/// `running` running and its Project Agent's conversation open. A record
/// a version before 2026-11 wrote carries its slice steps as done: they
/// change nothing.
fn jobs_first_record(done: &[CreationStep], running: CreationStep) -> CreationRecord {
    let mut steps: Vec<(CreationStep, StepState)> =
        done.iter().map(|step| (*step, StepState::Done)).collect();
    steps.push((running, StepState::Running));
    let mut record = record(CreatorMode::NewProject, &steps);
    record.jobs_first = true;
    record.agent = Some(agent());
    record
}

/// `rig`, setting projects up through their jobs.
pub(crate) fn jobs_first(mut rig: Rig) -> Rig {
    rig.catalog = jobs_catalog();
    rig.catalog.specialists.push(super::designer::designer());
    rig
}

#[test]
fn jobs_that_came_back_while_away_are_kept_and_the_panels_start_once_continued() {
    use CreationStep::*;
    let mut record = jobs_first_record(
        &[SaveConfig, Scaffold, SlicePlan, ApproveSlice, SliceBuild],
        Jobs,
    );
    record
        .tasks
        .insert(JOBS_TASK.to_string(), TaskId("j".to_string()));
    record
        .tasks
        .insert(SCAFFOLD_TASK.to_string(), TaskId("s".to_string()));
    let mut ended = task("j", "job-deriver", TaskStatus::Succeeded, Some("run-j"));
    ended.result = Some(TaskResult {
        summary: super::jobs_first::jobs(),
        ..TaskResult::default()
    });
    // The scaffold that ended while away was handled when it landed.
    let scaffold = task("s", "scaffolder", TaskStatus::Succeeded, Some("run-s"));
    let mut h = jobs_first(resumable(&record, &[ended, scaffold], Vec::new())).start();
    // Its panels had not started: they wait for the user to continue.
    assert!(reopen(&mut h).2);
    h.send(Command::ContinueSetup);
    let designer = h.task_started();
    let request = h.rig.backend.started_task(&designer);
    assert_eq!(request.specialist, PANEL_DESIGNER);
    assert!(request.context.iter().any(|(name, _)| name == "jobs"));
    assert_eq!(
        h.rig.store.inner.load_jobs().unwrap().unwrap().jobs.len(),
        2
    );
    h.stop();
}

#[test]
fn a_designer_that_ended_while_away_is_finished_and_the_review_is_skipped() {
    use CreationStep::*;
    let mut record = jobs_first_record(&[SaveConfig, Scaffold, Jobs], Panels);
    record
        .tasks
        .insert(PANELS_TASK.to_string(), TaskId("p".to_string()));
    let ended = task(
        "p",
        PANEL_DESIGNER,
        TaskStatus::Failed {
            message: "no".to_string(),
        },
        Some("run-p"),
    );
    let mut h = jobs_first(resumable(&record, &[ended], Vec::new())).start();
    reopen(&mut h);
    assert_eq!(finished(&mut h), agent());
    let saved = h.rig.store.inner.load_creation().unwrap().unwrap();
    assert_eq!(
        saved.step(GapReview).map(|known| known.state.clone()),
        Some(StepState::Skipped)
    );
    h.stop();
}
