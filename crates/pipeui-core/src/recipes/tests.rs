//! Tests for the recipes: every one compiles cleanly, validates against the
//! generated schema, and its builtin tests pass.

use super::*;
use crate::catalog::Catalog;
use crate::compile::{check, compile};
use crate::schema;

#[test]
fn every_recipe_compiles_cleanly() {
    let catalog = Catalog::baseline();
    for recipe in recipes() {
        let doc = recipe.document();
        let compiled = compile(&doc, &catalog, &recipe.reader())
            .unwrap_or_else(|report| unreachable!("{}:\n{report}", recipe.name));
        assert!(
            compiled.warnings.warnings.is_empty(),
            "{}:\n{}",
            recipe.name,
            compiled.warnings
        );
        let report = check(&doc, &catalog, &recipe.reader(), None);
        assert!(
            report.is_ok() && report.warnings.is_empty(),
            "{}:\n{report}",
            recipe.name
        );
    }
}

#[test]
fn every_recipe_fits_the_generated_schema() {
    let schema = Catalog::baseline().json_schema();
    for recipe in recipes() {
        let problems = schema::validate(&schema, &recipe.document());
        assert!(problems.is_empty(), "{}: {problems:?}", recipe.name);
    }
}

#[test]
fn every_asset_a_recipe_names_is_used() {
    for recipe in recipes() {
        for (path, content) in recipe.assets {
            assert!(
                recipe.panel.contains(path),
                "{} doesn't use {path}",
                recipe.name
            );
            assert!(!content.is_empty());
        }
    }
}

#[test]
fn recipes_are_found_by_name_and_briefed() {
    assert_eq!(recipes().len(), 22);
    assert_eq!(
        get("publish-runner").map(|r| r.name),
        Some("publish-runner")
    );
    assert!(get("nope").is_none());
    let brief = recipe_brief();
    assert_eq!(brief.lines().count(), 22);
    for recipe in recipes() {
        let categories = recipe.categories.join(", ");
        assert!(brief.contains(&format!("- {} [{categories}]: ", recipe.name)));
    }
    let reader = get("roadmap").unwrap().reader();
    assert!(
        reader
            .read("roadmap", "transforms/roadmap.js")
            .unwrap()
            .is_some()
    );
    assert_eq!(reader.read("roadmap", "transforms/x.js").unwrap(), None);
    let broken = Recipe {
        name: "x",
        categories: &[],
        summary: "",
        panel: "{",
        assets: &[],
        params: &[],
    };
    assert_eq!(broken.document(), Value::Null);
}

#[test]
fn the_index_holds_no_bodies_and_sorts_by_category() {
    let index = index();
    assert_eq!(index.len(), recipes().len());
    let known: Vec<&str> = CATEGORIES.iter().map(|(name, _)| *name).collect();
    for (entry, recipe) in index.iter().zip(recipes()) {
        assert_eq!((entry.name, entry.summary), (recipe.name, recipe.summary));
        assert!(!entry.categories.is_empty(), "{}", entry.name);
        assert!(
            entry.categories.iter().all(|c| known.contains(c)),
            "{}",
            entry.name
        );
        assert!(
            entry.summary.starts_with("A starting point for "),
            "{}",
            entry.name
        );
    }
    let games: Vec<&str> = in_category("game").iter().map(|e| e.name).collect();
    assert!(games.contains(&"tile-map") && !games.contains(&"metrics"));
    assert!(in_category("nope").is_empty());
}

#[test]
fn the_editor_recipes_compose_primitives_without_a_transform_on_a_gesture() {
    for (name, element) in [
        ("sprite-editor", "sprite"),
        ("tile-map", "map"),
        ("clip-timeline", "cut"),
    ] {
        let doc = get(name).unwrap().document();
        let pipes = doc["pipes"].as_array().unwrap();
        let into = |port: &str| {
            pipes
                .iter()
                .filter(|pipe| pipe["to"] == format!("{element}.{port}"))
                .map(|pipe| pipe["from"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        // Undo, redo and save are buttons wired straight in, their enabled
        // state straight out.
        for port in ["undo", "redo", "save"] {
            assert_eq!(into(port), [format!("{port}.click")], "{name}.{port}");
        }
        for port in ["can_undo", "can_redo"] {
            let from = format!("{element}.{port}");
            assert!(
                pipes.iter().any(|pipe| pipe["from"] == from),
                "{name}: {port}"
            );
        }
        // Nothing reaches the element's tool, picks or ops through a JS
        // transform, but a file opened in the media tree.
        let transforms = doc["transforms"].as_object().unwrap();
        for port in ["tool", "color", "tile", "layer", "ops"] {
            for from in into(port) {
                let node = from.split('.').next().unwrap();
                assert!(
                    !transforms.contains_key(node) || node == "to-span",
                    "{name}: {from}"
                );
            }
        }
    }
}
