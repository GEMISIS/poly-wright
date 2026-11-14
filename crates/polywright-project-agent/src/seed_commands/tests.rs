//! Setup's command items: one per job (its lines one press's steps) and
//! one per workflow, never over one there is, and what is refused said
//! once.

use polywright_core::command::CommandCategory;
use polywright_core::jobs::{Job, Jobs};
use polywright_core::project_map::WorkflowCommand;
use polywright_core::store::StateStore;

use super::*;
use crate::tests::support::*;

fn workflow(stage: &str, command: &str) -> WorkflowCommand {
    WorkflowCommand {
        stage: stage.to_owned(),
        command: command.to_owned(),
        source: "README.md:3".to_owned(),
    }
}

fn spec(text: &str) -> CommandSpec {
    workflow::from_text("", text).unwrap()
}

/// `(stage, text)` pairs, owned.
fn pairs(given: &[(&str, &str)]) -> Vec<(String, String)> {
    given
        .iter()
        .map(|(stage, text)| ((*stage).to_owned(), (*text).to_owned()))
        .collect()
}

/// A job titled `title` running `lines`.
fn job(title: &str, lines: &[&str]) -> (String, Vec<String>) {
    let lines = lines.iter().map(|line| (*line).to_owned()).collect();
    (title.to_owned(), lines)
}

/// Every program starts.
fn starts(_: &CommandSpec) -> Option<String> {
    None
}

/// Only the programs whose names start with `z` or hold a `-` (a made-up
/// toolbox) start; any path does.
fn some_start(spec: &CommandSpec) -> Option<String> {
    let program = &spec.argv[0];
    let found = program.starts_with('z') || program.contains(['-', '/']);
    (!found).then(|| format!("{program} isn't installed"))
}

/// The ids and titles `plan` makes.
fn said(plan: &Plan) -> Vec<(&str, &str)> {
    plan.made
        .iter()
        .map(|(id, spec)| (id.as_str(), spec.title.as_str()))
        .collect()
}

#[test]
fn every_place_gives_its_commands_in_order() {
    let map = ProjectMap {
        workflows: vec![workflow("test", "cargo test")],
        ..ProjectMap::default()
    };
    let jobs = [job("Playtest feel", &["godot --path ."])];
    assert_eq!(
        sources(&map, &jobs),
        pairs(&[("test", "cargo test"), ("Playtest feel", "godot --path .")])
    );
    assert!(sources(&ProjectMap::default(), &[]).is_empty());
}

#[test]
fn one_item_per_command_none_for_one_there_is_each_id_new() {
    let jobs = [job("Playtest feel", &["godot --path ."])];
    let workflows = pairs(&[
        ("test", "cargo test"),
        ("test", "cargo  test"),
        ("test", "cargo test --doc"),
        ("build", "cargo build"),
        ("build", "a | b"),
        ("run", "cargo run"),
    ]);
    let existing = vec![
        ("command/build".to_owned(), spec("make")),
        ("command/mine".to_owned(), spec("cargo run")),
    ];
    let plan = planned(&jobs, &workflows, &existing, &starts);
    let refused: Vec<(&str, &str)> = plan
        .refused
        .iter()
        .map(|refused| (refused.text.as_str(), refused.why.as_str()))
        .collect();
    assert_eq!(refused, [("a | b", NEEDS_A_SHELL)]);
    assert_eq!(
        said(&plan),
        [
            ("playtest-feel", "Playtest feel"),
            ("test", "Run tests: cargo test"),
            ("test-2", "Run tests: cargo test --doc"),
            ("build-2", "Build"),
        ]
    );
    assert_eq!(plan.made[0].1.category, CommandCategory::Run);
    assert_eq!(plan.made[1].1.category, CommandCategory::Check);
    assert_eq!(plan.made[3].1.category, CommandCategory::Make);
}

