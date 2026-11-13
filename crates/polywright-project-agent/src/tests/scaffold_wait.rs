//! A scaffolded project's jobs wait for its scaffold, whole (issue #326):
//! a scaffold that failed, was stopped or could not land derives nothing
//! and pauses setting up, for its starting setup, until the user
//! continues it; one whose landing (or undo) is still being settled is
//! looked at again once it is, with no gesture, and a whole landing
//! starts the live view client the proposal asked for; and each reads
//! back after a reopen the same way.

use polywright_backend::tools::PROPOSE_PROJECT;
use polywright_core::TaskId;
use polywright_core::conversation::CreatorMode;
use polywright_core::creation::{CreationRecord, SCAFFOLD_TASK};
use polywright_core::landing::{Conflict, FileChange, Lander, Landing};
use polywright_core::store::StateStore;
use polywright_core::task::{
    ConflictChoice, OpenConflict, TaskDisposition, TaskLanding, TaskRecord, TaskStatus,
};
use polywright_core::worker::{CreationProgress, CreationStep, SetupPause, StepState};
use polywright_core::{Command, Event};
use serde_json::json;

use super::creator::{accept_proposal, creator_rig, project_agent_opened, start_creator};
use super::designer::{finish, with_designer};
use super::jobs_first::{latest, reached, started};
use super::resume::{agent, reopen, resumable, task};
use super::support::*;
use crate::creator::SCAFFOLD_FAILED;
use crate::scaffold_wait::{NOT_IN, NOT_IN_LANDABLE, SCAFFOLD_SETTLING};
use crate::setup_flow::PROPOSAL_INPUT;

/// The deriver's specialist id.
const DERIVER: &str = "job-deriver";

/// The live view client's coder's specialist id.
const CODER: &str = "coder";

/// What the proposal asks of the live view, when it asks for one.
const LIVE_VIEW: &str = "the app, run as [\"npm\", \"start\"], in JavaScript";

/// A new project set up through its jobs, with a starting setup (and a
/// live view when `live_view`), accepted and its scaffolder started: the
/// harness and the scaffolder's task.
fn scaffolding_with(live_view: bool) -> (Harness, TaskId) {
    let mut proposal = super::jobs_first::game("balanced");
    proposal["starting_setup"] = json!("A package.json whose `npm start` serves the app.");
    if live_view {
        proposal["live_view"] = json!(LIVE_VIEW);
    }
    let mut rig = with_designer(creator_rig(vec![
        calls(vec![call("p", PROPOSE_PROJECT, proposal)]),
        reply("Hello."),
    ]));
    let designer = rig.catalog.specialists.pop().unwrap();
    let mut catalog = jobs_catalog();
    catalog.specialists = rig.catalog.specialists.clone();
    rig.catalog = catalog;
    rig.catalog.specialists.push(designer);
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A small web app");
    accept_proposal(&mut h, &creator);
    let scaffold = h.task_started();
    assert_eq!(started(&h, &scaffold).specialist, "scaffolder");
    (h, scaffold)
}

/// [`scaffolding_with`], no live view asked for.
fn scaffolding() -> (Harness, TaskId) {
    scaffolding_with(false)
}

/// How many tasks of `specialist` have started.
fn count(h: &Harness, specialist: &str) -> usize {
    let started = h.rig.backend.started();
    started
        .iter()
        .filter(|r| r.specialist == specialist)
        .count()
}

/// How many job derivers have started.
fn derivers(h: &Harness) -> usize {
    count(h, DERIVER)
}

/// Wait until the Jobs step says `words`, pending.
fn jobs_say(h: &mut Harness, words: &str) {
    h.until("the Jobs step to say why it waits", &|seen| {
        latest(seen, CreationStep::Jobs).is_some_and(|progress| {
            progress.state == StepState::Pending && progress.detail.as_deref() == Some(words)
        })
    });
}

/// Wait until the Jobs step no longer says it waits for the scaffold.
fn jobs_say_nothing_more(h: &mut Harness) {
    h.until("the Jobs step to stop waiting", &|seen| {
        latest(seen, CreationStep::Jobs).is_some_and(|progress| {
            progress.state == StepState::Pending && progress.detail.is_none()
        })
    });
}

