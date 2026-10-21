//! The item recipes compile cleanly against PolyWright's catalog, fit its
//! schema and use every asset they carry; the list holds pipeui's too.

use pipeui_core::{check, compile};

use super::*;
use crate::pipe_catalog::catalog;

#[test]
fn every_item_recipe_compiles_cleanly_against_polywright_s_catalog() {
    let catalog = catalog();
    for recipe in ITEM_RECIPES {
        let doc = recipe.document();
        let compiled = compile(&doc, &catalog, &recipe.reader())
            .unwrap_or_else(|report| panic!("{}:\n{report}", recipe.name));
        assert!(
            compiled.warnings.warnings.is_empty(),
            "{}:\n{}",
            recipe.name,
            compiled.warnings
        );
        assert_eq!(compiled.doc.edits, ["entry"], "{}", recipe.name);
        let report = check(&doc, &catalog, &recipe.reader(), None);
        assert!(report.is_ok(), "{}:\n{report}", recipe.name);
        // The core alone doesn't know the project's items.
        assert!(
            compile(&doc, &pipeui_core::Catalog::baseline(), &recipe.reader()).is_err(),
            "{}",
            recipe.name
        );
    }
}

#[test]
fn every_item_recipe_fits_the_schema_and_uses_its_assets() {
    let schema = catalog().json_schema();
    for recipe in ITEM_RECIPES {
        let problems = pipeui_core::schema::validate(&schema, &recipe.document());
        assert!(problems.is_empty(), "{}: {problems:?}", recipe.name);
        for (path, content) in recipe.assets {
            assert!(
                recipe.panel.contains(path),
                "{} doesn't use {path}",
                recipe.name
            );
            assert!(!content.is_empty());
        }
        assert!(
            !recipe.panel.contains("shot"),
            "{} names no domain",
            recipe.name
        );
    }
}

#[test]
fn polywright_offers_pipeui_s_recipes_and_its_own() {
    let all = recipes();
    assert_eq!(all.len(), pipeui_core::recipes::recipes().len() + 3);
    assert_eq!(
        get("item-board").map(|recipe| recipe.name),
        Some("item-board")
    );
    assert_eq!(
        get("json-table").map(|recipe| recipe.name),
        Some("json-table")
    );
    assert!(get("nope").is_none());
    let brief = recipe_brief();
    assert_eq!(brief.lines().count(), all.len());
    for name in ["timeline", "item-editor", "check-runner"] {
        assert!(brief.contains(&format!("- {name}: ")), "{name}");
    }
}
