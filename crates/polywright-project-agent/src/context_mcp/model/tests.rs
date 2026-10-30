//! The model designer's model is held to the kind design check.

use serde_json::json;

use super::check_model;

/// `check_model` on `args`, read as the tool reads them, with nothing
/// known to be short.
fn check(args: serde_json::Value) -> serde_json::Value {
    check_model(&serde_json::from_value(args).unwrap(), &[])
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
fn a_sound_longer_than_the_desk_s_ceiling_is_refused_at_its_seconds() {
    use polywright_core::capability::limits::Ceiling;
    let known = [Ceiling {
        mime: "audio/*".to_string(),
        purpose: Some("music".to_string()),
        seconds: 30.8,
    }];
    let track = |seconds: u32| {
        json!({"id": "track", "name": "Track", "description": "A level's theme music.",
               "parts": [{"name": "music", "accepts": "audio/*", "contract": "audio@1",
                          "spec": {"seconds": seconds}}]})
    };
    let check = |seconds: u32| {
        let args = json!({"model": {"kinds": [track(seconds)]}});
        check_model(&serde_json::from_value(args).unwrap(), &known)
    };
    let refused = check(60);
    assert_eq!(refused["ok"], false, "{refused}");
    assert!(
        refused["problems"][0]
            .as_str()
            .unwrap()
            .contains("/parts/0/spec/seconds")
    );
    assert_eq!(check(30), json!({"ok": true, "problems": [], "kinds": 1}));
    // The whole answer is held to it too.
    let args = json!({"submission": json!({"verdict": "approve", "kinds": [track(60)],
                                           "findings": []}).to_string()});
    let refused = check_model(&serde_json::from_value(args).unwrap(), &known);
    assert_eq!(refused["ok"], false);
    assert!(
        refused["reason"]
            .as_str()
            .unwrap()
            .contains("/spec/seconds")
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
