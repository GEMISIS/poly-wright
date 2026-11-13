//! A setup read back as its project opens starts no step on its own: it
//! follows the runs it had and takes their ends, and where a step that had
//! not started would start it pauses, once, until the user continues
//! (issue #250). One that comes to no such step is never paused.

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

/// What the live view the proposal asked for shows.
const WANTED: &str = "The app's screen.";

/// Open the project in `unit`: what was said until the service was idle
/// again.
fn open(unit: &Unit) -> Vec<Event> {
    unit.service.open_conversation();
    unit.events()
}

/// How many times `events` say setting up is paused.
fn paused(events: &[Event]) -> usize {
    let said = |event: &&Event| matches!(event, Event::CreationPaused(_));
    events.iter().filter(said).count()
}

/// Whether `events` say a setup was read back.
fn resumed(events: &[Event]) -> bool {
    events
        .iter()
        .any(|event| matches!(event, Event::CreationResumed { .. }))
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
    ended(unit, "s", TaskStatus::Succeeded)
}

/// The task `id`, which runs, ends as `status`: what was said until the
/// service was idle.
fn ended(unit: &Unit, id: &str, status: TaskStatus) -> Vec<Event> {
    let task = TaskId(id.to_string());
    unit.rig.backend.emit(
        &task,
        TaskEvent::Finished {
            task: task.clone(),
            status,
            result: None,
        },
    );
    // Its watcher takes the end: the service is idle once it has.
    polywright_testkit::wait_until("the task's end to be taken", &mut || {
        !unit.service.state().tasks.contains_key(&task)
    });
    unit.events()
}

fn progressed(record: &mut CreationRecord, step: CreationStep, state: StepState) {
    record.progressed(CreationProgress::new(step, state, None));
}

/// Have `record` be set up through its jobs, with its job deriver, `j`,
/// started: that task, ended with the project's jobs.
fn derived(record: &mut CreationRecord) -> polywright_core::task::TaskRecord {
    record.jobs_first = true;
    progressed(record, CreationStep::Jobs, StepState::Running);
    record
        .tasks
        .insert(JOBS_TASK.to_string(), TaskId("j".to_string()));
    let mut ended = task("j", "job-deriver", TaskStatus::Succeeded, Some("run-j"));
    ended.result = Some(TaskResult {
        summary: super::jobs_first::jobs(),
        ..TaskResult::default()
    });
    ended
}

/// Keep the project's jobs in `rig`'s store, as its job deriver left them.
fn keep_jobs(rig: &Rig) {
    let derived: JobsDerived = serde_json::from_str(&super::jobs_first::jobs()).unwrap();
    let jobs = Jobs::derived(derived, Seen::default());
    rig.store.inner.save_jobs(&jobs).unwrap();
}

/// An agent a proposal names, to be designed.
fn composer() -> polywright_backend::tools::ProposedAgent {
    let composer =
        serde_json::json!({"id": "composer", "name": "Composer", "purpose": "p", "why": "w"});
    serde_json::from_value(composer).unwrap()
}

#[test]
fn jobs_that_had_not_started_wait_for_the_user_to_continue() {
    use CreationStep::*;
    let record = through_jobs(&[SaveConfig, Scaffold]);
    let unit = jobs_first(resumable(&record, &[], Vec::new())).unit();
    let events = open(&unit);
    assert!(resumed(&events));
    assert_eq!(paused(&events), 1);
    assert_eq!(live(&unit), 0, "opening the project starts nothing");
    assert!(states(&events).is_empty(), "{events:?}");
    // Coming to the same step again says nothing more.
    unit.service.advance_setup();
    assert!(unit.events().is_empty());
    assert_eq!(live(&unit), 0);

    let events = continued(&unit);
    assert_eq!(started(&unit, 1), ["job-deriver"]);
    assert!(states(&events).contains(&(Jobs, StepState::Running)));
    assert_eq!(paused(&events), 0);
    assert!(saved(&unit).task(JOBS_TASK).is_some());
    // It is not paused any more: nothing is withheld, and continuing
    // again does nothing.
    assert!(!unit.service.withhold());
    assert!(continued(&unit).is_empty());
    assert_eq!(live(&unit), 1);
}

#[test]
fn a_setup_begun_after_one_was_read_back_is_not_paused() {
    use CreationStep::*;
    let read_back = through_jobs(&[SaveConfig, Scaffold]);
    let unit = jobs_first(resumable(&read_back, &[], Vec::new())).unit();
    assert_eq!(paused(&open(&unit)), 1);
    assert!(unit.service.withhold());
    // The user sets a project up anew in the same session: its steps
    // are theirs to start, and the pause read back is not its own.
    unit.service
        .begin_record(through_jobs(&[SaveConfig, Scaffold]));
    assert!(!unit.service.withhold());
    unit.service.advance_setup();
    let events = unit.events();
    assert_eq!(started(&unit, 1), ["job-deriver"]);
    assert!(states(&events).contains(&(Jobs, StepState::Running)));
    assert_eq!(paused(&events), 0);
}

