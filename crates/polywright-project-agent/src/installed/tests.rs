//! Tests for how a task's agent is told to call the project's programs.

#![cfg(unix)]

use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_core::manifest::ProjectManifest;
use polywright_core::project_map::{ProjectMap, WorkflowCommand};
use polywright_core::setup::BackendStatus;

use crate::tests::support::*;

/// Write a runnable program at `path`, which prints `ran` and its
/// arguments.
fn program(path: &std::path::Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, "#!/bin/sh\necho ran \"$@\"\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// A project whose manifest names `zebra` (a made-up engine, installed
/// only as an app bundle) and a language, on a machine with `make` on PATH.
fn rig() -> Rig {
    let rig = Rig::with(
        vec![
            calls(vec![call("d", DISPATCH_SPECIALIST, dispatch_args("coder"))]),
            reply("Started it."),
        ],
        Vec::new(),
        BackendStatus::Ready {
            version: "lev 1.0".to_string(),
        },
    )
    .manifest(ProjectManifest {
        // A tool listed blank names no program.
        tools: vec![
            "Zebra 4".into(),
            "ZebraScript".into(),
            "C++ 20".into(),
            " ".into(),
        ],
        ..ProjectManifest::named("demo")
    });
    let surroundings = rig.surroundings();
    program(&surroundings.apps[0].join("Zebra.app/Contents/MacOS/Zebra"));
    program(&surroundings.path[0].join("make"));
    rig
}

#[test]
fn every_task_is_told_how_a_shell_here_calls_the_projects_programs() {
    let mut h = rig().start();
    let conversation = h.open();
    h.say(&conversation, "Do it");
    h.task_started();
    // The task is said to start before its run is sent: wait for the run.
    let started = h.rig.backend.wait_started(1);
    let project = &started[0]
        .context
        .iter()
        .find(|(name, _)| name == "project")
        .unwrap()
        .1;
    let apps = &h.rig.surroundings().apps[0];
    let zebra = apps.join("Zebra.app/Contents/MacOS/Zebra");
    let word = polywright_core::programs::shell_quote(&zebra.display().to_string());
    // The engine its manifest names, though the map the open project
    // scanned runs nothing.
    let words = project
        .split_once(crate::installed::PROGRAMS_LEAD)
        .unwrap()
        .1;
    assert_eq!(words, format!("\n- zebra: {word} (not on PATH)"));
    // The engine runs from an agent's shell whose PATH lacks it, called as
    // the task says, just as the panel runner runs it.
    let ran = std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg(format!("{word} --headless --import"))
        .env("PATH", "/usr/bin:/bin")
        .output()
        .unwrap();
    assert!(ran.status.success(), "{ran:?}");
    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        "ran --headless --import\n"
    );
}

/// A map that runs `zebra`, `make` (on PATH) and `moose` (installed
/// nowhere).
fn map() -> ProjectMap {
    let step = |stage: &str, command: &str| WorkflowCommand {
        stage: stage.into(),
        command: command.into(),
        source: "README.md:3".into(),
    };
    ProjectMap {
        workflows: vec![
            step("build", "zebra --headless --import"),
            step("test", "make test"),
            step("run", "moose run"),
            step("lint", "./lint.sh"),
        ],
        ..ProjectMap::default()
    }
}

#[test]
fn a_command_a_task_runs_calls_its_program_by_its_path_when_off_path() {
    let rig = rig();
    let unit = rig.unit();
    unit.service.keep_project_map(map());
    let apps = &unit.rig.surroundings().apps[0];
    let zebra = apps.join("Zebra.app/Contents/MacOS/Zebra");
    let word = polywright_core::programs::shell_quote(&zebra.display().to_string());
    assert_eq!(
        unit.service.callable("zebra --headless --quit-after 60"),
        format!("{word} --headless --quit-after 60")
    );
    assert_eq!(unit.service.callable("make test"), "make test");
    // Each program the project names: the map's, then the manifest's, the
    // ones a command runs said to be missing when they are.
    let words = unit.service.programs_words();
    let words = words.split_once(crate::installed::PROGRAMS_LEAD).unwrap().1;
    assert_eq!(
        words,
        format!("\n- zebra: {word} (not on PATH)\n- make: make\n- moose: not installed here")
    );
}

#[test]
fn a_project_that_names_no_program_adds_nothing_to_the_project_input() {
    let rig = Rig::new(Vec::new()).manifest(ProjectManifest::named("demo"));
    let unit = rig.unit();
    assert_eq!(unit.service.programs_words(), "");
}
