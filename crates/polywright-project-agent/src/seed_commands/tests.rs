//! Setup's command items: read from the map, the slice and the jobs, one
//! per command, never over one there is.

use polywright_core::command::CommandCategory;
use polywright_core::creation::CreationRecord;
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

#[test]
fn every_place_gives_its_commands_in_order() {
    let map = ProjectMap {
        workflows: vec![workflow("test", "cargo test")],
        ..ProjectMap::default()
    };
    let plan = SlicePlanned {
        checks: vec!["cargo run --example smoke".to_owned()],
        ..SlicePlanned::default()
    };
    let jobs = [(
        "Playtest feel".to_owned(),
        vec!["godot --path .".to_owned()],
    )];
    assert_eq!(
        sources(&map, Some(&plan), &jobs),
        [
            ("test".to_owned(), "cargo test".to_owned()),
            ("check".to_owned(), "cargo run --example smoke".to_owned()),
            ("Playtest feel".to_owned(), "godot --path .".to_owned()),
        ]
    );
    assert!(sources(&ProjectMap::default(), None, &[]).is_empty());
}

#[test]
fn one_item_per_command_none_for_one_there_is_each_id_new() {
    let sources: Vec<(String, String)> = [
        ("test", "cargo test"),
        ("test", "cargo  test"),
        ("test", "cargo test --doc"),
        ("build", "cargo build"),
        ("build", "a | b"),
        ("Playtest feel", "godot --path ."),
        ("run", "cargo run"),
    ]
    .iter()
    .map(|(stage, text)| ((*stage).to_owned(), (*text).to_owned()))
    .collect();
    let existing = vec![
        ("command/build".to_owned(), spec("make")),
        ("command/mine".to_owned(), spec("cargo run")),
    ];
    let planned = planned(&sources, &existing);
    let ids: Vec<&str> = planned.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, ["test", "test-2", "build-2", "playtest-feel"]);
    let (_, play) = &planned[3];
    assert_eq!(play.title, "Playtest feel");
    assert_eq!(play.category, CommandCategory::Run);
    assert_eq!(planned[0].1.category, CommandCategory::Check);
    assert_eq!(planned[2].1.category, CommandCategory::Make);
    // Two of a stage are told apart by what they run.
    let titles: Vec<&str> = planned
        .iter()
        .map(|(_, spec)| spec.title.as_str())
        .collect();
    assert_eq!(
        titles,
        [
            "Run tests: cargo test",
            "Run tests: cargo test --doc",
            "Build",
            "Playtest feel"
        ]
    );
}

#[test]
fn two_checks_of_a_slice_get_titles_that_say_what_each_runs() {
    // Live run 13: two cards both titled "Check", their buttons "Run
    // check" and "Run check 2".
    let sources: Vec<(String, String)> = [
        "godot --headless --editor --path . --quit",
        "godot --headless --path . --quit-after 180",
    ]
    .iter()
    .map(|text| ("check".to_owned(), (*text).to_owned()))
    .collect();
    let planned = planned(&sources, &[]);
    let said: Vec<(&str, &str)> = planned
        .iter()
        .map(|(id, spec)| (id.as_str(), spec.title.as_str()))
        .collect();
    assert_eq!(
        said,
        [
            ("check", "Check: godot --editor --quit"),
            ("check-2", "Check: godot --quit-after 180")
        ]
    );
    // One alone keeps its stage's title.
    let one = planned_titles(&sources[..1]);
    assert_eq!(one, ["Check"]);
}

#[test]
fn what_the_project_says_prepares_it_runs_before_its_checks_and_runs() {
    let sources: Vec<(String, String)> = [
        ("Import", "godot --headless --import"),
        ("check", "godot --headless --path . --quit-after 180"),
        ("build", "make"),
        ("setup", "cd tools && npm ci"),
    ]
    .iter()
    .map(|(stage, text)| ((*stage).to_owned(), (*text).to_owned()))
    .collect();
    let planned = planned(&sources, &[]);
    let import = vec![
        "godot".to_owned(),
        "--headless".to_owned(),
        "--import".to_owned(),
    ];
    let before: Vec<(&str, &Vec<Vec<String>>)> = planned
        .iter()
        .map(|(id, spec)| (id.as_str(), &spec.before))
        .collect();
    // The check gets the import (a step in another folder can't run in
    // its), the import and the build nothing.
    assert_eq!(
        before,
        [
            ("import", &Vec::new()),
            ("check", &vec![import]),
            ("build", &Vec::new()),
            ("setup", &Vec::new()),
        ]
    );
}

/// The titles of the commands `sources` plan, with none there.
fn planned_titles(sources: &[(String, String)]) -> Vec<String> {
    planned(sources, &[])
        .into_iter()
        .map(|(_, spec)| spec.title)
        .collect()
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
    let text = commands_text(&known).unwrap();
    assert!(text.starts_with(COMMANDS_LEAD), "{text}");
    assert!(
        text.contains("- command/test (cargo test): `cargo test` [check]"),
        "{text}"
    );
    assert!(
        text.contains("- command/web (npm test): `npm test` in web [check]"),
        "{text}"
    );
    assert_eq!(commands_text(&[]), None);
}

#[test]
fn setup_makes_the_projects_commands_items_once() {
    let rig = Rig::new(Vec::new());
    let jobs = Jobs {
        jobs: vec![Job {
            id: "playtest".to_owned(),
            title: "Playtest feel".to_owned(),
            commands: vec!["godot --path .".to_owned(), "cargo test".to_owned()],
            ..Job::default()
        }],
        ..Jobs::default()
    };
    rig.store.save_jobs(&jobs).unwrap();
    let unit = rig.unit();
    let plan = SlicePlanned {
        checks: vec!["cargo check".to_owned()],
        ..SlicePlanned::default()
    };
    unit.service.begin_record(CreationRecord {
        slice: Some(serde_json::to_value(&plan).unwrap()),
        ..CreationRecord::default()
    });
    unit.service.state().project_map = Some(ProjectMap {
        workflows: vec![workflow("test", "cargo test")],
        ..ProjectMap::default()
    });
    let made = unit.service.seed_commands();
    assert_eq!(
        made,
        ["command/test", "command/check", "command/playtest-feel"]
    );
    let items = unit.service.command_items();
    assert_eq!(items.len(), 3);
    let test = items.iter().find(|(key, _)| key == "command/test").unwrap();
    assert_eq!(test.1.title, "Run tests");
    assert_eq!(test.1.argv, ["cargo", "test"]);
    // Again, nothing new: the same commands are there.
    assert!(unit.service.seed_commands().is_empty());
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
