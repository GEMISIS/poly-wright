//! The project's command items, where its commands come from, and what
//! the Project Agent is told of them.

use polywright_context::{Actor, Envelope, Mutation, Origin};
use polywright_core::command::workflow;
use polywright_core::project_map::WorkflowCommand;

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
fn the_commands_say_the_panels_whose_buttons_run_them() {
    let known = vec![
        ("command/test".to_owned(), spec("cargo test")),
        ("command/web".to_owned(), spec("cd web && npm test")),
    ];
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
