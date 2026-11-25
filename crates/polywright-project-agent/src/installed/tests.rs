//! Tests for how a task's agent is told to call the project's programs.

#![cfg(unix)]

use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_core::manifest::ProjectManifest;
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

#[test]
fn a_project_that_names_no_program_adds_nothing_to_the_project_input() {
    let rig = Rig::new(Vec::new()).manifest(ProjectManifest::named("demo"));
    let unit = rig.unit();
    assert_eq!(unit.service.programs_words(), "");
}

#[test]
fn a_program_on_path_is_called_by_name_and_one_nothing_installs_is_said_only_when_a_command_runs_it()
 {
    let manifest = ProjectManifest {
        tools: vec!["yak".into()],
        ..ProjectManifest::named("demo")
    };
    let rig = Rig::new(Vec::new()).manifest(manifest);
    let unit = rig.unit();
    unit.service.state().project_map = Some(polywright_core::project_map::ProjectMap {
        workflows: vec![
            polywright_core::project_map::WorkflowCommand {
                stage: "test".into(),
                command: "make test".into(),
                source: "README.md:3".into(),
            },
            polywright_core::project_map::WorkflowCommand {
                stage: "run".into(),
                command: "moose run".into(),
                source: "README.md:4".into(),
            },
        ],
        ..Default::default()
    });
    // A program on PATH is called by its name.
    program(&unit.rig.surroundings().path[0].join("make"));
    assert_eq!(
        unit.service.programs_words(),
        format!(
            "{}\n- make: make\n- moose: not installed here",
            crate::installed::PROGRAMS_LEAD
        )
    );
}

#[test]
fn a_command_item_s_program_is_named_and_one_given_by_its_path_is_not() {
    use polywright_context::{Actor, Envelope, Mutation, Origin};
    let rig = Rig::new(Vec::new()).manifest(ProjectManifest::named("demo"));
    let unit = rig.unit();
    let commands = [
        ("play", serde_json::json!(["godot", "--path", "."])),
        ("game", serde_json::json!(["./build/game"])),
    ];
    for (id, argv) in commands {
        let fields = serde_json::json!({"title": id, "argv": argv});
        let create = Mutation::CreateItem {
            kind: polywright_core::kind::COMMAND.to_owned(),
            id: Some(id.to_owned()),
            fields: fields.as_object().cloned().unwrap(),
        };
        unit.service
            .model()
            .apply(Envelope::new(create, Actor::User, Origin::System))
            .unwrap();
    }
    assert_eq!(unit.service.named_programs(), [("godot".to_owned(), true)]);
}

#[test]
fn a_kept_job_s_command_names_its_program_once() {
    use polywright_core::store::StateStore;
    // The manifest names it too: it is named once, as run.
    let mut manifest = ProjectManifest::named("demo");
    manifest.tools = vec!["Cargo".to_string()];
    let rig = Rig::new(Vec::new()).manifest(manifest);
    let jobs = polywright_core::jobs::Jobs {
        jobs: vec![polywright_core::jobs::Job {
            id: "test".to_string(),
            title: "Run the tests".to_string(),
            what: String::new(),
            frequency: polywright_core::jobs::Frequency::Daily,
            need: polywright_core::jobs::Need::Panel,
            kinds: Vec::new(),
            files: Vec::new(),
            agents: Vec::new(),
            commands: vec!["cargo test".to_string()],
            no_command: String::new(),
        }],
        ..polywright_core::jobs::Jobs::default()
    };
    rig.store.inner.save_jobs(&jobs).unwrap();
    let unit = rig.unit();
    assert_eq!(unit.service.named_programs(), [("cargo".to_owned(), true)]);
}
