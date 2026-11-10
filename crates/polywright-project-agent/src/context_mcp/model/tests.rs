//! The model designer's model is held to the kind design check.

use serde_json::json;

use super::check_model;

/// `check_model` on `args`, read as the tool reads them, with nothing
/// known to be short.
fn check(args: serde_json::Value) -> serde_json::Value {
    check_model(&serde_json::from_value(args).unwrap(), &[], &[])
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
fn a_sound_longer_than_the_desk_s_ceiling_joined_is_refused_at_its_seconds() {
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
        check_model(&serde_json::from_value(args).unwrap(), &known, &[])
    };
    // Ten segments of 30.8 s make 308 s: past that, refused.
    let refused = check(400);
    assert_eq!(refused["ok"], false, "{refused}");
    assert!(
        refused["problems"][0]
            .as_str()
            .unwrap()
            .contains("/parts/0/spec/seconds")
    );
    assert_eq!(check(30), json!({"ok": true, "problems": [], "kinds": 1}));
    assert_eq!(check(60), json!({"ok": true, "problems": [], "kinds": 1}));
    // The whole answer is held to it too.
    let args = json!({"submission": json!({"verdict": "approve", "kinds": [track(400)],
                                           "findings": []}).to_string()});
    let refused = check_model(&serde_json::from_value(args).unwrap(), &known, &[]);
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

#[test]
fn kinds_added_to_a_project_are_checked_beside_its_own() {
    let kept = [polywright_core::kind::KindDef {
        id: polywright_core::kind::KindId::new("tileset").unwrap(),
        name: "Tile set".to_string(),
        description: String::new(),
        extends: None,
        fields: None,
        parts: Vec::new(),
        refs: Vec::new(),
        layout: None,
        identity: Vec::new(),
        policy: Default::default(),
        internal: false,
    }];
    let level = json!({"id": "level", "name": "Level",
                       "refs": [{"name": "tiles", "kind": "tileset"}]});
    let model = |kinds: serde_json::Value| -> super::CheckModel {
        serde_json::from_value(json!({"model": {"kinds": kinds}})).unwrap()
    };
    // A new kind may link to one the project keeps.
    let beside = check_model(&model(json!([level])), &[], &kept);
    assert_eq!(beside, json!({"ok": true, "problems": [], "kinds": 1}));
    // Alone, the link has nothing to reach.
    assert_eq!(check_model(&model(json!([level])), &[], &[])["ok"], false);
    // A kind the project keeps is never designed again.
    let again = json!([{"id": "tileset", "name": "Tiles"}]);
    let again = check_model(&model(again), &[], &kept);
    assert!(
        again["problems"][0]
            .as_str()
            .unwrap()
            .contains("one the project keeps already"),
        "{again}"
    );
    // And the whole answer is checked beside them too.
    let answer = json!({"verdict": "approve", "kinds": [level], "findings": []});
    let args = json!({"submission": answer.to_string()});
    let submitted = check_model(&serde_json::from_value(args).unwrap(), &[], &kept);
    assert_eq!(submitted, json!({"ok": true}));
}