#[test]
fn a_jobs_lines_are_the_steps_of_one_command_named_by_the_job() {
    // Issue #268: one action, one button.
    let jobs = [
        job("Build", &["cmake -S . -B build", "cmake --build build"]),
        job("Run", &["./build/game"]),
    ];
    let workflows = pairs(&[
        ("configure", "cmake -S . -B build"),
        ("build", "cmake --build build"),
    ]);
    let plan = planned(&jobs, &workflows, &[], &starts);
    assert_eq!(said(&plan), [("build", "Build"), ("run", "Run")]);
    let build = &plan.made[0].1;
    assert_eq!(build.argv, ["cmake", "--build", "build"]);
    assert_eq!(build.before, [["cmake", "-S", ".", "-B", "build"]]);
    assert!(plan.refused.is_empty());
    // Seeding again makes nothing: the workflows are its last line and
    // its step.
    let existing: Vec<Known> = plan
        .made
        .iter()
        .map(|(id, spec)| (format!("command/{id}"), spec.clone()))
        .collect();
    let again = planned(&jobs, &workflows, &existing, &starts);
    assert_eq!(again, Plan::default());
    // The gap review finds the job's item by any of its lines.
    for line in ["cmake --build build", "cmake -S .  -B build"] {
        assert_eq!(
            command_for(line, &existing).as_deref(),
            Some("command/build")
        );
    }
}

#[test]
fn a_line_that_joins_commands_is_their_steps_and_a_program_a_build_makes_is_made() {
    // A C++ project's README builds in one line, and the game it runs is
    // not built yet: both were refused, so no button built or ran it.
    let nothing_built = |spec: &CommandSpec| {
        spec.argv[0]
            .contains('/')
            .then(|| "it isn't there yet".to_owned())
    };
    let jobs = [
        job("Build", &["cmake -S . -B build && cmake --build build"]),
        job("Run", &["./build/mage_game"]),
        job("Test", &["ctest --test-dir build"]),
        job(
            "Pack",
            &["cmake --install build && cpack", "./sign.sh && ./zip.sh"],
        ),
    ];
    let plan = planned(&jobs, &[], &[], &nothing_built);
    assert_eq!(plan.refused, []);
    assert_eq!(
        said(&plan),
        [
            ("build", "Build"),
            ("run", "Run"),
            ("test", "Run tests"),
            ("pack", "Pack")
        ]
    );
    let build = &plan.made[0].1;
    assert_eq!(build.argv, ["cmake", "--build", "build"]);
    assert_eq!(build.before, [["cmake", "-S", ".", "-B", "build"]]);
    assert_eq!(plan.made[1].1.argv, ["./build/mage_game"]);
    // Each line's steps, in the order the lines give them.
    let pack = &plan.made[3].1;
    assert_eq!(pack.argv, ["./zip.sh"]);
    assert_eq!(
        pack.before,
        [
            vec!["cmake", "--install", "build"],
            vec!["cpack"],
            vec!["./sign.sh"]
        ]
    );
    // The gap review finds the job's item by its line as the job gave it.
    let existing: Vec<Known> = plan
        .made
        .iter()
        .map(|(id, spec)| (format!("command/{id}"), spec.clone()))
        .collect();
    assert_eq!(
        command_for("cmake -S . -B build && cmake --build build", &existing).as_deref(),
        Some("command/build")
    );
    assert_eq!(
        planned(&jobs, &[], &existing, &nothing_built),
        Plan::default()
    );
}

#[test]
fn a_job_whose_steps_run_elsewhere_keeps_an_item_for_each_line() {
    let jobs = [job(
        "Build",
        &["cd web && npm run build", "cargo build", "z-missing"],
    )];
    let plan = planned(&jobs, &[], &[], &some_start);
    let made: Vec<&Vec<String>> = plan.made.iter().map(|(_, spec)| &spec.argv).collect();
    assert_eq!(made.len(), 3, "{made:?}");
    assert!(plan.made.iter().all(|(_, spec)| spec.before.is_empty()));
    // One of them can't start: it alone is left out, and said.
    let jobs = [job(
        "Build",
        &["cd web && npm run build", "cargo build", "nothere"],
    )];
    let plan = planned(&jobs, &[], &[], &some_start);
    let argv: Vec<&str> = plan.made.iter().map(|(_, s)| s.argv[0].as_str()).collect();
    assert_eq!(argv, ["npm", "cargo"]);
    let refused: Vec<&str> = plan.refused.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(refused, ["nothere"]);
}