#[test]
fn jobs_that_came_back_while_away_are_kept_and_their_panels_wait() {
    use CreationStep::*;
    let mut record = through_jobs(&[SaveConfig, Scaffold]);
    let ended = derived(&mut record);
    let unit = jobs_first(resumable(&record, &[ended], Vec::new())).unit();
    let events = open(&unit);
    assert_eq!(paused(&events), 1);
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
    let events = open(&unit);
    // Nothing is withheld yet: the panels wait for the agents, as they
    // did, and it is the user's OK they wait for, not a continue.
    assert!(resumed(&events));
    assert_eq!(paused(&events), 0);
    let waiting = super::creator::progress(&events);
    let waiting = waiting.iter().find(|known| known.step == Panels).unwrap();
    assert_eq!(waiting.state, StepState::Pending);
    assert_eq!(waiting.detail.as_deref(), Some(AWAITING_AGENTS));

    // The design the user OKs is their gesture; the panels after it are
    // withheld, and no longer say they wait for the agents.
    unit.service.agent_came_out("composer", AgentOutcome::Made);
    let events = unit.events();
    assert_eq!(paused(&events), 1);
    assert_eq!(live(&unit), 0, "{events:?}");
    assert!(!states(&events).contains(&(Panels, StepState::Running)));
    let waiting = super::creator::progress(&events);
    let waiting = waiting.iter().rfind(|known| known.step == Panels).unwrap();
    assert_eq!(waiting.state, StepState::Pending);
    assert_eq!(waiting.detail, None);
    assert_eq!(saved(&unit).step(Panels).unwrap().detail, None);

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
        keep_jobs(&rig);
    }
    rig.unit()
}

