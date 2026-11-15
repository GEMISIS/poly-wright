//! Tests for what is said to the person typing a value.

use serde_json::json;

use super::*;

/// What is said of `value` for `property`.
fn said(property: Value, value: Value) -> Option<String> {
    plain(&property, &value)
}

#[test]
fn a_value_that_fits_says_nothing() {
    assert_eq!(said(json!({"type": "string"}), json!("grass")), None);
    assert_eq!(
        said(json!({"type": "integer", "minimum": 1}), json!(4)),
        None
    );
}

#[test]
fn a_name_off_its_pattern_is_told_what_to_type_never_the_pattern() {
    let name = json!({"type": "string", "pattern": NAME_PATTERN});
    assert_eq!(
        said(name.clone(), json!("Grass")).as_deref(),
        Some(NAME_SAYS)
    );
    assert_eq!(
        said(name, json!("")).as_deref(),
        Some("This can't be blank.")
    );
    // A pattern of the kind's own: its hint, else a plain sentence.
    let date = json!({"type": "string", "pattern": "^[0-9]{4}-[0-9]{2}$",
        "x-pattern-hint": "Use a year and month like 2026-01."});
    assert_eq!(
        said(date, json!("soon")).as_deref(),
        Some("Use a year and month like 2026-01.")
    );
    let code = json!({"type": "string", "pattern": "^[A-Z]{3}$"});
    let told = said(code, json!("abc")).unwrap();
    assert_eq!(told, "This isn't written the way this field needs.");
    assert!(!told.contains('^'));
}

#[test]
fn lengths_choices_and_bounds_are_said_in_words() {
    let short = json!({"type": "string", "minLength": 3, "maxLength": 5});
    assert_eq!(
        said(short.clone(), json!("ab")).as_deref(),
        Some("Use at least 3 characters.")
    );
    assert_eq!(
        said(short, json!("abcdef")).as_deref(),
        Some("Use 5 characters or fewer.")
    );
    assert_eq!(
        said(json!({"enum": ["fill", "subject"]}), json!("other")).as_deref(),
        Some("Pick one of the choices.")
    );
    let bounded = json!({"type": "integer", "minimum": 1, "maximum": 8});
    assert_eq!(
        said(bounded.clone(), json!(0)).as_deref(),
        Some("This can't be less than 1.")
    );
    assert_eq!(
        said(bounded, json!(9)).as_deref(),
        Some("This can't be more than 8.")
    );
}

#[test]
fn a_value_of_the_wrong_sort_is_told_what_sort_goes_there() {
    let told = |kind: &str, value: Value| said(json!({"type": kind}), value);
    assert_eq!(
        told("integer", json!(1.5)).as_deref(),
        Some("This needs to be a whole number.")
    );
    assert_eq!(
        told("integer", json!("old")).as_deref(),
        Some("This needs to be a whole number.")
    );
    assert_eq!(
        told("number", json!("old")).as_deref(),
        Some("This needs to be a number.")
    );
    assert_eq!(
        told("string", json!(true)).as_deref(),
        Some("This needs to be text.")
    );
    assert_eq!(
        told("boolean", json!("yes")).as_deref(),
        Some("This needs to be on or off.")
    );
    assert_eq!(told("integer", json!(2)), None);
    assert_eq!(told("number", json!(2.5)), None);
    assert_eq!(told("boolean", json!(true)), None);
}

#[test]
fn what_there_are_no_words_for_is_still_a_sentence() {
    let unfit = Some("This value doesn't fit here.");
    assert_eq!(said(json!({"type": "null"}), json!(1)).as_deref(), unfit);
    assert_eq!(
        said(json!({"type": ["string", "null"]}), json!(1)).as_deref(),
        unfit
    );
    assert_eq!(said(json!({"const": "a"}), json!("b")).as_deref(), unfit);
    assert_eq!(said(json!({"const": 1}), json!(2)).as_deref(), unfit);
    assert_eq!(said(json!({"const": 1}), json!(null)).as_deref(), unfit);
    // A pattern that can't be read is not what is wrong with the text.
    let broken = json!({"type": "string", "pattern": "(", "const": "a"});
    assert_eq!(said(broken, json!("b")).as_deref(), unfit);
}

