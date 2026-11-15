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
fn what_there_are_no_words_for_is_still_a_sentence() {
    let unfit = Some("This value doesn't fit here.");
    assert_eq!(
        said(json!({"type": "integer"}), json!(1.5)).as_deref(),
        unfit
    );
    assert_eq!(
        said(json!({"type": "string"}), json!(true)).as_deref(),
        unfit
    );
    assert_eq!(said(json!({"const": "a"}), json!("b")).as_deref(), unfit);
    // A pattern that can't be read is not what is wrong with the text.
    let broken = json!({"type": "string", "pattern": "(", "const": "a"});
    assert_eq!(said(broken, json!("b")).as_deref(), unfit);
}