/// Every pause said so far, with why.
fn pauses(h: &mut Harness) -> Vec<SetupPause> {
    let all = h.all();
    let said = all.iter().filter_map(|e| match e {
        Event::CreationPaused(why) => Some(*why),
        _ => None,
    });
    said.collect()
}

/// Wait until `count` pauses have been said.
fn paused_times(h: &mut Harness, count: usize) {
    h.until("setting up to pause", &|seen| {
        let said = seen
            .iter()
            .filter(|e| matches!(e, Event::CreationPaused(_)));
        said.count() >= count
    });
}

/// Wait for a task of `specialist` to start, and return its request.
fn started_of(h: &mut Harness, specialist: &str) -> polywright_backend::TaskRequest {
    let backend = h.rig.backend.clone();
    let find = || {
        let started = backend.started();
        started.into_iter().find(|r| r.specialist == specialist)
    };
    polywright_testkit::wait_until("the task to start", &mut || find().is_some());
    find().unwrap()
}

/// Wait for the deriver to start, and return its request.
fn deriver_started(h: &mut Harness) -> polywright_backend::TaskRequest {
    started_of(h, DERIVER)
}

/// Whether `request` was handed the accepted proposal.
fn has_proposal(request: &polywright_backend::TaskRequest) -> bool {
    let inputs = &request.context;
    inputs.iter().any(|(name, _)| name == PROPOSAL_INPUT)
}

/// The Scaffold step as last said.
fn scaffold_step(h: &mut Harness) -> CreationProgress {
    latest(&h.all(), CreationStep::Scaffold).unwrap()
}

/// A conflict in `path`.
fn conflict(path: &str) -> Conflict {
    Conflict {
        path: path.to_string(),
        base: Some("base\n".to_string()),
        ours: Some("ours\n".to_string()),
        theirs: Some("theirs\n".to_string()),
        marked: Some("<<<<<<< ours\nours\n=======\ntheirs\n>>>>>>> theirs\n".to_string()),
        binary: false,
    }
}

/// The user settles `path` of `task`, taking the task's version.
fn settle(h: &Harness, task: &TaskId, path: &str) {
    h.send(Command::ResolveConflict {
        task: task.clone(),
        path: path.to_string(),
        choice: ConflictChoice::UseTheirs,
    });
}

/// A scaffolder that failed.
fn gave_up() -> TaskStatus {
    TaskStatus::Failed {
        message: "no".to_string(),
    }
}

#[test]
fn a_failed_scaffold_derives_nothing_and_its_steps_say_why() {
    let (mut h, scaffold) = scaffolding();
    finish(&h, &scaffold, gave_up(), "Gave up.");
    project_agent_opened(&mut h);
    // Its copy was kept, so the Jobs step speaks of landing it.
    jobs_say(&mut h, NOT_IN_LANDABLE);
    assert_eq!(
        scaffold_step(&mut h).state,
        StepState::Failed(SCAFFOLD_FAILED.to_string())
    );
    // Setting up pauses there, for its starting setup, so Continue
    // setting up is offered in this session too.
    paused_times(&mut h, 1);
    assert_eq!(pauses(&mut h), [SetupPause::StartingSetup]);
    // Load and refresh start nothing.
    h.send(Command::LoadWorkspace);
    h.sync();
    assert_eq!(derivers(&h), 0, "no jobs from the proposal alone");
    h.stop();
}

#[test]
fn a_stopped_scaffold_derives_nothing_and_offers_nothing_to_land() {
    let (mut h, scaffold) = scaffolding();
    finish(&h, &scaffold, TaskStatus::Cancelled, "Stopped.");
    project_agent_opened(&mut h);
    // A stopped task's copy is thrown away: nothing to land.
    jobs_say(&mut h, NOT_IN);
    h.sync();
    assert_eq!(derivers(&h), 0);
    h.stop();
}

#[test]
fn a_scaffold_that_could_not_land_derives_nothing() {
    let (mut h, scaffold) = scaffolding();
    h.rig.lander.fail("land");
    finish(&h, &scaffold, TaskStatus::Succeeded, "Set up.");
    project_agent_opened(&mut h);
    jobs_say(&mut h, NOT_IN_LANDABLE);
    h.sync();
    assert_eq!(derivers(&h), 0);
    h.stop();
}

