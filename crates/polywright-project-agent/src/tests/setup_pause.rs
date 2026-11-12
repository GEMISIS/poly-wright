//! A setup read back as its project opens starts no step on its own: it
//! follows the runs it had and takes their ends, and each step that had not
//! started waits for the user to continue (issue #250).

use polywright_backend::TaskEvent;
use polywright_core::conversation::CreatorMode;
use polywright_core::creation::{
    AgentOutcome, CreationRecord, JOBS_TASK, LIVE_VIEW_TASK, PANELS_TASK, SCAFFOLD_TASK,
};
use polywright_core::jobs::{Jobs, JobsDerived, Seen};
use polywright_core::store::StateStore;
use polywright_core::task::{TaskResult, TaskStatus};
use polywright_core::worker::{CreationProgress, CreationStep, StepState};
use polywright_core::{Command, Event, TaskId};

use super::jobs_resume::jobs_first;
use super::kept_waiting::composer_waiting;
use super::resume::{agent, handed_over, record, resumable, task};
use super::support::*;
use crate::generate::PANELS_FAILED;
use crate::panels::PANEL_DESIGNER;
use crate::setup_flow::AWAITING_AGENTS;
use crate::setup_pause::starts_left;

/// What the live view the proposal asked for shows.
const WANTED: &str = "The app's screen.";

/// Open the project in `unit`: whether its setting up came back paused
/// (none: it did not come back), and what was said until the service was
/// idle again.
fn open(unit: &Unit) -> (Option<bool>, Vec<Event>) {
    unit.service.open_conversation();
    let events = unit.events();
    let paused = events.iter().find_map(|event| match event {
        Event::CreationResumed { paused, .. } => Some(*paused),
        _ => None,
    });
    (paused, events)
}

/// The user continues setting up: what was said until the service was idle
/// again.
fn continued(unit: &Unit) -> Vec<Event> {
    unit.service.handle(Command::ContinueSetup);
    unit.events()
}

/// The news of each step among `events`, in order.
fn states(events: &[Event]) -> Vec<(CreationStep, StepState)> {
    super::creator::progress(events)
        .into_iter()
        .map(|progress| (progress.step, progress.state))
        .collect()
}

/// Whether `events` say setting up is over.
fn over(events: &[Event]) -> bool {
    events
        .iter()
        .any(|event| matches!(event, Event::CreationFinished { .. }))
}

/// The record of setting up, as the store keeps it.
fn saved(unit: &Unit) -> CreationRecord {
    unit.rig.store.inner.load_creation().unwrap().unwrap()
}

/// The `count` tasks the backend was asked to start, by specialist, once
/// it has them: a task reaches it a moment after the service launched it.
fn started(unit: &Unit, count: usize) -> Vec<String> {
    let started = unit.rig.backend.wait_started(count);
    started.into_iter().map(|task| task.specialist).collect()
}

/// How many tasks the service runs or follows. One it launches counts at
/// once, before the backend has it, so none launched is told for sure.
fn live(unit: &Unit) -> usize {
    unit.service.state().tasks.len()
}

/// Wait until the backend follows `task`'s run, and nothing else.
fn followed(unit: &Unit, task: &str, run: &str) {
    let want = vec![(TaskId(task.to_string()), run.to_string())];
    polywright_testkit::wait_until("the run to be followed", &mut || {
        unit.rig.backend.followed() == want
    });
}

/// A new project's record, set up through its jobs, with `done` over and
/// its Project Agent's conversation open.
fn through_jobs(done: &[CreationStep]) -> CreationRecord {
    let steps: Vec<(CreationStep, StepState)> =
        done.iter().map(|step| (*step, StepState::Done)).collect();
    let mut record = record(CreatorMode::NewProject, &steps);
    record.jobs_first = true;
    record.agent = Some(agent());
    record
}

/// A new project's record whose scaffolder, `s`, runs, with the live view
/// the proposal asked for (or none), and that task.
fn scaffolding(live_view: Option<&str>) -> (CreationRecord, polywright_core::task::TaskRecord) {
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
    record.live_view = live_view.map(str::to_string);
    let running = task(
        "s",
        "scaffolder",
        TaskStatus::Running { stage: None },
        Some("run-s"),
    );
    (record, running)
}

/// The scaffolder `s` ends well: what was said until the service was idle.
fn scaffolded(unit: &Unit) -> Vec<Event> {
    let scaffold = TaskId("s".to_string());
    unit.rig.backend.emit(
        &scaffold,
        TaskEvent::Finished {
            task: scaffold.clone(),
            status: TaskStatus::Succeeded,
            result: None,
        },
    );
    // Its watcher takes the end: the service is idle once it has.
    polywright_testkit::wait_until("the scaffolder's end to be taken", &mut || {
        !unit.service.state().tasks.contains_key(&scaffold)
    });
    unit.events()
}

