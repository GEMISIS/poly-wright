//! Setting a project up across a restart: picked up where it was the next
//! time the project opens, never repeating a finished step.

use std::path::PathBuf;

use polywright_backend::TaskEvent;
use polywright_core::clock::Timestamp;
use polywright_core::conversation::{ConversationKind, CreatorMode, MessageContent, NoticeTone};
use polywright_core::creation::{CreationRecord, PANELS_TASK, SCAFFOLD_TASK};
use polywright_core::landing::Lander;
use polywright_core::store::{StateStore, TranscriptRecord};
use polywright_core::task::{TaskDisposition, TaskRecord, TaskResult, TaskStatus};
use polywright_core::worker::{CreationProgress, CreationStep, StepState};
use polywright_core::{Command, ConversationId, Event, TaskId};

use super::creator::{finished, progress, project_agent_opened, step};
use super::support::*;
use crate::creator::SET_UP;
use crate::resume::SCAFFOLD_STOPPED;

/// The retired panel designer's id, as an older build's records name it.
const PANEL_DESIGNER: &str = "panel_designer";

pub(crate) fn interview() -> ConversationId {
    ConversationId("conv_interview".to_string())
}

pub(crate) fn agent() -> ConversationId {
    ConversationId("conv_agent".to_string())
}

/// A record of setting up "Todo", as far as `steps` went.
pub(crate) fn record(mode: CreatorMode, steps: &[(CreationStep, StepState)]) -> CreationRecord {
    let mut record = CreationRecord::started(mode, "Todo", &interview(), "p");
    record.panels_request = Some("The starting panels.".to_string());
    for (step, state) in steps {
        record.progressed(CreationProgress {
            step: *step,
            state: state.clone(),
            detail: None,
            retries: Vec::new(),
        });
    }
    record
}

pub(crate) fn task(
    id: &str,
    specialist: &str,
    status: TaskStatus,
    run: Option<&str>,
) -> TaskRecord {
    TaskRecord {
        id: TaskId(id.to_string()),
        conversation: Some(if specialist == PANEL_DESIGNER {
            agent()
        } else {
            interview()
        }),
        specialist: specialist.to_string(),
        title: format!("Task {id}"),
        instructions: "Do it".to_string(),
        constraints: Vec::new(),
        workdir: PathBuf::from(format!("/work/{id}")),
        branch: None,
        base: None,
        created_at: Timestamp::now(),
        status,
        run_id: run.map(str::to_string),
        result: Some(TaskResult {
            summary: "Scaffolded.".to_string(),
            ..TaskResult::default()
        }),
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
    }
}

/// A project whose setting up stopped as `record` says, with `tasks`; the
/// reasoner plays `steps`.
pub(crate) fn resumable(record: &CreationRecord, tasks: &[TaskRecord], steps: Vec<Step>) -> Rig {
    let rig = Rig::new(steps);
    let opened = TranscriptRecord::opened(ConversationKind::Creator(record.mode));
    rig.store
        .inner
        .append_transcript(&record.interview, &opened)
        .unwrap();
    if let Some(agent) = &record.agent {
        let opened = TranscriptRecord::opened(ConversationKind::ProjectAgent);
        rig.store.inner.append_transcript(agent, &opened).unwrap();
    }
    for task in tasks {
        rig.store.inner.save_task(task).unwrap();
        rig.lander.open(&task.id).unwrap();
    }
    rig.store.inner.save_creation(record).unwrap();
    rig
}

/// Open the project, and return the steps setting up resumed with.
pub(crate) fn reopen(h: &mut Harness) -> (CreatorMode, Vec<CreationProgress>) {
    h.send(Command::OpenConversation);
    match h.next("setting up to resume", &|e| {
        matches!(e, Event::CreationResumed { .. })
    }) {
        Event::CreationResumed { mode, steps, .. } => (mode, steps),
        other => unreachable!("{other:?}"),
    }
}