#[test]
fn what_an_object_lacks_and_a_list_s_length_are_said_in_words() {
    let row = json!({"type": "object", "required": ["name", "hit_points"], "properties": {
        "name": {"type": "string"}, "hit_points": {"type": "integer", "title": "HP"}}});
    assert_eq!(
        said(row.clone(), json!({"name": "a"})).as_deref(),
        Some("It needs its HP.")
    );
    assert_eq!(
        said(row, json!({"hit_points": 1})).as_deref(),
        Some("It needs its Name.")
    );
    let closed = json!({"type": "object", "additionalProperties": false});
    assert_eq!(
        said(closed, json!({"x": 1})).as_deref(),
        Some("This value doesn't fit here.")
    );
    let list = json!({"type": "array", "minItems": 1, "maxItems": 2});
    assert_eq!(
        said(list.clone(), json!([])).as_deref(),
        Some("It needs at least 1.")
    );
    assert_eq!(
        said(list, json!([1, 2, 3])).as_deref(),
        Some("It can have 2 at most.")
    );
    let odd = json!({"type": "array", "uniqueItems": true});
    assert_eq!(
        said(odd, json!([1, 1])).as_deref(),
        Some("This value doesn't fit here.")
    );
}

#[test]
fn a_problem_is_placed_by_the_names_a_form_shows() {
    let schema = json!({"type": "object", "properties": {
        "tiles": {"type": "array", "title": "Tiles", "x-unique": "name", "items": {
            "type": "object", "properties": {
                "name": {"type": "string", "pattern": NAME_PATTERN},
                "look": {"type": "string", "minLength": 2}
            }}},
        "tile_size": {"type": "integer", "minimum": 1}
    }});
    let value = json!({"tile_size": 0, "tiles": [
        {"name": "grass"}, {"name": "Sand", "look": "x"}, {"name": "grass"}
    ]});
    let at = |pointer: &str| said_at(&schema, &value, pointer);
    assert_eq!(
        at("/tiles/1/name"),
        ("Tiles, row 2, Name".to_owned(), NAME_SAYS.to_owned())
    );
    assert_eq!(
        at("/tiles/2/name"),
        (
            "Tiles, row 3, Name".to_owned(),
            "Another row is already called grass.".to_owned()
        )
    );
    assert_eq!(
        at("/tiles/1/look"),
        (
            "Tiles, row 2, Look".to_owned(),
            "Use at least 2 characters.".to_owned()
        )
    );
    assert_eq!(
        at("/tile_size"),
        (
            "Tile size".to_owned(),
            "This can't be less than 1.".to_owned()
        )
    );
    // The value itself, and somewhere nothing is known to be wrong.
    assert_eq!(
        said_at(&json!({"type": "string"}), &json!(3), ""),
        (String::new(), "This needs to be text.".to_owned())
    );
    assert_eq!(
        said_at(&schema, &json!({"tile_size": 4}), "/tile_size").1,
        "This value doesn't fit here."
    );
}

#[test]
fn a_pattern_no_person_is_told_how_to_fit_is_a_problem_of_the_schema() {
    let schema = json!({"properties": {
        "code": {"type": "string", "pattern": "^[A-Z]{3}$"},
        "date": {"type": "string", "pattern": "^[0-9-]+$", "x-pattern-hint": "Use a date."},
        "slug": {"type": "string", "pattern": NAME_PATTERN},
        "plain": {"type": "string"},
        "doors": {"type": "array", "items": {"type": "object", "properties": {
            "key": {"type": "string", "pattern": "^k"}}}}
    }});
    let found = hint_problems(&schema);
    let at: Vec<&str> = found.iter().map(|error| error.pointer.as_str()).collect();
    assert_eq!(at, ["/code", "/doors/key"]);
    assert!(
        found[0]
            .message
            .starts_with("has a \"pattern\" but no \"x-pattern-hint\"")
    );
    assert_eq!(hint_problems(&json!({})), Vec::new());
    // No built-in contract leaves a person facing a pattern.
    for contract in crate::contract::ALL {
        assert_eq!(
            hint_problems(&contract.spec_schema()),
            Vec::new(),
            "{contract:?}"
        );
    }
}
