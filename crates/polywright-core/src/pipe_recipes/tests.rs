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

#[test]
fn every_item_recipe_parameter_names_places_its_recipe_has() {
    for recipe in ITEM_RECIPES.iter().chain(CODE_RECIPES) {
        let doc = recipe.document();
        for param in pipeui_core::recipes::params::all(recipe) {
            let schema: serde_json::Value = serde_json::from_str(param.schema).unwrap();
            for at in param.at {
                let own = doc.pointer(at).cloned();
                assert!(own.is_some(), "{}: {} has no {at}", recipe.name, param.name);
                let problems = pipeui_core::schema::validate(&schema, &own.unwrap());
                assert!(problems.is_empty(), "{}: {at}: {problems:?}", recipe.name);
            }
            for transform in param.retests {
                let node = doc.pointer(&format!("/transforms/{transform}"));
                assert!(node.is_some(), "{}: {transform}", recipe.name);
            }
        }
    }
}

#[test]
fn an_item_recipe_made_for_a_kind_still_checks_cleanly() {
    let catalog = catalog();
    let recipe = get("item-sprite-editor").unwrap();
    let values = serde_json::json!({
        "kind": "character", "agent": "sprite-artist", "slot": "sprite",
        "columns": [{"key": "name", "label": "Name"}, {"key": "sprite", "label": "Sprite", "slot": "sprite"}],
        "size": "128x128", "title": "Characters"
    });
    let doc = pipeui_core::recipes::params::instantiate(recipe, &values).unwrap();
    assert_eq!(doc["edits"], serde_json::json!(["character"]));
    assert_eq!(doc["sinks"]["make-again"]["agent"], "sprite-artist");
    assert_eq!(doc["transforms"]["open"].get("tests"), None);
    let report = check(&doc, &catalog, &recipe.reader(), None);
    assert!(report.is_ok(), "{report}");
}

#[test]
fn the_parameter_makers_make_what_they_say() {
    let at: &[&str] = &["/a"];
    assert_eq!(declared::kind(at).name, "kind");
    assert_eq!(declared::agent(at).name, "agent");
    let slot = declared::slot(at, &["open"]);
    assert_eq!((slot.name, slot.retests), ("slot", &["open"][..]));
}