/// Wait until setting up, read back, pauses at a step that had not
/// started ([`Event::CreationPaused`]), then continue it as the user
/// does: nothing of it starts before.
pub(crate) fn continue_paused(h: &mut Harness) {
    h.until("setting up to pause", &|seen| {
        seen.iter().any(|e| matches!(e, Event::CreationPaused(_)))
    });
    assert!(h.rig.backend.started().is_empty(), "nothing started");
    h.send(Command::ContinueSetup);
}

fn saved(h: &Harness) -> CreationRecord {
    h.rig.store.inner.load_creation().unwrap().unwrap()
}

#[test]
fn a_scaffolder_still_running_lands_and_setting_up_carries_on_once_continued() {
    let mut record = record(
        CreatorMode::NewProject,
        &[
            (CreationStep::SaveConfig, StepState::Done),
            (CreationStep::Scaffold, StepState::Running),
        ],
    );
    let scaffold = TaskId("s".to_string());
    record
        .tasks
        .insert(SCAFFOLD_TASK.to_string(), scaffold.clone());
    let running = task(
        "s",
        "scaffolder",
        TaskStatus::Running { stage: None },
        Some("run-s"),
    );
    let mut h = resumable(&record, &[running], Vec::new()).start();
    let (mode, steps) = reopen(&mut h);
    assert_eq!(mode, CreatorMode::NewProject);
    assert_eq!(steps, record.steps);
    // The interview is the conversation shown until it ends.
    match h.next("the interview", &|e| {
        matches!(e, Event::ConversationOpened { .. })
    }) {
        Event::ConversationOpened {
            conversation, kind, ..
        } => {
            assert_eq!(conversation, interview());
            assert_eq!(kind, ConversationKind::Creator(CreatorMode::NewProject));
        }
        other => unreachable!("{other:?}"),
    }
    let backend = h.rig.backend.clone();
    polywright_testkit::wait_until("the scaffolder to be followed", &mut || {
        backend.followed() == vec![(scaffold.clone(), "run-s".to_string())]
    });
    h.rig.backend.emit(
        &scaffold,
        TaskEvent::Finished {
            task: scaffold.clone(),
            status: TaskStatus::Succeeded,
            result: None,
        },
    );
    let (fresh, messages) = project_agent_opened(&mut h);
    assert_eq!(
        messages[0].content,
        MessageContent::Notice {
            text: format!(
                "Todo's starting setup is in your project. {}",
                crate::setup_agents::STILL_SETTING_UP
            ),
            tone: NoticeTone::Success,
        }
    );
    // Its panels wait for the user, whose continue carries it on.
    continue_paused(&mut h);
    assert_eq!(finished(&mut h), fresh);
    // It landed through its workspace, found again after the restart.
    assert!(h.rig.lander.calls().contains(&"land s".to_string()));
    assert!(h.rig.vcs.calls().is_empty());
    let saved = saved(&h);
    assert!(saved.finished);
    assert_eq!(saved.agent, Some(fresh));
    assert!(saved.settled(CreationStep::Scaffold));
    assert!(saved.panels.is_empty());
    // The interview's proposal got the scaffolder's result.
    let (text, is_error) = super::creator::saved_result(&h.rig, &interview(), "p");
    assert!(!is_error);
    assert!(text.contains("succeeded"), "{text}");
    h.stop();
}

#[test]
fn a_scaffolder_that_ended_while_away_is_finished_now() {
    let mut record = record(
        CreatorMode::NewProject,
        &[
            (CreationStep::SaveConfig, StepState::Done),
            (CreationStep::Scaffold, StepState::Running),
        ],
    );
    record
        .tasks
        .insert(SCAFFOLD_TASK.to_string(), TaskId("s".to_string()));
    let ended = task("s", "scaffolder", TaskStatus::Succeeded, Some("run-s"));
    let mut h = resumable(&record, &[ended], Vec::new()).start();
    reopen(&mut h);
    let (fresh, _) = project_agent_opened(&mut h);
    continue_paused(&mut h);
    assert_eq!(finished(&mut h), fresh);
    // Not followed again: its end was only waiting to be handled.
    assert!(h.rig.backend.followed().is_empty());
    let all = h.all();
    assert!(progress(&all).contains(&step(CreationStep::Scaffold, StepState::Done, None)));
    let (text, _) = super::creator::saved_result(&h.rig, &interview(), "p");
    assert!(text.contains("Scaffolded."), "{text}");
    h.stop();
}

