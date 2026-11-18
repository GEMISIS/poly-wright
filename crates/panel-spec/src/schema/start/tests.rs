//! Tests for the starting-value rule.

use serde_json::json;

use super::*;
use crate::contract::{ALL, NAME_PATTERN};
use crate::schema::validate;

/// Nothing is taken.
fn free(_: &str, _: &str) -> bool {
    false
}

/// A row of `schema`, a list of tiles, beside `rows`.
fn row(schema: &Value, rows: &[Value]) -> Result<Value, FieldError> {
    let taken = |key: &str, name: &str| held(rows, key, name);
    start(schema, &Names::of_rows("tile", &taken)).map(Value::Object)
}

/// The pointer and message `start` refuses `schema` with.
fn refused(schema: Value) -> (String, String) {
    let error = row(&schema, &[]).unwrap_err();
    (error.pointer, error.message)
}

#[test]
fn a_row_whose_name_has_a_pattern_starts_with_a_numbered_name_no_row_has() {
    // The magic-demo case: blank does not fit the pattern.
    let schema = json!({
        "type": "object", "required": ["name", "shape"],
        "properties": {
            "name": {"type": "string", "pattern": NAME_PATTERN},
            "shape": {"enum": ["fill", "subject"]},
            "look": {"type": "string"},
        },
    });
    let first = row(&schema, &[]).unwrap();
    assert_eq!(first, json!({"name": "tile_1", "shape": "fill"}));
    let second = row(&schema, std::slice::from_ref(&first)).unwrap();
    assert_eq!(second, json!({"name": "tile_2", "shape": "fill"}));
    assert_eq!(validate(&schema, &second), Vec::new());
}

#[test]
fn a_name_that_may_be_blank_starts_blank() {
    let schema = json!({"required": ["name"], "properties": {"name": {"type": "string"}}});
    assert_eq!(row(&schema, &[]).unwrap(), json!({"name": ""}));
}

#[test]
fn a_name_no_slug_fits_takes_the_readable_form() {
    let schema = json!({
        "required": ["title"],
        "properties": {"title": {"type": "string", "pattern": "^[A-Z][a-z]+ [0-9]+$"}},
    });
    assert_eq!(row(&schema, &[]).unwrap(), json!({"title": "Tile 1"}));
}

#[test]
fn each_type_starts_at_its_least() {
    let schema = json!({
        "required": ["text", "count", "least", "on", "list", "none", "only", "either", "inner"],
        "properties": {
            "text": {"type": "string"},
            "count": {"type": "integer"},
            "least": {"type": "number", "minimum": 2.5},
            "on": {"type": "boolean"},
            "list": {"type": "array", "items": {"type": "string"}},
            "none": {"type": "null"},
            "only": {"const": "x"},
            "either": {"type": ["string", "null"]},
            "inner": {
                "type": "object", "required": ["deep"],
                "properties": {"deep": {"type": "integer", "minimum": 3}, "more": {}},
            },
            "given": {"type": "string", "default": "as said"},
            "left_out": {"type": "string", "minLength": 4},
            "link": {"type": "string", "x-link": true, "default": "never"},
        },
    });
    assert_eq!(
        row(&schema, &[]).unwrap(),
        json!({
            "text": "", "count": 0, "least": 2.5, "on": false, "list": [], "none": null,
            "only": "x", "either": "", "inner": {"deep": 3}, "given": "as said",
        })
    );
}

#[test]
fn a_schema_with_no_properties_starts_empty() {
    assert_eq!(row(&json!({"type": "object"}), &[]).unwrap(), json!({}));
}

#[test]
fn a_property_nothing_fits_says_so_with_the_fix() {
    let (at, message) = refused(json!({
        "required": ["code"],
        "properties": {"code": {"type": "string", "minLength": 3}},
    }));
    assert_eq!(at, "/code");
    assert!(
        message.starts_with("has no starting value that fits: ")
            && message.ends_with("; give it a \"default\" that does"),
        "{message}"
    );

    // A name is tried in each form, and the last one's problem is said.
    let (at, message) = refused(json!({
        "required": ["name"],
        "properties": {"name": {"type": "string", "pattern": "^[A-Z]{3}-[0-9]{4}$"}},
    }));
    assert_eq!(at, "/name");
    assert!(message.contains("\"Tile 1\" does not match"), "{message}");

    // Nothing to start from, a number under its least, and one deeper.
    let (_, message) = refused(json!({"required": ["any"], "properties": {"any": {}}}));
    assert!(
        message.contains("gives it no type to start from"),
        "{message}"
    );
    let (_, message) = refused(json!({
        "required": ["n"], "properties": {"n": {"type": "integer", "exclusiveMinimum": 0}},
    }));
    assert!(message.starts_with("has no starting value"), "{message}");
    let (at, _) = refused(json!({
        "required": ["inner"],
        "properties": {"inner": {
            "type": "object", "required": ["code"],
            "properties": {"code": {"type": "string", "minLength": 1}},
        }},
    }));
    assert_eq!(at, "/inner/code");
}

