//! The built-in agents as the blueprints PolyWright installs into Leviath.

use polywright_backend::VERSION;
use polywright_core::blueprints::{NAME_PREFIX, digest};

use super::*;

/// Every key anywhere in `value`.
fn keys(value: &Value, found: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                found.insert(key.clone());
                keys(value, found);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| keys(item, found)),
        _ => {}
    }
}

#[test]
fn every_built_in_ships_as_a_blueprint_of_its_expanded_graph() {
    let catalog = catalog();
    let shipped = catalog.blueprints(VERSION);
    let built_ins = catalog.built_ins();
    assert_eq!(shipped.len(), built_ins.len(), "a graph TOML cannot hold");
    assert!(shipped.len() >= 10, "{}", shipped.len());
    let mut names = BTreeSet::new();
    for (blueprint, definition) in shipped.iter().zip(built_ins) {
        assert!(
            blueprint.name.starts_with(NAME_PREFIX),
            "{}",
            blueprint.name
        );
        assert!(
            names.insert(blueprint.name.clone()),
            "{} twice",
            blueprint.name
        );
        assert_eq!(blueprint.digest, digest(&blueprint.manifest));
        let file: toml::Table = toml::from_str(&blueprint.manifest).expect("valid TOML");
        let head = file["blueprint"].as_table().expect("a [blueprint] table");
        assert_eq!(head["name"].as_str(), Some(blueprint.name.as_str()));
        assert_eq!(head["version"].as_str(), Some(VERSION));
        assert_eq!(
            head["description"].as_str(),
            Some(definition.description.trim())
        );
        // What Leviath reads as the graph is exactly what PolyWright runs.
        let graph = serde_json::to_value(&file["graph"]).expect("plain values");
        assert_eq!(graph, definition.graph, "{}", blueprint.name);
        // No PolyWright-only key, and never a provider: bare names only.
        for stage in graph["stages"].as_array().expect("stages") {
            let mut found = BTreeSet::new();
            keys(&stage["model"], &mut found);
            assert!(!found.contains("provider"), "{}: {stage}", blueprint.name);
            for key in ["model_role", "reviews"] {
                assert!(stage.get(key).is_none(), "{} has {key}", blueprint.name);
            }
        }
    }
}

#[test]
fn a_manifest_is_the_same_text_for_every_catalog_built() {
    let first = catalog().blueprints(VERSION);
    let again = catalog().blueprints(VERSION);
    assert_eq!(first, again);
    let coder = catalog()
        .shipped(CODER_ID, VERSION)
        .expect("the coder ships");
    assert_eq!(coder.name, "polywright-coder");
    assert_eq!(coder.agent, "Coder");
    assert!(!coder.stages.is_empty());
    assert!(coder.stages.iter().all(|stage| !stage.models.is_empty()));
}