#[test]
fn a_scaffolder_that_never_started_says_so_and_the_project_opens() {
    let record = record(
        CreatorMode::NewProject,
        &[(CreationStep::SaveConfig, StepState::Running)],
    );
    let mut h = resumable(&record, &[], Vec::new()).start();
    reopen(&mut h);
    let (fresh, messages) = project_agent_opened(&mut h);
    assert_eq!(
        messages[0].content,
        MessageContent::Notice {
            text: format!(
                "Todo's configuration is saved. {}",
                crate::setup_agents::STILL_SETTING_UP
            ),
            tone: NoticeTone::Warning,
        }
    );
    continue_paused(&mut h);
    assert_eq!(finished(&mut h), fresh);
    let all = h.all();
    assert_eq!(
        progress(&all)[..2],
        [
            step(CreationStep::SaveConfig, StepState::Done, None),
            step(
                CreationStep::Scaffold,
                StepState::Failed(SCAFFOLD_STOPPED.to_string()),
                None
            ),
        ]
    );
    assert!(h.rig.backend.started().is_empty(), "nothing restarts");
    let (text, is_error) = super::creator::saved_result(&h.rig, &interview(), "p");
    assert!(is_error);
    assert!(text.ends_with(SCAFFOLD_STOPPED), "{text}");
    h.stop();

    // An existing project has nothing to scaffold.
    let record = self::record(
        CreatorMode::ExistingProject,
        &[(CreationStep::SaveConfig, StepState::Done)],
    );
    let mut h = resumable(&record, &[], Vec::new()).start();
    reopen(&mut h);
    project_agent_opened(&mut h);
    continue_paused(&mut h);
    finished(&mut h);
    let all = h.all();
    assert_eq!(
        progress(&all)[1],
        step(CreationStep::Scaffold, StepState::Skipped, None)
    );
    assert_eq!(
        super::creator::saved_result(&h.rig, &interview(), "p"),
        (SET_UP.to_string(), false)
    );
    h.stop();
}

#[test]
fn an_interview_that_had_not_ended_ends_now() {
    let record = record(
        CreatorMode::NewProject,
        &[
            (CreationStep::SaveConfig, StepState::Done),
            (CreationStep::Scaffold, StepState::Done),
        ],
    );
    let mut h = resumable(&record, &[], Vec::new()).start();
    reopen(&mut h);
    let (_, messages) = project_agent_opened(&mut h);
    assert_eq!(
        messages[0].content,
        MessageContent::Notice {
            text: format!(
                "Todo's configuration is saved. {}",
                crate::setup_agents::STILL_SETTING_UP
            ),
            tone: NoticeTone::Success,
        }
    );
    continue_paused(&mut h);
    finished(&mut h);
    assert_eq!(
        super::creator::saved_result(&h.rig, &interview(), "p"),
        (SET_UP.to_string(), false)
    );
    h.stop();
}

/// A record whose interview ended into the Project Agent's conversation,
/// with the Panels step as `panels`.
pub(crate) fn handed_over(panels: Option<StepState>, request: bool) -> CreationRecord {
    let mut steps = vec![
        (CreationStep::SaveConfig, StepState::Done),
        (CreationStep::Scaffold, StepState::Done),
    ];
    steps.extend(panels.map(|state| (CreationStep::Panels, state)));
    let mut record = record(CreatorMode::NewProject, &steps);
    record.agent = Some(agent());
    if !request {
        record.panels_request = None;
    }
    record
}

