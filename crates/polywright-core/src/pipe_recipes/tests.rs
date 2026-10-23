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
fn every_task_recipe_compiles_cleanly_against_polywright_s_catalog_and_edits_no_items() {
    let catalog = catalog();
    for recipe in CODE_RECIPES {
        let doc = recipe.document();
        let compiled = compile(&doc, &catalog, &recipe.reader())
            .unwrap_or_else(|report| panic!("{}:\n{report}", recipe.name));
        assert!(
            compiled.warnings.warnings.is_empty(),
            "{}:\n{}",
            recipe.name,
            compiled.warnings
        );
        // It is for projects with no kinds: nothing in it lists items.
        assert!(compiled.doc.edits.is_empty(), "{}", recipe.name);
        assert!(
            !recipe.panel.contains("\"kind\": \"items\""),
            "{}",
            recipe.name
        );
        let report = check(&doc, &catalog, &recipe.reader(), None);
        assert!(report.is_ok(), "{}:\n{report}", recipe.name);
        // The core alone doesn't know the agent's status.
        assert!(
            compile(&doc, &pipeui_core::Catalog::baseline(), &recipe.reader()).is_err(),
            "{}",
            recipe.name
        );
        let problems = pipeui_core::schema::validate(&catalog.json_schema(), &doc);
        assert!(problems.is_empty(), "{}: {problems:?}", recipe.name);
        for (path, content) in recipe.assets {
            assert!(recipe.panel.contains(path), "{} {path}", recipe.name);
            assert!(!content.is_empty());
        }
    }
    assert_eq!(
        get("task-board").map(|recipe| recipe.name),
        Some("task-board")
    );
}

#[test]
fn polywright_offers_pipeui_s_recipes_and_its_own() {
    let all = recipes();
    assert_eq!(all.len(), pipeui_core::recipes::recipes().len() + 7);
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

#[test]
fn every_recipe_has_categories_and_the_index_puts_the_project_s_first() {
    for recipe in recipes() {
        assert!(!categories(recipe.name).is_empty(), "{}", recipe.name);
    }
    assert!(categories("nope").is_empty());
    let index = recipe_index("A 2D platformer GAME with pixel-art sprites");
    let lines: Vec<&str> = index.lines().collect();
    assert_eq!(lines.len(), recipes().len());
    // Game and art recipes, and those for any project, before software's.
    let at = |name: &str| {
        lines
            .iter()
            .position(|line| line.starts_with(&format!("- {name} (")))
            .unwrap()
    };
    assert!(at("level-editor") < at("check-runner"));
    assert!(at("sprite-editor") < at("log-tail"));
    assert!(at("roadmap") < at("app-mock"));
    // Each line is short: no panel, no long summary.
    assert!(lines.iter().all(|line| !line.contains("\"pipeui\"")));
    let board = lines[at("item-board")];
    assert_eq!(
        board,
        "- item-board (items): Every item of one kind in a table beside a preview of the \
         picked one's first picture and clip."
    );
}