#[test]
fn a_step_that_needs_a_shell_or_cant_start_leaves_the_job_unmade_and_says_which() {
    let jobs = [
        job("Build", &["cmake -S . -B build", "make -C build | tee log"]),
        job("Test", &["run", "zctest"]),
        job("Nothing", &[]),
    ];
    let plan = planned(&jobs, &[], &[], &some_start);
    assert!(plan.made.is_empty(), "{:?}", plan.made);
    let refused: Vec<(&str, &str)> = plan
        .refused
        .iter()
        .map(|r| (r.stage.as_str(), r.text.as_str()))
        .collect();
    assert_eq!(
        refused,
        [("Build", "make -C build | tee log"), ("Test", "run")]
    );
}

#[test]
fn a_program_alone_is_refused_only_when_no_run_could_start_it() {
    // `make`, `pytest`, `tox` do their job alone; `run` is no program, and
    // a script of the project is called by its path.
    let workflows = pairs(&[
        ("build", "zmake"),
        ("test", "cd tools && zmake check"),
        ("go", "run"),
        ("pack", "build.sh"),
        ("ship", "./build.sh"),
        ("lint", "nothere --all"),
    ]);
    let plan = planned(&[], &workflows, &[], &some_start);
    let made: Vec<&str> = plan.made.iter().map(|(id, _)| id.as_str()).collect();
    // A command of several words whose program is missing is still made:
    // its card says it isn't installed.
    assert_eq!(made, ["build", "test", "ship", "lint"]);
    let refused: Vec<&Refused> = plan.refused.iter().collect();
    assert_eq!(refused.len(), 2);
    assert_eq!(
        refused[0].why,
        "no program called `run` was found on this computer, and a script of the project \
         is named by its path (`./run`)"
    );
    assert!(
        refused[1].why.contains("(`./build.sh`)"),
        "{}",
        refused[1].why
    );
    let text = refused_text(&plan.refused).unwrap();
    assert!(text.starts_with(REFUSED_LEAD), "{text}");
    assert!(
        text.contains("- `run` (from go): no program called"),
        "{text}"
    );
    let unstaged = Refused {
        stage: " ".to_owned(),
        text: "a | b".to_owned(),
        why: NEEDS_A_SHELL.to_owned(),
    };
    assert_eq!(
        refused_text(&[unstaged]).unwrap(),
        format!("{REFUSED_LEAD}\n- `a | b`: {NEEDS_A_SHELL}.")
    );
    assert_eq!(refused_text(&[]), None);
}

#[test]
fn what_is_refused_is_said_once_and_only_when_no_item_runs_it() {
    let jobs = [job("Run", &["run"])];
    let workflows = pairs(&[("go", "run"), ("x", "a | b"), ("y", "a | b")]);
    let plan = planned(&jobs, &workflows, &[], &some_start);
    let refused: Vec<&str> = plan.refused.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(refused, ["run", "a | b"]);
    // An item there runs it already: nothing to say.
    let existing = vec![("command/run".to_owned(), spec("run"))];
    let plan = planned(&jobs, &workflows[..1], &existing, &some_start);
    assert_eq!(plan, Plan::default());
}