#[test]
fn setting_up_whose_steps_are_all_over_only_says_so() {
    let record = handed_over(Some(StepState::Done), true);
    let mut h = resumable(&record, &[], Vec::new()).start();
    reopen(&mut h);
    assert_eq!(finished(&mut h), agent());
    assert!(saved(&h).finished);
    // Nothing ran again.
    h.sync();
    assert_eq!(h.rig.reasoner.request_count(), 0);
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}

#[test]
fn panels_that_had_not_started_are_made_once_continued() {
    // Each kind's own panel was still to be made, which writes into the
    // project: it waits for the user to continue, request kept or not.
    for request in [true, false] {
        let record = handed_over(Some(StepState::Pending), request);
        let mut h = resumable(&record, &[], Vec::new()).start();
        reopen(&mut h);
        h.next("the Project Agent's conversation to open", &|e| {
            matches!(e, Event::ConversationOpened { conversation, .. } if *conversation == agent())
        });
        continue_paused(&mut h);
        assert_eq!(finished(&mut h), agent());
        let all = h.all();
        let paused = |e: &&Event| matches!(e, Event::CreationPaused(_));
        assert_eq!(all.iter().filter(paused).count(), 1);
        assert_eq!(
            progress(&all).last(),
            Some(&step(
                CreationStep::Panels,
                StepState::Done,
                Some("0 panels")
            ))
        );
        assert!(saved(&h).finished);
        h.stop();
    }
}

#[test]
fn a_panel_designer_an_older_build_left_running_is_followed_and_the_kinds_get_their_panels() {
    // An older build's panel designer task is followed to its end; each
    // kind's own panel waits for the user to continue.
    let mut record = handed_over(Some(StepState::Running), true);
    record
        .tasks
        .insert(PANELS_TASK.to_string(), TaskId("d".to_string()));
    let failed = task(
        "d",
        PANEL_DESIGNER,
        TaskStatus::Failed {
            message: "no".to_string(),
        },
        Some("run-d"),
    );
    let mut h = resumable(&record, &[failed], Vec::new()).start();
    reopen(&mut h);
    continue_paused(&mut h);
    assert_eq!(finished(&mut h), agent());
    assert!(h.rig.backend.followed().is_empty());
    assert!(saved(&h).panels.is_empty());
    let all = h.all();
    assert_eq!(
        progress(&all).last(),
        Some(&step(
            CreationStep::Panels,
            StepState::Done,
            Some("0 panels")
        ))
    );
    h.stop();
}

#[test]
fn a_record_that_cannot_be_read_is_left_with_a_warning() {
    let record = handed_over(Some(StepState::Running), true);
    let rig = resumable(&record, &[], Vec::new());
    rig.store.fail.set("load_creation");
    let mut h = rig.start();
    h.send(Command::OpenConversation);
    let warning = h.notice();
    assert!(
        warning.starts_with("Couldn't read how setting this project up went ("),
        "{warning}"
    );
    h.sync();
    assert_eq!(h.count(&|e| matches!(e, Event::CreationResumed { .. })), 0);
    h.stop();
}

#[test]
fn a_finished_record_or_none_resumes_nothing() {
    let mut done = handed_over(Some(StepState::Done), true);
    done.finished = true;
    let mut h = resumable(&done, &[], Vec::new()).start();
    h.send(Command::OpenConversation);
    h.next("the conversation", &|e| {
        matches!(e, Event::ConversationOpened { .. })
    });
    h.sync();
    assert_eq!(h.count(&|e| matches!(e, Event::CreationResumed { .. })), 0);
    h.stop();
}

