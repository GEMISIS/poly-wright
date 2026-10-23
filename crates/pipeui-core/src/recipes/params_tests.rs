//! Tests for the recipes' parameters: every place they name is there, the
//! recipe's own values fit, and a recipe made with new values still checks.

use serde_json::{Value, json};

use super::*;
use crate::catalog::Catalog;
use crate::compile::check;
use crate::schema;

#[test]
fn every_parameter_names_places_its_recipe_has_and_its_own_values_fit() {
    for recipe in recipes() {
        let doc = recipe.document();
        for param in params::all(recipe) {
            let schema: Value = serde_json::from_str(param.schema).unwrap_or_default();
            assert_eq!(schema::check(&schema), Ok(()), "{}", param.name);
            assert!(!param.description.is_empty());
            for at in param.at {
                let own = doc.pointer(at).cloned();
                assert!(own.is_some(), "{}: {} has no {at}", recipe.name, param.name);
                let problems = schema::validate(&schema, &own.unwrap_or_default());
                assert!(problems.is_empty(), "{}: {at}: {problems:?}", recipe.name);
            }
            for transform in param.retests {
                let node = doc.pointer(&format!("/transforms/{transform}"));
                assert!(node.is_some(), "{}: {transform}", recipe.name);
            }
        }
        let names = params::all(recipe).len();
        let schema = params::schema_of(recipe);
        let properties = schema["properties"].as_object().map_or(0, |p| p.len());
        assert_eq!(properties, names, "{}", recipe.name);
    }
}

#[test]
fn a_recipe_made_with_new_values_still_checks_cleanly() {
    let catalog = Catalog::baseline();
    let values = json!({
        "title": "Art",
        "description": "Our art.",
        "path": "art/mage.png",
        "size": "64x64"
    });
    let recipe = get("sprite-editor").unwrap();
    let doc = params::instantiate(recipe, &values).unwrap();
    assert_eq!(doc["title"], "Art");
    assert_eq!(doc["description"], "Our art.");
    assert_eq!(doc["sinks"]["file"]["path"], "art/mage.png");
    assert_eq!(doc["ui"]["children"][2]["size"], "64x64");
    assert_eq!(doc["transforms"]["regenerate-request"].get("tests"), None);
    let report = check(&doc, &catalog, &recipe.reader(), None);
    assert!(report.is_ok(), "{report}");
    // The heading that said the recipe's title says the new one.
    let pipeline = get("content-pipeline").unwrap();
    let doc = params::instantiate(pipeline, &json!({"title": "Episodes"})).unwrap();
    assert_eq!(doc["ui"]["children"][0]["children"][0]["text"], "Episodes");
    // No values is the recipe as it is.
    assert_eq!(
        params::instantiate(pipeline, &Value::Null).unwrap(),
        pipeline.document()
    );
}

#[test]
fn values_a_recipe_does_not_take_are_refused_with_what_it_takes() {
    let recipe = get("content-pipeline").unwrap();
    let wrong = params::instantiate(recipe, &json!([])).unwrap_err();
    assert!(
        wrong.starts_with("params is an object. content-pipeline takes: title ("),
        "{wrong}"
    );
    let wrong = params::instantiate(recipe, &json!({"colour": 1, "path": 3, "stages": ["a", 2]}))
        .unwrap_err();
    assert!(
        wrong.contains("content-pipeline takes no \"colour\""),
        "{wrong}"
    );
    assert!(wrong.contains("; path: "), "{wrong}");
    assert!(wrong.contains("stages at /1: "), "{wrong}");
    assert!(wrong.contains("The stages an item"), "{wrong}");
}

#[test]
fn a_place_a_recipe_lacks_is_passed_over() {
    const ODD: &[Param] = &[Param {
        name: "x",
        description: "x",
        schema: "{}",
        at: &["/nowhere/at/all"],
        retests: &["missing"],
    }];
    let recipe = Recipe {
        name: "odd",
        categories: &[],
        summary: "",
        panel: r#"{"pipeui": 1, "title": "Odd", "ui": {"kind": "text", "text": "Odd"}}"#,
        assets: &[],
        params: ODD,
    };
    let doc = params::instantiate(&recipe, &json!({"x": 1})).unwrap();
    assert_eq!(doc, recipe.document());
    assert_eq!(
        params::schema_of(&recipe)["properties"]["x"]["description"],
        "x"
    );
}

#[test]
fn the_parameter_makers_make_what_they_say() {
    let at: &[&str] = &["/a"];
    let made = declared::path("p", "a file", at);
    assert_eq!(
        (made.name, made.schema, made.at),
        ("p", params::PATH_SCHEMA, at)
    );
    let made = declared::argv("c", "a command", at);
    assert_eq!((made.name, made.schema), ("c", params::ARGV_SCHEMA));
}