fn progressed(record: &mut CreationRecord, step: CreationStep, state: StepState) {
    record.progressed(CreationProgress::new(step, state, None));
}

#[test]
fn a_setup_has_a_start_left_only_while_a_run_of_it_has_not_started() {
    use CreationStep::*;
    // Straight from the design: the panel designer has not started.
    let waiting = handed_over(None, true);
    assert!(starts_left(&waiting));
    // Over, nothing of it is left.
    let mut finished = waiting.clone();
    finished.finished = true;
    assert!(!starts_left(&finished));
    // Its designer runs: followed, and nothing else starts after it.
    let mut designing = handed_over(Some(StepState::Running), true);
    designing
        .tasks
        .insert(PANELS_TASK.to_string(), TaskId("d".to_string()));
    assert!(!starts_left(&designing));
    assert!(!starts_left(&handed_over(Some(StepState::Done), true)));
    // No panels were asked for.
    assert!(!starts_left(&handed_over(None, false)));

    // A live view's coder starts once the scaffold lands.
    let (mut scaffold, _) = scaffolding(Some(WANTED));
    scaffold.panels_request = None;
    assert!(starts_left(&scaffold));
    let (mut plain, _) = scaffolding(None);
    plain.panels_request = None;
    assert!(!starts_left(&plain), "only its scaffolder, which runs");
    // The scaffold landed with conflicts: its coder is not started.
    let mut conflicted = handed_over(None, false);
    conflicted.live_view = Some(WANTED.to_string());
    assert!(!starts_left(&conflicted));
    // Held since the scaffold landed while paused.
    progressed(&mut conflicted, LiveView, StepState::Pending);
    assert!(starts_left(&conflicted));

    // Through its jobs: the deriver, the designer, the review's round.
    assert!(starts_left(&through_jobs(&[SaveConfig, Scaffold])));
    let mut deriving = through_jobs(&[SaveConfig, Scaffold]);
    progressed(&mut deriving, Jobs, StepState::Running);
    deriving
        .tasks
        .insert(JOBS_TASK.to_string(), TaskId("j".to_string()));
    assert!(starts_left(&deriving), "its panels come after");
    let mut reviewing = through_jobs(&[SaveConfig, Scaffold, Jobs, Panels]);
    assert!(starts_left(&reviewing), "the review may send a round back");
    reviewing.gap_rounds = 1;
    assert!(!starts_left(&reviewing), "its one round was sent");
    assert!(!starts_left(&through_jobs(&[
        SaveConfig, Scaffold, Jobs, Panels, GapReview
    ])));
}

#[test]
fn jobs_that_had_not_started_wait_for_the_user_to_continue() {
    use CreationStep::*;
    let record = through_jobs(&[SaveConfig, Scaffold]);
    let unit = jobs_first(resumable(&record, &[], Vec::new())).unit();
    let (paused, events) = open(&unit);
    assert_eq!(paused, Some(true));
    assert_eq!(live(&unit), 0, "opening the project starts nothing");
    assert!(states(&events).is_empty(), "{events:?}");
    assert!(unit.service.setup_paused());

    let events = continued(&unit);
    assert_eq!(started(&unit, 1), ["job-deriver"]);
    assert!(states(&events).contains(&(Jobs, StepState::Running)));
    assert!(saved(&unit).task(JOBS_TASK).is_some());
    assert!(!unit.service.setup_paused());
    // It is not paused any more: continuing again does nothing.
    assert!(continued(&unit).is_empty());
    assert_eq!(live(&unit), 1);
}

#[test]
fn jobs_that_came_back_while_away_are_kept_and_their_panels_wait() {
    use CreationStep::*;
    let mut record = through_jobs(&[SaveConfig, Scaffold]);
    progressed(&mut record, Jobs, StepState::Running);
    record
        .tasks
        .insert(JOBS_TASK.to_string(), TaskId("j".to_string()));
    let mut ended = task("j", "job-deriver", TaskStatus::Succeeded, Some("run-j"));
    ended.result = Some(TaskResult {
        summary: super::jobs_first::jobs(),
        ..TaskResult::default()
    });
    let unit = jobs_first(resumable(&record, &[ended], Vec::new())).unit();
    let (paused, events) = open(&unit);
    assert_eq!(paused, Some(true));
    // Its end is taken: the jobs are kept, and the step is done.
    assert!(states(&events).contains(&(Jobs, StepState::Done)));
    let jobs = unit.rig.store.inner.load_jobs().unwrap().unwrap();
    assert_eq!(jobs.jobs.len(), 2);
    // The step after it does not start.
    assert_eq!(live(&unit), 0);
    assert!(!states(&events).contains(&(Panels, StepState::Running)));
    assert!(!saved(&unit).finished);

    let events = continued(&unit);
    assert!(states(&events).contains(&(Panels, StepState::Running)));
    let designer = unit.rig.backend.wait_started(1).remove(0);
    assert_eq!(designer.specialist, PANEL_DESIGNER);
    assert!(designer.context.iter().any(|(name, _)| name == "jobs"));
}

