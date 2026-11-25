//! A setup read back as its project opens starts no step on its own: it
//! follows the runs it had and takes their ends, and where a step that had
//! not started would start it pauses, once, until the user continues
//! (issue #250). One that comes to no such step is never paused.

use polywright_backend::TaskEvent;
use polywright_core::conversation::CreatorMode;
use polywright_core::creation::{CreationRecord, LIVE_VIEW_TASK, SCAFFOLD_TASK};
use polywright_core::store::StateStore;
use polywright_core::task::TaskStatus;
use polywright_core::worker::{CreationProgress, CreationStep, StepState};
use polywright_core::{Command, Event, TaskId};

use super::resume::{agent, handed_over, record, resumable, task};
use super::support::*;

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

#[test]
fn a_setup_begun_after_one_was_read_back_is_not_paused() {
    use CreationStep::*;
    let read_back = handed_over(None, true);
    let unit = resumable(&read_back, &[], Vec::new()).unit();
    // Its kinds' own panels had not been made: withheld.
    let events = open(&unit);
    assert_eq!(paused(&events), 1);
    assert!(!states(&events).iter().any(|(step, _)| *step == Panels));
    assert!(unit.service.withhold());
    // The user sets a project up anew in the same session: its steps
    // are theirs to start, and the pause read back is not its own.
    unit.service.begin_record(handed_over(None, true));
    assert!(!unit.service.withhold());
    unit.service.own_panels(&agent());
    let events = unit.events();
    assert!(states(&events).contains(&(Panels, StepState::Done)));
    assert_eq!(paused(&events), 0);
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
    // and its kinds' own panels are both withheld, which is said once.
    let events = scaffolded(&unit);
    assert_eq!(paused(&events), 1);
    assert!(unit.rig.lander.calls().contains(&"land s".to_string()));
    assert!(states(&events).contains(&(Scaffold, StepState::Done)));
    assert!(states(&events).contains(&(LiveView, StepState::Pending)));
    assert_eq!(live(&unit), 0, "no coder");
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

    // Continued, its coder starts, each kind gets its own panel (it has
    // none), and setting up is over.
    let events = continued(&unit);
    let coder = unit.rig.backend.wait_started(1).remove(0);
    assert_eq!(coder.title, "Add the live view client");
    assert!(states(&events).contains(&(LiveView, StepState::Running)));
    assert!(states(&events).contains(&(Panels, StepState::Done)));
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
    assert!(states(&events).contains(&(Panels, StepState::Done)));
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
fn a_project_that_is_not_being_set_up_has_nothing_to_continue() {
    let unit = Rig::new(Vec::new()).unit();
    assert!(!resumed(&open(&unit)));
    assert!(continued(&unit).is_empty());
}

#[test]
fn continuing_while_the_scaffold_s_files_are_settled_starts_its_live_view_and_ends_nothing() {
    use CreationStep::*;
    let mut record = handed_over(None, true);
    record.live_view = Some(WANTED.to_string());
    progressed(&mut record, LiveView, StepState::Pending);
    record
        .tasks
        .insert(SCAFFOLD_TASK.to_string(), TaskId("s".to_string()));
    let mut settling = task("s", "scaffolder", TaskStatus::Succeeded, Some("run-s"));
    settling.disposition = polywright_core::task::TaskDisposition::NeedsYou;
    let unit = resumable(&record, &[settling], Vec::new()).unit();
    // Its panels wait for the scaffold's files: nothing is withheld yet.
    let events = open(&unit);
    assert_eq!(paused(&events), 0);
    assert!(!over(&events));
    // Continued, its held coder starts; its panels still wait, so setting
    // up is not over.
    let events = continued(&unit);
    assert_eq!(started(&unit, 1), ["coder"]);
    assert!(!over(&events), "{events:?}");
    assert!(!saved(&unit).finished);
}