#[test]
fn two_checks_get_titles_that_say_what_each_runs() {
    // Live run 13: two cards both titled "Check", their buttons "Run
    // check" and "Run check 2".
    let workflows = pairs(&[
        ("check", "godot --headless --editor --path . --quit"),
        ("check", "godot --headless --path . --quit-after 180"),
    ]);
    let plan = planned(&[], &workflows, &[], &starts);
    assert_eq!(
        said(&plan),
        [
            ("check", "Check: godot --editor --quit"),
            ("check-2", "Check: godot --quit-after 180")
        ]
    );
    // One alone keeps its stage's title.
    let one = planned(&[], &workflows[..1], &[], &starts);
    assert_eq!(said(&one), [("check", "Check")]);
}

#[test]
fn two_commands_never_share_a_name() {
    let existing = vec![("command/mine".to_owned(), {
        let mut spec = spec("make");
        spec.title = "build".to_owned();
        spec
    })];
    let plan = planned(
        &[job("Build", &["cmake --build build"])],
        &[],
        &existing,
        &starts,
    );
    assert_eq!(said(&plan), [("build", "Build 2")]);
    let mut same = vec![
        ("a".to_owned(), spec("x --a")),
        ("b".to_owned(), spec("x --a")),
    ];
    same[0].1.title = "Go".to_owned();
    same[1].1.title = "Go".to_owned();
    named_once(&mut same, &[]);
    assert_eq!(same[0].1.title, "Go");
    assert_eq!(same[1].1.title, "Go 2");
    let mut third = vec![("c".to_owned(), spec("y"))];
    third[0].1.title = "go".to_owned();
    named_once(&mut third, &same);
    assert_eq!(third[0].1.title, "go 3");
}

#[test]
fn what_the_project_says_prepares_it_runs_before_its_checks_and_runs() {
    let workflows = pairs(&[
        ("Import", "godot --headless --import"),
        ("check", "godot --headless --path . --quit-after 180"),
        ("build", "make all"),
        ("setup", "cd tools && npm ci"),
    ]);
    let jobs = [job(
        "Play",
        &["godot --headless --import", "godot --path ."],
    )];
    let plan = planned(&jobs, &workflows, &[], &starts);
    let import = vec![
        "godot".to_owned(),
        "--headless".to_owned(),
        "--import".to_owned(),
    ];
    let before: Vec<(&str, &Vec<Vec<String>>)> = plan
        .made
        .iter()
        .map(|(id, spec)| (id.as_str(), &spec.before))
        .collect();
    // The job's own step is its import: it runs once. The workflow import
    // is the job's step, so it makes no item of its own; the check gets
    // it first (a step in another folder can't run in its), the build
    // nothing.
    assert_eq!(
        before,
        [
            ("play", &vec![import.clone()]),
            ("check", &vec![import]),
            ("build", &Vec::new()),
            ("setup", &Vec::new()),
        ]
    );
    // Prepare steps go first, then the job's own.
    let jobs = [job("Play", &["godot --export-pack x", "godot --path ."])];
    let plan = planned(&jobs, &workflows[..1], &[], &starts);
    assert_eq!(plan.made[0].1.before.len(), 2);
    assert_eq!(plan.made[0].1.before[0][2], "--import");
    // A prepare line that joins commands gives each of them, in order.
    let workflows = pairs(&[("setup", "npm ci && npm run gen"), ("test", "npm test")]);
    let plan = planned(&[], &workflows, &[], &starts);
    let test = &plan.made.iter().find(|(id, _)| id == "test").unwrap().1;
    assert_eq!(test.before, [vec!["npm", "ci"], vec!["npm", "run", "gen"]]);
}

#[test]
fn a_jobs_command_is_found_by_what_it_runs() {
    let known = vec![
        ("command/test".to_owned(), spec("cargo test")),
        ("command/web".to_owned(), spec("cd web && npm test")),
    ];
    assert_eq!(
        command_for("cargo  test", &known).as_deref(),
        Some("command/test")
    );
    assert_eq!(
        command_for("cd web && npm test", &known).as_deref(),
        Some("command/web")
    );
    assert_eq!(command_for("npm test", &known), None);
    assert_eq!(command_for("a | b", &known), None);
    // Each says the panels whose buttons run it, or that none does yet.
    let on = BTreeMap::from([(
        "command/test".to_owned(),
        vec!["Build (build)".to_owned(), "Checks (checks)".to_owned()],
    )]);
    let text = commands_text(&known, &on).unwrap();
    assert!(text.starts_with(COMMANDS_LEAD), "{text}");
    assert!(
        text.contains(
            "- command/test (cargo test): `cargo test` [check], its button is on Build \
             (build), Checks (checks)"
        ),
        "{text}"
    );
    assert!(
        text.contains("- command/web (npm test): `npm test` in web [check], on no panel yet"),
        "{text}"
    );
    assert_eq!(commands_text(&[], &on), None);
}