#[test]
fn panels_that_waited_for_the_agents_still_wait_once_the_agents_are_over() {
    use CreationStep::*;
    let mut rig = Rig::new(Vec::new());
    rig.catalog.specialists.push(super::designer::designer());
    let unit = rig.unit();
    let home = unit.service.open_conversation();
    composer_waiting(&unit, &home);
    let request = Some("The starting panels.".to_string());
    unit.service
        .change_record(&mut |record| record.panels_request = request.clone());
    let unit = unit.reopened();
    let (paused, events) = open(&unit);
    assert_eq!(paused, Some(true));
    let waiting = super::creator::progress(&events);
    let waiting = waiting.iter().find(|known| known.step == Panels).unwrap();
    assert_eq!(waiting.state, StepState::Pending);
    assert_eq!(waiting.detail.as_deref(), Some(AWAITING_AGENTS));

    // The design the user OKs is their gesture; the panels after it wait.
    unit.service.agent_came_out("composer", AgentOutcome::Made);
    let events = unit.events();
    assert_eq!(live(&unit), 0, "{events:?}");
    assert!(!states(&events).contains(&(Panels, StepState::Running)));

    let events = continued(&unit);
    assert_eq!(started(&unit, 1), [PANEL_DESIGNER]);
    assert!(states(&events).contains(&(Panels, StepState::Running)));
    assert!(!over(&events), "its designer runs");
}

/// A record set up through its jobs whose panels are made, before its gap
/// review, and its rig: with `jobs` kept, one of which no panel covers.
fn before_the_review(jobs: bool) -> Unit {
    use CreationStep::{Panels, SaveConfig, Scaffold};
    let record = through_jobs(&[SaveConfig, Scaffold, CreationStep::Jobs, Panels]);
    let rig = jobs_first(resumable(&record, &[], Vec::new()));
    if jobs {
        let derived: JobsDerived = serde_json::from_str(&super::jobs_first::jobs()).unwrap();
        let jobs = Jobs::derived(derived, Seen::default());
        rig.store.inner.save_jobs(&jobs).unwrap();
    }
    rig.unit()
}

#[test]
fn a_gap_review_sends_nothing_back_until_the_user_continues() {
    use CreationStep::*;
    let unit = before_the_review(true);
    let (paused, events) = open(&unit);
    assert_eq!(paused, Some(true));
    assert_eq!(live(&unit), 0);
    assert!(states(&events).is_empty(), "{events:?}");
    assert_eq!(saved(&unit).gap_rounds, 0);
    assert!(!saved(&unit).finished);

    let events = continued(&unit);
    let review = super::creator::progress(&events);
    let review = review.iter().find(|known| known.step == GapReview).unwrap();
    assert_eq!(review.state, StepState::Running);
    assert_eq!(
        review.detail.as_deref(),
        Some("Sending 1 gap back to the panel designer")
    );
    assert_eq!(started(&unit, 1), [PANEL_DESIGNER]);
    assert_eq!(saved(&unit).gap_rounds, 1);
}

#[test]
fn a_gap_review_with_nothing_to_send_back_ends_setting_up_while_paused() {
    use CreationStep::*;
    let unit = before_the_review(false);
    let (paused, events) = open(&unit);
    // It could not be told as the record was read: no run came of it.
    assert_eq!(paused, Some(true));
    assert!(states(&events).contains(&(GapReview, StepState::Done)));
    assert!(over(&events));
    assert!(saved(&unit).finished);
    assert_eq!(live(&unit), 0);
    // Over, nothing of it is paused, and continuing does nothing.
    assert!(!unit.service.setup_paused());
    assert!(continued(&unit).is_empty());
}

