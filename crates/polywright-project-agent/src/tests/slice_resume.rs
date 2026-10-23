//! Setting a project up slice first across a restart: each phase picks up
//! where its record says, and nothing that finished runs again.

use polywright_core::Command;
use polywright_core::TaskId;
use polywright_core::conversation::{Answer, CreatorMode, MessageContent, Role};
use polywright_core::creation::{
    CreationRecord, JOBS_TASK, PANELS_TASK, SCAFFOLD_TASK, SLICE_PART,
};
use polywright_core::store::{StateStore, TranscriptRecord};
use polywright_core::task::{TaskResult, TaskStatus};
use polywright_core::worker::{CreationStep, StepState};
use serde_json::json;

use super::creator::finished;
use super::resume::{agent, record, reopen, resumable, task};
use super::support::*;
use crate::conversation::new_message;
use crate::panels::PANEL_DESIGNER;
use crate::slice::approval_question;

/// A new project's record, set up slice first, with `done` over, `running`
/// running and its Project Agent's conversation open.
fn sliced(done: &[CreationStep], running: CreationStep) -> CreationRecord {
    let mut steps: Vec<(CreationStep, StepState)> =
        done.iter().map(|step| (*step, StepState::Done)).collect();
    steps.push((running, StepState::Running));
    let mut record = record(CreatorMode::NewProject, &steps);
    record.slice_first = true;
    record.agent = Some(agent());
    record.approved = true;
    record.slice = Some(json!({
        "summary": "One level.",
        "code": [{"what": "The level."}],
        "media": [{"item": "enemy/slime", "agent": "ghost", "what": "A slime."}]
    }));
    record
}

/// `rig`, setting projects up slice first.
fn slice_first(mut rig: Rig) -> Rig {
    rig.catalog = slice_catalog();
    rig.catalog.specialists.push(super::designer::designer());
    rig
}

#[test]
fn a_piece_that_ended_while_away_is_taken_and_the_build_goes_on() {
    use CreationStep::*;
    let mut record = sliced(&[SaveConfig, Scaffold, SlicePlan, ApproveSlice], SliceBuild);
    let code = format!("{SLICE_PART}code_0");
    record.tasks.insert(code.clone(), TaskId("c".to_string()));
    record
        .tasks
        .insert(SCAFFOLD_TASK.to_string(), TaskId("s".to_string()));
    record.slice_done.insert(
        format!("{SLICE_PART}media_0"),
        "couldn't start: there is no agent \"ghost\"".to_string(),
    );
    let ended = task("c", "coder", TaskStatus::Succeeded, Some("run-c"));
    let scaffold = task("s", "scaffolder", TaskStatus::Succeeded, Some("run-s"));
    let mut h = slice_first(resumable(&record, &[ended, scaffold], Vec::new())).start();
    reopen(&mut h);
    let deriver = h.task_started();
    assert_eq!(
        h.rig.backend.started_task(&deriver).specialist,
        "job-deriver"
    );
    let saved = h.rig.store.inner.load_creation().unwrap().unwrap();
    assert_eq!(saved.slice_done[&code], "done");
    assert!(saved.settled(SliceBuild));
    h.stop();
}

#[test]
fn jobs_that_came_back_while_away_are_kept_and_the_panels_start() {
    use CreationStep::*;
    let mut record = sliced(
        &[SaveConfig, Scaffold, SlicePlan, ApproveSlice, SliceBuild],
        Jobs,
    );
    record
        .tasks
        .insert(JOBS_TASK.to_string(), TaskId("j".to_string()));
    let mut ended = task("j", "job-deriver", TaskStatus::Succeeded, Some("run-j"));
    ended.result = Some(TaskResult {
        summary: super::slice::jobs(),
        ..TaskResult::default()
    });
    let mut h = slice_first(resumable(&record, &[ended], Vec::new())).start();
    reopen(&mut h);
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
fn a_slice_waiting_for_approval_waits_and_its_answer_still_counts() {
    use CreationStep::*;
    let mut record = sliced(&[SaveConfig, Scaffold, SlicePlan], ApproveSlice);
    record.approved = false;
    let question = approval_question("One level.");
    record.approval = Some(question.id.clone());
    let rig = slice_first(resumable(&record, &[], Vec::new()));
    let message = new_message(Role::Agent, MessageContent::Question(question.clone()));
    rig.store
        .inner
        .append_transcript(&agent(), &TranscriptRecord::Message { message })
        .unwrap();
    let mut h = rig.start();
    reopen(&mut h);
    h.send(Command::AnswerQuestion {
        conversation: agent(),
        question: question.id,
        answer: Answer::Option(0),
    });
    let code = h.task_started();
    assert_eq!(h.rig.backend.started_task(&code).specialist, "coder");
    let saved = h.rig.store.inner.load_creation().unwrap().unwrap();
    assert!(saved.approved);
    assert_eq!(saved.approval, None);
    h.stop();
}

#[test]
fn a_designer_that_ended_while_away_is_finished_and_the_review_is_skipped() {
    use CreationStep::*;
    let mut record = sliced(
        &[
            SaveConfig,
            Scaffold,
            SlicePlan,
            ApproveSlice,
            SliceBuild,
            Jobs,
        ],
        Panels,
    );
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
    let mut h = slice_first(resumable(&record, &[ended], Vec::new())).start();
    reopen(&mut h);
    assert_eq!(finished(&mut h), agent());
    let saved = h.rig.store.inner.load_creation().unwrap().unwrap();
    assert_eq!(
        saved.step(GapReview).map(|known| known.state.clone()),
        Some(StepState::Skipped)
    );
    h.stop();
}
