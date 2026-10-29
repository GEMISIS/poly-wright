//! The model designer's model is held to the kind design check.

use serde_json::json;

use super::check_model;

/// `check_model` on `args`, read as the tool reads them.
fn check(args: serde_json::Value) -> serde_json::Value {
    check_model(&serde_json::from_value(args).unwrap())
}

/// A hero kind whose sprite's spec is `spec`.
fn hero(spec: serde_json::Value) -> serde_json::Value {
    json!({"id": "hero", "name": "Hero", "parts": [
        {"name": "sprite", "accepts": "image/*", "contract": "image@1", "spec": spec}]})
}

#[test]
fn a_model_is_checked_kind_by_kind() {
    let ok = check(json!({"model": {"kinds": [hero(json!({"width": 8, "height": 8}))]}}));
    assert_eq!(ok, json!({"ok": true, "problems": [], "kinds": 1}));
    let short = check(json!({"model": {"kinds": [hero(json!({"width": 8}))]}}));
    assert_eq!(short["ok"], false);
    assert!(
        short["problems"][0]
            .as_str()
            .unwrap()
            .contains("/parts/0/spec/height")
    );
    let junk = check(json!({"model": {"kinds": 3}}));
    assert_eq!(junk["ok"], false);
    assert!(
        junk["problems"][0]
            .as_str()
            .unwrap()
            .contains("{\"kinds\": [...]}")
    );
}

#[test]
fn an_approved_answer_must_pass_and_a_revised_one_is_taken_as_it_is() {
    let submit = |answer: serde_json::Value| check(json!({"submission": answer.to_string()}));
    let good = hero(json!({"width": 8, "height": 8}));
    let bad = hero(json!({}));
    assert_eq!(
        submit(json!({"verdict": "approve", "kinds": [good], "findings": []})),
        json!({"ok": true})
    );
    let refused = submit(json!({"verdict": "approve", "kinds": [bad.clone()], "findings": []}));
    assert_eq!(refused["ok"], false);
    assert!(refused["reason"].as_str().unwrap().contains("/spec/width"));
    let found = json!([{"kind": "hero", "problem": "p", "fix": "f"}]);
    let mixed = submit(json!({"verdict": "approve", "kinds": [], "findings": found}));
    assert!(mixed["reason"].as_str().unwrap().contains("no findings"));
    assert_eq!(
        submit(json!({"verdict": "revise", "kinds": [bad], "findings": found})),
        json!({"ok": true})
    );
    let junk = check(json!({"submission": "not json"}));
    assert_eq!(junk["ok"], false);
}