#[test]
fn a_scaffold_that_lands_while_paused_holds_its_live_view_and_its_panels() {
    use CreationStep::*;
    let (record, running) = scaffolding(Some(WANTED));
    let unit = resumable(&record, &[running], Vec::new()).unit();
    let (paused, _) = open(&unit);
    assert_eq!(paused, Some(true));
    followed(&unit, "s", "run-s");

    // Its end is taken: it lands, and the interview ends.
    let events = scaffolded(&unit);
    assert!(unit.rig.lander.calls().contains(&"land s".to_string()));
    assert!(states(&events).contains(&(Scaffold, StepState::Done)));
    assert!(states(&events).contains(&(LiveView, StepState::Pending)));
    assert_eq!(live(&unit), 0, "neither its coder nor a designer");
    assert!(!over(&events));
    let kept = saved(&unit);
    assert!(kept.agent.is_some());
    assert!(kept.live_view_held());
    assert!(!kept.finished);

    // Closed again while paused, it reads back as it was.
    let unit = unit.reopened();
    let (paused, events) = open(&unit);
    assert_eq!(paused, Some(true));
    assert!(states(&events).is_empty(), "{events:?}");
    assert_eq!(live(&unit), 0);
    assert_eq!(saved(&unit), kept);

    // Continued, its coder starts; with no panel designer in this build
    // the panels fail, and setting up is over.
    let events = continued(&unit);
    let coder = unit.rig.backend.wait_started(1).remove(0);
    assert_eq!(coder.title, "Add the live view client");
    assert!(states(&events).contains(&(LiveView, StepState::Running)));
    let failed = StepState::Failed(PANELS_FAILED.to_string());
    assert!(states(&events).contains(&(Panels, failed)));
    assert!(over(&events));
    let kept = saved(&unit);
    assert!(kept.finished);
    assert!(kept.task(LIVE_VIEW_TASK).is_some());
    assert_eq!(kept.live_view, None);
}

#[test]
fn a_setup_whose_panels_are_over_is_not_ended_while_its_live_view_is_held() {
    use CreationStep::*;
    let mut record = handed_over(Some(StepState::Done), true);
    record.live_view = Some(WANTED.to_string());
    progressed(&mut record, LiveView, StepState::Pending);
    let unit = resumable(&record, &[], Vec::new()).unit();
    let (paused, events) = open(&unit);
    assert_eq!(paused, Some(true));
    // Ended, it would not be carried on, and its coder would never start;
    // nor is the step said to have failed, with no coder to have lost.
    assert!(!over(&events));
    assert!(states(&events).is_empty(), "{events:?}");
    assert_eq!(live(&unit), 0);
    assert_eq!(saved(&unit), record);

    let events = continued(&unit);
    assert_eq!(started(&unit, 1), ["coder"]);
    assert!(over(&events));
    assert!(saved(&unit).finished);
}

#[test]
fn a_scaffold_that_lands_while_paused_with_no_live_view_holds_none() {
    use CreationStep::*;
    let (record, running) = scaffolding(None);
    let unit = resumable(&record, &[running], Vec::new()).unit();
    let (paused, _) = open(&unit);
    assert_eq!(paused, Some(true), "its panels have not started");
    let events = scaffolded(&unit);
    assert!(!states(&events).iter().any(|(step, _)| *step == LiveView));
    assert!(!over(&events), "its panels wait");
    assert!(!saved(&unit).live_view_held());

    let events = continued(&unit);
    let failed = StepState::Failed(PANELS_FAILED.to_string());
    assert!(states(&events).contains(&(Panels, failed)));
    assert!(over(&events));
    assert_eq!(live(&unit), 0);
}

#[test]
fn continuing_while_the_scaffolder_runs_lets_its_end_carry_setting_up_on() {
    use CreationStep::*;
    let (record, running) = scaffolding(Some(WANTED));
    let unit = resumable(&record, &[running], Vec::new()).unit();
    let (paused, _) = open(&unit);
    assert_eq!(paused, Some(true));
    // The interview has not ended: there is nothing to start yet.
    assert!(continued(&unit).is_empty());
    assert_eq!(live(&unit), 1, "only its scaffolder");
    assert!(!unit.service.setup_paused());

    // Its end carries on as it always did: the coder starts with it.
    let events = scaffolded(&unit);
    assert_eq!(started(&unit, 1), ["coder"]);
    assert!(states(&events).contains(&(LiveView, StepState::Running)));
    assert!(over(&events));
}

#[test]
fn a_setup_with_nothing_left_to_start_is_not_paused() {
    // Only its panel designer, which runs, is left: it is followed.
    let mut record = handed_over(Some(StepState::Running), true);
    record
        .tasks
        .insert(PANELS_TASK.to_string(), TaskId("d".to_string()));
    let running = task(
        "d",
        PANEL_DESIGNER,
        TaskStatus::Running { stage: None },
        Some("run-d"),
    );
    let unit = resumable(&record, &[running], Vec::new()).unit();
    let (paused, _) = open(&unit);
    assert_eq!(paused, Some(false));
    assert!(!unit.service.setup_paused());
    followed(&unit, "d", "run-d");
    assert!(continued(&unit).is_empty());

    // A project that is not being set up has nothing to continue.
    let unit = Rig::new(Vec::new()).unit();
    assert_eq!(open(&unit).0, None);
    assert!(continued(&unit).is_empty());
}