#[test]
fn a_finished_setup_with_agents_it_could_not_make_comes_back_to_try_them_again() {
    use polywright_core::creation::{AgentOutcome, SetupAgent};
    let mut done = handed_over(Some(StepState::Done), true);
    done.finished = true;
    done.agents.insert(
        "composer".to_string(),
        SetupAgent {
            name: "Composer".to_string(),
            proposal: serde_json::json!({"id": "composer", "name": "Composer",
                                         "purpose": "p", "why": "w"}),
            outcome: AgentOutcome::Failed("refused".to_string()),
        },
    );
    let mut h = resumable(&done, &[], Vec::new()).start();
    h.send(Command::OpenConversation);
    let finished = match h.next("the resumed setup", &|e| {
        matches!(e, Event::CreationResumed { .. })
    }) {
        Event::CreationResumed { finished, .. } => finished,
        other => unreachable!("{other:?}"),
    };
    assert!(finished, "it stays over");
    // Its Try again works: the record is loaded and its conversation open.
    // The composer makes no piece, so PolyWright hooks it up itself.
    h.send(Command::RetrySetupAgent("composer".to_string()));
    h.next("the proposal", &|e| {
        matches!(e, Event::SpecialistProposed { specialist, .. } if specialist.id == "composer")
    });
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}

#[test]
fn a_record_that_cannot_be_saved_says_so() {
    let rig = Rig::new(Vec::new());
    rig.store.fail.set("save_creation");
    let unit = rig.unit();
    unit.service
        .begin_record(record(CreatorMode::NewProject, &[]));
    unit.service
        .progress(CreationStep::SaveConfig, StepState::Done, None);
    let events = unit.events();
    assert!(
        events.iter().any(|e| matches!(e, Event::Notice { text, .. }
            if text.starts_with("Could not save to .polywright/: "))),
        "{events:?}"
    );
    // Finishing it says so too, and it is finished all the same.
    assert!(matches!(unit.service.finish_record(), Some(Some(_))));
    let events = unit.events();
    assert!(
        events.iter().any(|e| matches!(e, Event::Notice { text, .. }
            if text.starts_with("Could not save to .polywright/: "))),
        "{events:?}"
    );
    // Without a record, nothing is recorded.
    let unit = Rig::new(Vec::new()).unit();
    unit.service
        .progress(CreationStep::SaveConfig, StepState::Done, None);
    assert_eq!(unit.service.creation_record(), None);
    assert_eq!(unit.rig.store.inner.load_creation().unwrap(), None);
}

#[test]
fn an_older_build_s_job_deriver_that_ended_beside_a_running_scaffolder_starts_nothing() {
    let mut record = record(
        CreatorMode::NewProject,
        &[
            (CreationStep::SaveConfig, StepState::Done),
            (CreationStep::Scaffold, StepState::Running),
        ],
    );
    record
        .tasks
        .insert(SCAFFOLD_TASK.to_string(), TaskId("s".to_string()));
    let jobs = polywright_core::creation::JOBS_TASK;
    record
        .tasks
        .insert(jobs.to_string(), TaskId("j".to_string()));
    let running = task(
        "s",
        "scaffolder",
        TaskStatus::Running { stage: None },
        Some("run-s"),
    );
    let derived = task("j", "job-deriver", TaskStatus::Succeeded, Some("run-j"));
    let unit = resumable(&record, &[running, derived], Vec::new()).unit();
    unit.service.open_conversation();
    unit.events();
    // The scaffolder is followed; the deriver's end is taken, and nothing
    // of the jobs is carried on.
    polywright_testkit::wait_until("the scaffolder to be followed", &mut || {
        unit.rig.backend.followed() == [(TaskId("s".to_string()), "run-s".to_string())]
    });
    assert!(unit.rig.backend.started().is_empty());
    // A task of an older setup's part that ends with nobody following it
    // is taken the same way.
    let ended = task("j", "job-deriver", TaskStatus::Succeeded, Some("run-j"));
    unit.service.setup_task_ended(&ended);
    // One that plays no part in setting up is no setup's.
    let other = task("o", "coder", TaskStatus::Succeeded, None);
    unit.service.setup_task_ended(&other);
    assert!(unit.rig.backend.started().is_empty());
}
