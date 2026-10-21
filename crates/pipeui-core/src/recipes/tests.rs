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
    assert_eq!(recipes().len(), 21);
    assert_eq!(
        get("publish-runner").map(|r| r.name),
        Some("publish-runner")
    );
    assert!(get("nope").is_none());
    let brief = recipe_brief();
    assert_eq!(brief.lines().count(), 21);
    for recipe in recipes() {
        assert!(brief.contains(&format!("- {}: ", recipe.name)));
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
        summary: "",
        panel: "{",
        assets: &[],
    };
    assert_eq!(broken.document(), Value::Null);
}