#[test]
fn a_default_that_does_not_fit_is_the_problem() {
    let (at, message) = refused(json!({
        "properties": {"name": {"type": "string", "pattern": "^[a-z]+$", "default": "Not It"}},
    }));
    assert_eq!(at, "/name");
    assert!(
        message.starts_with("has a \"default\" that does not fit: ")
            && message.ends_with("; give it one that does"),
        "{message}"
    );
}

#[test]
fn an_item_is_always_named_readable_first() {
    let schema = json!({"properties": {
        "title": {"type": "string"}, "name": {"type": "string"}, "notes": {"type": "string"},
    }});
    let taken = |key: &str, name: &str| key == "title" && name == "Sound effect 1";
    let names = Names {
        noun: "sound_effect",
        always: true,
        taken: &taken,
    };
    let made = start(&schema, &names).unwrap();
    assert_eq!(Value::Object(made), json!({"title": "Sound effect 2"}));

    // The slug where the readable form does not fit.
    let schema = json!({"properties": {"name": {"type": "string", "pattern": NAME_PATTERN}}});
    let names = Names {
        noun: "Sound effect",
        always: true,
        taken: &free,
    };
    let made = start(&schema, &names).unwrap();
    assert_eq!(Value::Object(made), json!({"name": "sound_effect_1"}));
}

#[test]
fn a_name_is_given_up_on_when_every_number_is_taken() {
    let schema = json!({
        "required": ["name"],
        "properties": {"name": {"type": "string", "minLength": 1}},
    });
    let all = |_: &str, _: &str| true;
    let error = start(&schema, &Names::of_rows("tile", &all)).unwrap_err();
    assert!(
        error.message.starts_with("has no starting value"),
        "{}",
        error.message
    );
}

#[test]
fn row_lists_are_the_arrays_of_objects_with_properties() {
    let schema = json!({"properties": {
        "tiles": {"type": "array", "items": {"type": "object", "properties": {"name": {}}}},
        "tags": {"type": "array", "items": {"type": "string"}},
        "bare": {"type": "array"},
        "open": {"type": "array", "items": {"type": "object"}},
        "empty": {"type": "array", "items": {"type": "object", "properties": {}}},
        "name": {"type": "string"},
    }});
    let lists: Vec<&str> = row_lists(&schema).into_iter().map(|(key, _)| key).collect();
    assert_eq!(lists, ["tiles"]);
    assert_eq!(row_lists(&json!({})), Vec::new());
}

#[test]
fn row_problems_name_the_list_and_what_in_its_row_cannot_start() {
    let schema = json!({"properties": {
        "tiles": {"type": "array", "items": {
            "type": "object", "required": ["name"],
            "properties": {"name": {"type": "string", "pattern": NAME_PATTERN}},
        }},
        "codes": {"type": "array", "items": {
            "type": "object", "required": ["code"],
            "properties": {"code": {"type": "string", "minLength": 2}},
        }},
    }});
    let found = row_problems(&schema);
    let at: Vec<(&str, &str)> = found
        .iter()
        .map(|found| (found.list.as_str(), found.error.pointer.as_str()))
        .collect();
    assert_eq!(at, [("codes", "/code")]);
}

#[test]
fn every_built_in_contract_can_add_a_row_to_each_of_its_lists() {
    for contract in ALL {
        let schema = contract.spec_schema();
        assert_eq!(row_problems(&schema), Vec::new(), "{contract:?}");
        assert_eq!(default_problems(&schema), Vec::new(), "{contract:?}");
    }
}

#[test]
fn a_default_that_breaks_its_own_rules_is_a_problem_of_the_schema() {
    let schema = json!({"properties": {
        "size": {"type": "integer", "minimum": 8, "default": 4},
        "fine": {"type": "integer", "default": 4},
        "unset": {"enum": ["s", "m"], "default": null},
        "none": {"type": "string"},
        "link": {"type": "string", "x-link": true, "default": 4},
    }});
    let found = default_problems(&schema);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].pointer, "/size");
    assert!(
        found[0]
            .message
            .starts_with("has a \"default\" that does not fit: ")
    );
    assert_eq!(default_problems(&json!({})), Vec::new());
}

#[test]
fn a_row_is_called_by_its_list_s_plain_name() {
    assert_eq!(row_noun("Tiles", None).as_deref(), Some("tile"));
    assert_eq!(row_noun("Whatever", Some("Tile")).as_deref(), Some("tile"));
    for label in ["Status", "Entities", "Boxes", "Tiles to draw", "Sheep"] {
        assert_eq!(row_noun(label, None), None, "{label}");
    }
    assert_eq!(noun_of("tiles", &json!({})), "tile");
    assert_eq!(noun_of("x", &json!({"title": "Doors"})), "door");
    assert_eq!(
        noun_of("x", &json!({"items": {"title": "Brand asset"}})),
        "brand asset"
    );
    assert_eq!(noun_of("status", &json!({})), "row");
}

#[test]
fn a_slug_is_lowercase_with_underscores() {
    assert_eq!(slug("Brand asset"), "brand_asset");
    assert_eq!(
        named(json!({"name": 1, "title": 2}).as_object().unwrap()),
        Some("title")
    );
    assert_eq!(named(&Map::new()), None);
}