/// Mark `path` a program that runs.
#[cfg(unix)]
fn program(path: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// The notices among `unit`'s events since it was last asked.
fn notices(unit: &Unit) -> Vec<String> {
    unit.events()
        .into_iter()
        .filter_map(|event| match event {
            polywright_core::worker::Event::Notice { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

#[cfg(unix)]
#[test]
fn setup_makes_the_projects_commands_items_once_and_says_what_it_refused_once() {
    let rig = Rig::new(Vec::new());
    // A program installed off PATH, as the run finds it.
    program(&rig.surroundings().apps[0].join("zmaker"));
    let jobs = Jobs {
        jobs: vec![
            Job {
                id: "build".to_owned(),
                title: "Build".to_owned(),
                commands: vec!["zmaker".to_owned()],
                ..Job::default()
            },
            Job {
                id: "playtest".to_owned(),
                title: "Playtest feel".to_owned(),
                commands: vec!["cargo test".to_owned(), "godot --path .".to_owned()],
                ..Job::default()
            },
            Job {
                id: "run".to_owned(),
                title: "Run".to_owned(),
                commands: vec!["build.sh".to_owned()],
                ..Job::default()
            },
        ],
        ..Jobs::default()
    };
    rig.store.save_jobs(&jobs).unwrap();
    let unit = rig.unit();
    std::fs::write(unit.service.project.root.join("build.sh"), "echo").unwrap();
    std::fs::create_dir_all(unit.service.project.root.join("tools")).unwrap();
    unit.service.state().project_map = Some(ProjectMap {
        workflows: vec![
            workflow("test", "cargo test"),
            workflow("tools", "cd tools && zmaker"),
        ],
        ..ProjectMap::default()
    });
    let (made, refused) = unit.service.seed_commands();
    assert_eq!(
        made,
        ["command/build", "command/playtest-feel", "command/tools"]
    );
    let items = unit.service.command_items();
    let play = items
        .iter()
        .find(|(key, _)| key == "command/playtest-feel")
        .unwrap();
    // `cargo test` is the playtest's step, so the test workflow makes none.
    assert_eq!(play.1.argv, ["godot", "--path", "."]);
    assert_eq!(play.1.before, [["cargo", "test"]]);
    // A file of the project named bare is no program a run finds.
    assert_eq!(refused.len(), 1);
    assert!(
        refused[0].why.contains("`./build.sh`"),
        "{}",
        refused[0].why
    );
    assert_eq!(notices(&unit), [refused_text(&refused).unwrap()]);
    // Again, nothing new, and the same refusal is not said again.
    let (again, refused) = unit.service.seed_commands();
    assert!(again.is_empty());
    assert_eq!(refused.len(), 1);
    assert!(notices(&unit).is_empty());
}

#[test]
fn a_command_whose_fields_declare_nothing_is_no_known_command() {
    let rig = Rig::new(Vec::new());
    let unit = rig.unit();
    let create = Mutation::CreateItem {
        kind: COMMAND.to_owned(),
        id: Some("broken".to_owned()),
        fields: serde_json::json!({"argv": [""]})
            .as_object()
            .cloned()
            .unwrap(),
    };
    unit.service
        .model()
        .apply(Envelope::new(create, Actor::User, Origin::System))
        .unwrap();
    assert!(unit.service.command_items().is_empty());
}
