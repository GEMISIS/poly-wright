//! A project with a scaffold gets a button for each line that builds, runs
//! or tests it, end to end with the fake backend (issue #308): its jobs are
//! worked out once the scaffold is in, from the files it wrote and the
//! starting setup the user accepted; command items are made of their
//! lines before the panels are planned; the panel's buttons run them; a
//! job no line is named for says why, and no panel is asked for it; and
//! the Project Agent is told which panel each button is on.

use polywright_backend::tools::PROPOSE_PROJECT;
use polywright_core::conversation::{CreatorMode, MessageContent};
use polywright_core::kind::COMMAND;
use polywright_core::panel::{self, PanelStorage};
use polywright_core::store::ItemStore;
use polywright_core::task::TaskStatus;
use polywright_core::worker::{CreationStep, StepState};
use polywright_testkit::wait_until;
use serde_json::{Value, json};

use super::creator::{accept_proposal, creator_rig, finished, project_agent_opened, start_creator};
use super::designer::{finish, running_in, with_designer};
use super::jobs_first::{context, design, designed, existing, reached, started};
use super::support::*;
use crate::panels::PANEL_DESIGNER;

/// The deriver's specialist id.
const DERIVER: &str = "job-deriver";

/// A small web app whose starting setup names how it is run and tested.
fn app() -> Value {
    let mut proposal = super::jobs_first::game("balanced");
    proposal["starting_setup"] =
        json!("A package.json whose `npm start` serves the app and `npm test` runs its tests.");
    proposal
}

/// The jobs the deriver hands back once the scaffold is in: a run and a
/// test line from its files, and a job no file names a line for.
fn jobs() -> String {
    json!({
        "jobs": [
            {"id": "run-app", "title": "Run", "frequency": "constant", "need": "panel",
             "commands": ["npm start"]},
            {"id": "test-app", "title": "Test", "frequency": "daily", "need": "panel",
             "commands": ["npm test"]},
            {"id": "deploy", "title": "Deploy", "frequency": "weekly", "need": "panel",
             "no_command": "no project file names a deploy line"}
        ],
        "notes": "Deploy has no command yet."
    })
    .to_string()
}

/// A panel whose header button runs the tests and whose card runs the app.
const APP_PANEL: &str = "panel_id: app
title: App
layout: main
header:
  - controllers: [{ pack: ctl.run, command: command/test, label: Run tests }]
components:
  - slot: main
    component: view.command
    bind: { item: command/run }
    controllers: [ctl.run]
";

