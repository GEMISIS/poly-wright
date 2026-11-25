//! A scaffold whose landing is settled late holds setting up open, then
//! starts the live view client the proposal asked for, once, with no
//! gesture; read back after a reopen, its start is withheld until the
//! user continues.

use polywright_backend::tools::PROPOSE_PROJECT;
use polywright_core::TaskId;
use polywright_core::conversation::CreatorMode;
use polywright_core::creation::{CreationRecord, SCAFFOLD_TASK};
use polywright_core::landing::{Conflict, Landing};
use polywright_core::task::{
    ConflictChoice, OpenConflict, TaskDisposition, TaskLanding, TaskRecord, TaskStatus,
};
use polywright_core::worker::{CreationProgress, CreationStep, StepState};
use polywright_core::{Command, Event};
use serde_json::json;

use super::creator::{accept_proposal, creator_rig, finished, project_agent_opened, start_creator};
use super::following::finish;
use super::resume::{agent, reopen, resumable, task};
use super::setup_kit::{latest, reached, started};
use super::support::*;
use crate::scaffold_wait::SCAFFOLD_SETTLING;

/// The live view client's coder's specialist id.
const CODER: &str = "coder";

/// What the proposal asks of the live view.
const LIVE_VIEW: &str = "the app, run as [\"npm\", \"start\"], in JavaScript";

/// A new project with a starting setup and a live view, and no agents,
/// accepted and its scaffolder started: the harness and the scaffolder's
/// task. Nothing but the scaffold holds setting up open.
fn scaffolding() -> (Harness, TaskId) {
    let mut proposal = super::setup_kit::game("balanced");
    proposal["starting_setup"] = json!("A package.json whose `npm start` serves the app.");
    proposal["live_view"] = json!(LIVE_VIEW);
    let rig = creator_rig(vec![
        calls(vec![call("p", PROPOSE_PROJECT, proposal)]),
        reply("Hello."),
    ]);
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A small web app");
    accept_proposal(&mut h, &creator);
    let scaffold = h.task_started();
    assert_eq!(started(&h, &scaffold).specialist, "scaffolder");
    (h, scaffold)
}

/// Whether setting up was said to be over.
fn over(h: &mut Harness) -> bool {
    let all = h.all();
    all.iter()
        .any(|e| matches!(e, Event::CreationFinished { .. }))
}

/// How many tasks of `specialist` have started.
fn count(h: &Harness, specialist: &str) -> usize {
    let started = h.rig.backend.started();
    started
        .iter()
        .filter(|r| r.specialist == specialist)
        .count()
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

#[test]
fn a_scaffold_settled_late_starts_the_live_view_client_once() {
    let (mut h, scaffold) = scaffolding();
    h.rig.lander.script_land(Landing {
        landed: vec!["README.md".to_string()],
        conflicts: vec![conflict("package.json")],
        ..Landing::default()
    });
    finish(&h, &scaffold, TaskStatus::Succeeded, "Set up.");
    project_agent_opened(&mut h);
    // Its panels wait for its files, and say so: setting up is not over.
    let held = reached(&mut h, CreationStep::Panels, StepState::Pending);
    assert_eq!(held.detail.as_deref(), Some(SCAFFOLD_SETTLING));
    h.sync();
    assert_eq!(count(&h, CODER), 0, "not while it is settled");
    assert!(!over(&mut h), "not over while its files are settled");
    settle(&h, &scaffold, "package.json");
    let coder = started_of(&mut h, CODER);
    assert!(
        coder.instructions.contains(LIVE_VIEW),
        "{}",
        coder.instructions
    );
    finished(&mut h);
    let done = latest(&h.all(), CreationStep::Panels).unwrap();
    assert_eq!(done.state, StepState::Done);
    h.sync();
    assert_eq!(count(&h, CODER), 1, "once");
    h.stop();
}

/// A record of a new project whose scaffold `s` is being settled, the
/// interview over, with a live view asked for.
fn settling_record() -> CreationRecord {
    use CreationStep::*;
    let steps = [(SaveConfig, StepState::Done), (Scaffold, StepState::Done)];
    let mut record = super::resume::record(CreatorMode::NewProject, &steps);
    record.agent = Some(agent());
    record.live_view = Some(LIVE_VIEW.to_string());
    record.progressed(CreationProgress::new(
        CreationStep::Scaffold,
        StepState::Done,
        Some("being settled".to_string()),
    ));
    record
        .tasks
        .insert(SCAFFOLD_TASK.to_string(), TaskId("s".to_string()));
    record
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
fn a_scaffold_settled_after_a_reopen_holds_its_live_view_client_until_continued() {
    let record = settling_record();
    let mut h = resumable(&record, &[settling_scaffold()], Vec::new()).start();
    reopen(&mut h);
    settle(&h, &TaskId("s".to_string()), "package.json");
    reached(&mut h, CreationStep::LiveView, StepState::Pending);
    h.until("setting up to pause", &|seen| {
        seen.iter().any(|e| matches!(e, Event::CreationPaused(_)))
    });
    h.sync();
    assert_eq!(count(&h, CODER), 0, "held");
    h.send(Command::ContinueSetup);
    started_of(&mut h, CODER);
    h.sync();
    assert_eq!(count(&h, CODER), 1, "once");
    h.stop();
}