#[test]
fn continuing_after_a_failed_scaffold_derives_once_from_the_project_as_it_is() {
    let (mut h, scaffold) = scaffolding();
    finish(&h, &scaffold, gave_up(), "Gave up.");
    project_agent_opened(&mut h);
    jobs_say(&mut h, NOT_IN_LANDABLE);
    h.send(Command::ContinueSetup);
    let request = deriver_started(&mut h);
    // The starting setup isn't in the project: its lines aren't evidence.
    assert!(!has_proposal(&request), "{:?}", request.context);
    h.sync();
    assert_eq!(derivers(&h), 1, "worked out once");
    assert_eq!(pauses(&mut h).len(), 1, "paused once");
    h.stop();
}

#[test]
fn landing_a_scaffold_that_could_not_land_waits_for_continue_then_derives_with_the_proposal() {
    let (mut h, scaffold) = scaffolding();
    h.rig.lander.fail("land");
    finish(&h, &scaffold, TaskStatus::Succeeded, "Set up.");
    project_agent_opened(&mut h);
    jobs_say(&mut h, NOT_IN_LANDABLE);
    // The user lands its kept copy: it is in whole, and its step says so.
    h.rig.lander.clear("land");
    h.send(Command::LandTask(scaffold));
    reached(&mut h, CreationStep::Scaffold, StepState::Done);
    jobs_say_nothing_more(&mut h);
    // Still paused: only Continue starts a step.
    h.sync();
    assert_eq!(derivers(&h), 0);
    h.send(Command::ContinueSetup);
    let request = deriver_started(&mut h);
    assert!(has_proposal(&request), "{:?}", request.context);
    h.stop();
}

#[test]
fn a_failed_scaffold_s_landed_copy_derives_without_the_proposal_and_is_not_said_done() {
    let (mut h, scaffold) = scaffolding();
    finish(&h, &scaffold, gave_up(), "Gave up.");
    project_agent_opened(&mut h);
    jobs_say(&mut h, NOT_IN_LANDABLE);
    // The user lands what the failed scaffolder left: it is in the
    // project as it was, and holds nothing.
    h.send(Command::LandTask(scaffold.clone()));
    jobs_say_nothing_more(&mut h);
    assert_eq!(
        scaffold_step(&mut h).state,
        StepState::Failed(SCAFFOLD_FAILED.to_string()),
        "a task that failed is never said to be done"
    );
    h.sync();
    assert_eq!(derivers(&h), 0, "still paused");
    h.send(Command::ContinueSetup);
    let request = deriver_started(&mut h);
    assert!(!has_proposal(&request), "{:?}", request.context);
    h.stop();
}

#[test]
fn a_scaffold_with_a_conflict_derives_once_it_is_settled_with_no_gesture() {
    let (mut h, scaffold) = scaffolding();
    h.rig.lander.script_land(Landing {
        landed: vec!["README.md".to_string()],
        conflicts: vec![conflict("package.json")],
        ..Landing::default()
    });
    finish(&h, &scaffold, TaskStatus::Succeeded, "Set up.");
    project_agent_opened(&mut h);
    jobs_say(&mut h, SCAFFOLD_SETTLING);
    // Not a pause: it carries on by itself; a continue starts nothing.
    h.send(Command::ContinueSetup);
    h.sync();
    assert!(pauses(&mut h).is_empty());
    assert_eq!(derivers(&h), 0, "nothing before the rest is in");
    settle(&h, &scaffold, "package.json");
    let request = deriver_started(&mut h);
    assert!(has_proposal(&request));
    let step = scaffold_step(&mut h);
    assert_eq!((step.state, step.detail), (StepState::Done, None));
    h.sync();
    assert_eq!(derivers(&h), 1, "worked out once");
    assert_eq!(count(&h, CODER), 0, "no live view was asked for");
    h.stop();
}