#[test]
fn a_scaffolded_project_s_jobs_are_worked_out_after_the_scaffold_and_its_buttons_run_its_lines() {
    let steps = vec![
        calls(vec![call("p", PROPOSE_PROJECT, app())]),
        reply("Press Run in App."),
    ];
    let mut rig = creator_rig(steps).with_lander();
    rig.catalog = jobs_catalog();
    let mut h = with_designer(rig).start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A small web app");
    accept_proposal(&mut h, &creator);
    // Only the scaffolder starts: the jobs wait for the files it writes.
    let scaffold = h.task_started();
    let request = started(&h, &scaffold);
    assert_eq!(request.specialist, "scaffolder");
    h.sync();
    assert!(
        h.rig
            .backend
            .started()
            .iter()
            .all(|request| request.specialist != DERIVER),
        "no jobs are worked out on an empty tree"
    );
    std::fs::write(
        request.workdir.join("package.json"),
        r#"{"scripts": {"start": "serve .", "test": "node --test"}}"#,
    )
    .unwrap();
    std::fs::write(
        request.workdir.join("README.md"),
        "Run it with `npm start`; test it with `npm test`.\n",
    )
    .unwrap();
    finish(&h, &scaffold, TaskStatus::Succeeded, "Set up.");
    let (home, _) = project_agent_opened(&mut h);
    // Then the jobs, on the project as the scaffold left it, with the
    // starting setup the user accepted.
    let deriver = h.task_started();
    let request = started(&h, &deriver);
    assert_eq!(request.specialist, DERIVER);
    assert!(
        request.workdir.join("README.md").is_file(),
        "the deriver reads the scaffold"
    );
    let proposal = context(&request, crate::setup_flow::PROPOSAL_INPUT);
    assert!(
        proposal.starts_with(crate::generate::ACCEPTED_LEAD),
        "{proposal}"
    );
    assert!(
        proposal.contains("Starting setup: A package.json whose `npm start` serves the app"),
        "{proposal}"
    );
    assert!(!proposal.contains(crate::generate::STARTING_REQUEST));
    finish(&h, &deriver, TaskStatus::Succeeded, &jobs());
    let jobs_step = reached(&mut h, CreationStep::Jobs, StepState::Done);
    assert_eq!(jobs_step.detail.as_deref(), Some("3 jobs, 2 need panels"));
    // The command items are made before the designer starts, and it is
    // told them, and that the deploy job has no command.
    let designer = h.task_started();
    let request = started(&h, &designer);
    assert_eq!(request.specialist, PANEL_DESIGNER);
    let mut commands: Vec<String> = h
        .rig
        .store
        .inner
        .load_all_items()
        .unwrap()
        .into_iter()
        .filter(|item| item.kind.as_str() == COMMAND)
        .map(|item| item.key().to_string())
        .collect();
    commands.sort();
    assert_eq!(commands, ["command/run", "command/test"]);
    let workflow = context(&request, "workflow");
    for line in [
        "- command/run (Run): `npm start` [run], on no panel yet",
        "- command/test (Run tests): `npm test` [check], on no panel yet",
    ] {
        assert!(workflow.contains(line), "{line:?} in {workflow}");
    }
    let jobs = context(&request, "jobs");
    assert!(
        jobs.contains(
            "No command yet: no project file names a deploy line, so no panel or Run button is \
             planned for it."
        ),
        "{jobs}"
    );
    // Its panel's buttons run them; the review finds them covered, says
    // why deploy has none, and sends nothing back.
    running_in(&h, &designer, "run_design", "plan");
    super::designer::write_spec(&request, "app", APP_PANEL);
    let answer = designed(&[("app", &["run-app", "test-app"])]);
    finish(&h, &designer, TaskStatus::Succeeded, &answer);
    let root = h.rig.project.root.clone();
    let path = panel::panel_path(&root, PanelStorage::Committed, "app");
    wait_until("the panel to land", &mut || path.exists());
    reached(&mut h, CreationStep::GapReview, StepState::Done);
    let notice = h.message("the gaps", &|content| {
        matches!(content, MessageContent::Notice { text, .. } if text.contains("No button runs"))
    });
    let MessageContent::Notice { text, .. } = notice.content else {
        unreachable!()
    };
    assert!(
        text.contains(
            "No button runs these yet. Once the project names the line, ask the Project Agent \
             for its button:\n- The job deploy has no command yet: no project file names a \
             deploy line."
        ),
        "{text}"
    );
    assert!(!text.contains("command/run"), "{text}");
    assert!(!text.contains("command/test"), "{text}");
    assert!(!text.contains("The job deploy needs a panel"), "{text}");
    assert_eq!(finished(&mut h), home);
    let derivers = h
        .rig
        .backend
        .started()
        .iter()
        .filter(|request| request.specialist == DERIVER)
        .count();
    assert_eq!(derivers, 1, "the jobs are worked out once");
    // Asked to run it, the Project Agent is told which button does, and
    // on which panel.
    h.say(&home, "Run the app");
    h.turn_finished();
    let asked = h.rig.reasoner.requests();
    let commands = block(asked.last().unwrap(), crate::context_regions::COMMANDS);
    for line in [
        "- command/run (Run): `npm start` [run], its button is on App (app)",
        "- command/test (Run tests): `npm test` [check], its button is on App (app)",
    ] {
        assert!(commands.contains(line), "{line:?} in {commands}");
    }
    h.stop();
}

#[test]
fn a_project_adopted_in_place_works_its_jobs_out_once_as_the_interview_ends() {
    // Nothing to scaffold: the jobs start as the Project Agent's
    // conversation opens, before any panel, and only once.
    let (mut h, home, deriver) = existing();
    let request = started(&h, &deriver);
    assert_eq!(request.specialist, DERIVER);
    let started_then: Vec<String> = h
        .rig
        .backend
        .started()
        .into_iter()
        .map(|request| request.specialist)
        .collect();
    assert_eq!(started_then, [DERIVER], "the jobs come first");
    finish(
        &h,
        &deriver,
        TaskStatus::Succeeded,
        &super::jobs_first::jobs(),
    );
    let designer = h.task_started();
    design(
        &mut h,
        &designer,
        &[("enemies", Some("enemy"))],
        &designed(&[("enemies", &["tune-enemy"])]),
    );
    reached(&mut h, CreationStep::GapReview, StepState::Done);
    assert_eq!(finished(&mut h), home);
    let derivers = h
        .rig
        .backend
        .started()
        .iter()
        .filter(|request| request.specialist == DERIVER)
        .count();
    assert_eq!(derivers, 1);
    h.stop();
}