#[test]
fn a_gap_review_sends_nothing_back_until_the_user_continues() {
    use CreationStep::*;
    let unit = before_the_review(true);
    let events = open(&unit);
    assert_eq!(paused(&events), 1);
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
fn a_gap_review_with_nothing_to_send_back_ends_setting_up_unpaused() {
    use CreationStep::*;
    let unit = before_the_review(false);
    let events = open(&unit);
    // No run comes of it, so nothing is withheld: it is never paused.
    assert_eq!(paused(&events), 0);
    assert!(states(&events).contains(&(GapReview, StepState::Done)));
    assert!(over(&events));
    assert!(saved(&unit).finished);
    assert_eq!(live(&unit), 0);
    // Over, nothing of it is withheld, and continuing does nothing.
    assert!(!unit.service.withhold());
    assert!(continued(&unit).is_empty());
}

#[test]
fn a_scaffold_that_lands_while_paused_holds_its_live_view_and_its_panels() {
    use CreationStep::*;
    let (record, running) = scaffolding(Some(WANTED));
    let unit = resumable(&record, &[running], Vec::new()).unit();
    // Its scaffolder runs, and is followed: nothing is withheld yet.
    assert_eq!(paused(&open(&unit)), 0);
    followed(&unit, "s", "run-s");

    // Its end is taken: it lands, and the interview ends. Its coder
    // and its panel designer are both withheld, which is said once.
    let events = scaffolded(&unit);
    assert_eq!(paused(&events), 1);
    assert!(unit.rig.lander.calls().contains(&"land s".to_string()));
    assert!(states(&events).contains(&(Scaffold, StepState::Done)));
    assert!(states(&events).contains(&(LiveView, StepState::Pending)));
    assert_eq!(live(&unit), 0, "neither its coder nor a designer");
    assert!(!over(&events));
    let kept = saved(&unit);
    assert!(kept.agent.is_some());
    assert!(kept.live_view_held());
    assert!(!kept.finished);

    // Closed again while paused, it reads back as it was, and pauses
    // at the same steps as it opens.
    let unit = unit.reopened();
    let events = open(&unit);
    assert_eq!(paused(&events), 1);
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
    let events = open(&unit);
    // Its coder is the one start left, and it is withheld. Ended, the
    // record would not be carried on, and the coder would never start;
    // nor is the step said to have failed, with no coder to have lost.
    assert_eq!(paused(&events), 1);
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
    assert_eq!(paused(&open(&unit)), 0, "its scaffolder runs");
    let events = scaffolded(&unit);
    assert_eq!(paused(&events), 1, "its panels have not started");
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
    assert_eq!(paused(&open(&unit)), 0);
    // The interview has not ended: there is nothing to start yet. The
    // command is the user's gesture all the same, before any step was
    // withheld: nothing is from here on.
    assert!(continued(&unit).is_empty());
    assert_eq!(live(&unit), 1, "only its scaffolder");
    assert!(!unit.service.withhold());

    // Its end carries on as it always did: the coder starts with it.
    let events = scaffolded(&unit);
    assert_eq!(paused(&events), 0);
    assert_eq!(started(&unit, 1), ["coder"]);
    assert!(states(&events).contains(&(LiveView, StepState::Running)));
    assert!(over(&events));
}

#[test]
fn a_setup_with_nothing_left_to_start_is_never_paused_and_ends_by_itself() {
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
    let events = open(&unit);
    assert!(resumed(&events));
    assert_eq!(paused(&events), 0);
    followed(&unit, "d", "run-d");
    // Its end ends setting up: no step was left to withhold.
    let failed = TaskStatus::Failed {
        message: "It stopped.".to_string(),
    };
    let events = ended(&unit, "d", failed);
    assert_eq!(paused(&events), 0);
    assert!(over(&events), "{events:?}");
    assert!(saved(&unit).finished);
    assert!(continued(&unit).is_empty());

    // A project that is not being set up has nothing to continue.
    let unit = Rig::new(Vec::new()).unit();
    assert!(!resumed(&open(&unit)));
    assert!(continued(&unit).is_empty());
}

#[test]
fn jobs_that_came_back_beside_a_scaffolder_still_running_are_kept() {
    use CreationStep::*;
    let (mut record, running) = scaffolding(None);
    let ended = derived(&mut record);
    let unit = jobs_first(resumable(&record, &[running, ended], Vec::new())).unit();
    let events = open(&unit);
    // The jobs' end is taken, which starts nothing; the scaffolder runs
    // on, and is followed. Left untaken, the jobs would be waited for
    // for ever once the scaffold lands.
    assert_eq!(paused(&events), 0);
    assert!(states(&events).contains(&(Jobs, StepState::Done)));
    let jobs = unit.rig.store.inner.load_jobs().unwrap().unwrap();
    assert_eq!(jobs.jobs.len(), 2);
    followed(&unit, "s", "run-s");
    assert_eq!(live(&unit), 1, "only its scaffolder");

    // The scaffold lands: the panels are what comes next, and wait.
    let events = scaffolded(&unit);
    assert_eq!(paused(&events), 1);
    assert_eq!(live(&unit), 0);
    assert!(!states(&events).contains(&(Jobs, StepState::Running)));
    assert!(!states(&events).contains(&(Panels, StepState::Running)));

    let events = continued(&unit);
    assert!(states(&events).contains(&(Panels, StepState::Running)));
    let designer = unit.rig.backend.wait_started(1).remove(0);
    assert_eq!(designer.specialist, PANEL_DESIGNER);
    assert!(designer.context.iter().any(|(name, _)| name == "jobs"));
}

#[test]
fn a_scaffold_and_its_jobs_that_both_ended_while_away_are_taken_and_the_panels_wait() {
    use CreationStep::*;
    let (mut record, mut scaffolder) = scaffolding(None);
    scaffolder.status = TaskStatus::Succeeded;
    let ended = derived(&mut record);
    let unit = jobs_first(resumable(&record, &[scaffolder, ended], Vec::new())).unit();
    let events = open(&unit);
    assert!(states(&events).contains(&(Jobs, StepState::Done)));
    assert!(states(&events).contains(&(Scaffold, StepState::Done)));
    assert!(unit.rig.lander.calls().contains(&"land s".to_string()));
    assert_eq!(paused(&events), 1, "{events:?}");
    assert_eq!(live(&unit), 0);
    assert!(!states(&events).contains(&(Panels, StepState::Running)));

    continued(&unit);
    assert_eq!(started(&unit, 1), [PANEL_DESIGNER]);
}

#[test]
fn panels_continued_while_an_agent_is_tried_again_start_once_it_is_over() {
    use CreationStep::*;
    let record = through_jobs(&[SaveConfig, Scaffold, Jobs]);
    let rig = jobs_first(resumable(&record, &[], Vec::new()));
    keep_jobs(&rig);
    let unit = rig.unit();
    assert_eq!(paused(&open(&unit)), 1);
    assert_eq!(live(&unit), 0);

    // An agent designed while setting up is paused ends: the panels are
    // come to again, still withheld, and that is not said twice.
    let composer = composer();
    unit.service
        .agents_starting(std::slice::from_ref(&composer));
    unit.service.agent_came_out("composer", AgentOutcome::Made);
    let events = unit.events();
    assert_eq!(paused(&events), 0);
    assert_eq!(live(&unit), 0, "{events:?}");

    // It is tried again, and the user continues meanwhile: the panels
    // wait for it, as they would have, not for another continue.
    unit.service
        .agents_starting(std::slice::from_ref(&composer));
    let events = continued(&unit);
    assert_eq!(live(&unit), 0, "{events:?}");
    let waiting = super::creator::progress(&events);
    let waiting = waiting.iter().rfind(|known| known.step == Panels).unwrap();
    assert_eq!(waiting.state, StepState::Pending);
    assert_eq!(waiting.detail.as_deref(), Some(AWAITING_AGENTS));

    // Its end starts them.
    unit.service.agent_came_out("composer", AgentOutcome::Made);
    let events = unit.events();
    assert_eq!(started(&unit, 1), [PANEL_DESIGNER]);
    assert!(states(&events).contains(&(Panels, StepState::Running)));
    assert_eq!(paused(&events), 0);
}