#[test]
fn a_scaffold_settled_late_starts_the_live_view_client_once() {
    let (mut h, scaffold) = scaffolding_with(true);
    h.rig.lander.script_land(Landing {
        landed: vec!["README.md".to_string()],
        conflicts: vec![conflict("package.json")],
        ..Landing::default()
    });
    finish(&h, &scaffold, TaskStatus::Succeeded, "Set up.");
    project_agent_opened(&mut h);
    jobs_say(&mut h, SCAFFOLD_SETTLING);
    h.sync();
    assert_eq!(count(&h, CODER), 0, "not while it is settled");
    settle(&h, &scaffold, "package.json");
    let coder = started_of(&mut h, CODER);
    assert!(
        coder.instructions.contains(LIVE_VIEW),
        "{}",
        coder.instructions
    );
    deriver_started(&mut h);
    h.sync();
    assert_eq!(count(&h, CODER), 1, "once");
    h.stop();
}

#[test]
fn a_whole_scaffold_derives_at_once() {
    let (mut h, scaffold) = scaffolding();
    finish(&h, &scaffold, TaskStatus::Succeeded, "Set up.");
    project_agent_opened(&mut h);
    assert!(has_proposal(&deriver_started(&mut h)));
    assert!(pauses(&mut h).is_empty());
    h.stop();
}

// ── Read back after a reopen ────────────────────────────────────────────

/// A record of a new project set up through its jobs whose scaffold `s`
/// ended as its step says, the interview over, with a live view asked
/// for when `live_view`.
fn scaffolded_record(scaffold: StepState, live_view: bool) -> CreationRecord {
    use CreationStep::*;
    let steps = [
        (SaveConfig, StepState::Done),
        (Scaffold, scaffold),
        (Jobs, StepState::Pending),
        (GapReview, StepState::Pending),
    ];
    let mut record = super::resume::record(CreatorMode::NewProject, &steps);
    record.jobs_first = true;
    record.agent = Some(agent());
    let accepted = format!("{}Todo, a small app.", crate::generate::ACCEPTED_LEAD);
    record.panels_request = Some(accepted);
    record.live_view = live_view.then(|| LIVE_VIEW.to_string());
    record
        .tasks
        .insert(SCAFFOLD_TASK.to_string(), TaskId("s".to_string()));
    record
}

/// `rig`, setting projects up through their jobs.
fn jobs_rig(mut rig: Rig) -> Rig {
    let specialists = rig.catalog.specialists.clone();
    rig.catalog = jobs_catalog();
    rig.catalog.specialists = specialists;
    rig.catalog.specialists.push(super::designer::designer());
    rig
}

/// The scaffold `s`, succeeded, with `package.json` waiting for the user.
fn settling_scaffold() -> TaskRecord {
    let mut scaffold = task("s", "scaffolder", TaskStatus::Succeeded, Some("run-s"));
    scaffold.disposition = TaskDisposition::NeedsYou;
    scaffold.landing = Some(TaskLanding {
        files: vec!["README.md".to_string()],
        conflicts: vec![OpenConflict {
            path: "package.json".to_string(),
            binary: false,
            unresolved: None,
            compare: String::new(),
            theirs: Some("theirs\n".to_string()),
            ours: None,
        }],
        ..TaskLanding::default()
    });
    scaffold
}

#[test]
fn a_failed_scaffold_read_back_derives_nothing_until_continued() {
    let failed = StepState::Failed(SCAFFOLD_FAILED.to_string());
    let record = scaffolded_record(failed, false);
    let scaffold = task("s", "scaffolder", gave_up(), Some("run-s"));
    let mut h = jobs_rig(resumable(&record, &[scaffold], Vec::new())).start();
    reopen(&mut h);
    jobs_say(&mut h, NOT_IN_LANDABLE);
    // Read back, it says so as a read-back pause, which is true then.
    paused_times(&mut h, 1);
    assert_eq!(pauses(&mut h), [SetupPause::ReadBack]);
    h.sync();
    assert_eq!(derivers(&h), 0);
    h.send(Command::ContinueSetup);
    assert!(!has_proposal(&deriver_started(&mut h)));
    h.stop();
}

#[test]
fn a_scaffold_being_settled_read_back_waits_then_pauses_once_settled() {
    let waiting = format!("{}1 of its files ...", crate::creator::SCAFFOLD_WAITING);
    let mut record = scaffolded_record(StepState::Done, false);
    record.progressed(CreationProgress::new(
        CreationStep::Scaffold,
        StepState::Done,
        Some(waiting),
    ));
    let mut h = jobs_rig(resumable(&record, &[settling_scaffold()], Vec::new())).start();
    reopen(&mut h);
    jobs_say(&mut h, SCAFFOLD_SETTLING);
    h.sync();
    assert_eq!(derivers(&h), 0, "nothing while it is settled");
    assert!(pauses(&mut h).is_empty(), "it waits for the landing");
    settle(&h, &TaskId("s".to_string()), "package.json");
    // Read back, the deriver's start is withheld like any other (#250).
    paused_times(&mut h, 1);
    assert_eq!(pauses(&mut h), [SetupPause::ReadBack]);
    assert_eq!(derivers(&h), 0);
    h.send(Command::ContinueSetup);
    assert!(has_proposal(&deriver_started(&mut h)));
    h.stop();
}

#[test]
fn a_scaffold_settled_after_a_reopen_holds_its_live_view_client_until_continued() {
    let mut record = scaffolded_record(StepState::Done, true);
    record.progressed(CreationProgress::new(
        CreationStep::Scaffold,
        StepState::Done,
        Some("being settled".to_string()),
    ));
    let mut h = jobs_rig(resumable(&record, &[settling_scaffold()], Vec::new())).start();
    reopen(&mut h);
    jobs_say(&mut h, SCAFFOLD_SETTLING);
    settle(&h, &TaskId("s".to_string()), "package.json");
    reached(&mut h, CreationStep::LiveView, StepState::Pending);
    paused_times(&mut h, 1);
    h.sync();
    assert_eq!(count(&h, CODER), 0, "held");
    assert_eq!(derivers(&h), 0, "withheld");
    h.send(Command::ContinueSetup);
    started_of(&mut h, CODER);
    deriver_started(&mut h);
    h.sync();
    assert_eq!(count(&h, CODER), 1, "once");
    h.stop();
}

#[test]
fn an_undo_of_the_scaffold_that_needed_settling_pauses_for_the_starting_setup() {
    let record = scaffolded_record(StepState::Done, false);
    let mut scaffold = task("s", "scaffolder", TaskStatus::Succeeded, Some("run-s"));
    scaffold.disposition = TaskDisposition::Landed;
    scaffold.landing = Some(TaskLanding {
        files: vec!["README.md".to_string()],
        ..TaskLanding::default()
    });
    let rig = jobs_rig(resumable(&record, &[scaffold], Vec::new()));
    // The lander has it landed, so it can be undone.
    let id = TaskId("s".to_string());
    rig.lander
        .set_changes(&id, vec![FileChange::Added("README.md".to_string())]);
    let workspace = rig.lander.open(&id).unwrap();
    rig.lander.land(&workspace, None).unwrap();
    let mut h = rig.start();
    reopen(&mut h);
    // Its jobs had not started: withheld as read back.
    paused_times(&mut h, 1);
    // The user undoes the scaffold, which meets a conflict, then
    // continues: the jobs wait for the undo to be settled.
    h.rig.lander.script_undo(Landing {
        conflicts: vec![conflict("README.md")],
        ..Landing::default()
    });
    h.send(Command::UndoTask(id.clone()));
    let store = h.rig.store.clone();
    polywright_testkit::wait_until("the undo to wait to be settled", &mut || {
        let records = store.inner.load_tasks().unwrap();
        let now = records.into_iter().find(|record| record.id == id);
        now.is_some_and(|record| {
            let open = matches!(
                record.disposition,
                TaskDisposition::Resolving | TaskDisposition::NeedsYou
            );
            open && record.landing.is_some_and(|landing| landing.undoing)
        })
    });
    h.send(Command::ContinueSetup);
    jobs_say(&mut h, SCAFFOLD_SETTLING);
    // Settled, the scaffold is out of the project: setting up pauses for
    // it, and its step is not said to be done again.
    settle(&h, &id, "README.md");
    jobs_say(&mut h, NOT_IN);
    paused_times(&mut h, 2);
    assert_eq!(
        pauses(&mut h),
        [SetupPause::ReadBack, SetupPause::StartingSetup]
    );
    assert_eq!(derivers(&h), 0);
    h.send(Command::ContinueSetup);
    assert!(!has_proposal(&deriver_started(&mut h)));
    h.stop();
}
