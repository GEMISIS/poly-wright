//! The form element and its schema subset.

use egui_kittest::kittest::Queryable;
use pipeui_core::payload::Payload;
use pipeui_core::wellknown::{ERROR, FieldError};
use serde_json::json;

use super::*;
use crate::form::{
    ADD, CHANGED_ON_DISK, FormState, KEEP_MINE, NO_SCHEMA, RELOAD, REMOVE, SAVE, UNSUPPORTED,
};
use crate::schema::{FieldKind, fields, set, validate, without_secrets};

fn schema() -> Value {
    json!({
        "type": "object",
        "required": ["name", "region"],
        "properties": {
            "name": {"type": "string", "title": "Name", "minLength": 2, "maxLength": 8},
            "region": {"enum": ["us", "eu"], "description": "Where it runs"},
            "workers": {"type": "integer", "minimum": 1, "maximum": 4},
            "ratio": {"type": "number"},
            "watch": {"type": "boolean"},
            "tags": {"type": "array", "items": {"type": "string"}},
            "token": {"type": "string", "format": "password"},
            "db": {"type": "object", "properties": {
                "host": {"type": "string"},
                "password": {"type": "string", "writeOnly": true},
                "deep": {"type": "object"}
            }},
            "blob": {"type": "array", "items": {"type": "object"}}
        }
    })
}

fn form_compiled() -> Compiled {
    compiled_doc(
        json!({"pipeui": 1, "id": "t", "title": "T", "schemas": {"cfg": schema()},
        "ui": {"kind": "form", "id": "f", "schema": "cfg", "submit_label": "Deploy",
            "fields": {"watch": {"label": "Watch files", "help": "Rebuild on save"}, "db.host": {"secret": true}}}}),
    )
}

fn form_harness() -> Harness<'static, Bench> {
    // Tall enough for every field and the action under them.
    sized(
        PanelView::new(&form_compiled()),
        StandaloneHost::default(),
        egui::vec2(800.0, 900.0),
    )
}

#[test]
fn a_form_edits_validates_and_submits() {
    let mut harness = form_harness();
    apply(
        &mut harness,
        vec![value(
            "f",
            "value",
            Payload::json(&json!({"name": "x", "region": "us", "tags": ["a"]})),
        )],
    );
    assert_eq!(harness.get_all_by_label(UNSUPPORTED).count(), 2);
    harness.get_by_label("Rebuild on save");
    harness.get_by_label("Where it runs");
    harness.get_by_label("Deploy").click();
    harness.run_ok();
    harness.get_by_label("Name needs at least 2 characters");
    assert!(take(&mut harness).is_empty());
    let name = harness.get_by_label("Name");
    name.focus();
    name.type_text("yz");
    harness.run_ok();
    let events = take(&mut harness);
    assert_eq!(
        events[0],
        ev(
            "f",
            "draft",
            json!({"name": "xyz", "region": "us", "tags": ["a"]})
        )
    );
    assert_eq!(events[1], ev("f", "dirty", json!(true)));
    harness.get_by_label("Watch files").click();
    harness.run_ok();
    harness
        .get_all_by_label("Workers")
        .next()
        .unwrap()
        .set_value_accesskit(3.0);
    harness.run_ok();
    harness.get_by_label("Ratio").set_value_accesskit(0.5);
    harness.run_ok();
    harness.get_by_label(ADD).click();
    harness.run_ok();
    harness.get_by_label("Tags 2").focus();
    harness.get_by_label("Tags 2").type_text("b");
    harness.run_ok();
    harness.get_all_by_label(REMOVE).next().unwrap().click();
    harness.run_ok();
    harness.get_by_label("Region").click();
    harness.run_ok();
    harness.get_by_label("eu").click();
    harness.run_ok();
    take(&mut harness);
    harness.get_by_label("Deploy").click();
    harness.run_ok();
    let events = take(&mut harness);
    assert_eq!(
        events,
        [
            ev(
                "f",
                "submit",
                json!({"name": "xyz", "region": "eu", "watch": true, "workers": 3, "ratio": 0.5, "tags": ["b"]})
            ),
            ev("f", "dirty", json!(false)),
        ]
    );
}

#[test]
fn a_conflict_offers_reload_and_keep_mine() {
    let mut harness = form_harness();
    apply(
        &mut harness,
        vec![value(
            "f",
            "value",
            Payload::json(&json!({"name": "abc", "Region": "us"})),
        )],
    );
    harness.get_by_label("Name").focus();
    harness.get_by_label("Name").type_text("d");
    harness.run_ok();
    take(&mut harness);
    // A new value while dirty doesn't replace the edits.
    apply(
        &mut harness,
        vec![value(
            "f",
            "value",
            Payload::json(&json!({"name": "theirs", "region": "eu"})),
        )],
    );
    assert_eq!(
        harness.get_by_label("Name").value().as_deref(),
        Some("abcd")
    );
    apply(
        &mut harness,
        vec![value(
            "f",
            "conflict",
            Payload::json(&json!({"name": "theirs"})),
        )],
    );
    harness.get_by_label(CHANGED_ON_DISK);
    harness.get_by_label(KEEP_MINE).click();
    harness.run_ok();
    assert!(harness.query_by_label(CHANGED_ON_DISK).is_none());
    apply(
        &mut harness,
        vec![value(
            "f",
            "conflict",
            Payload::json(&json!({"name": "again"})),
        )],
    );
    harness.get_by_label(RELOAD).click();
    harness.run_ok();
    assert_eq!(take(&mut harness), [ev("f", "dirty", json!(false))]);
    assert_eq!(
        harness.get_by_label("Name").value().as_deref(),
        Some("theirs")
    );
    // Clean now: the next value replaces the fields.
    apply(
        &mut harness,
        vec![value(
            "f",
            "value",
            Payload::json(&json!({"name": "next", "region": "eu"})),
        )],
    );
    assert_eq!(
        harness.get_by_label("Name").value().as_deref(),
        Some("next")
    );
}

#[test]
fn reload_without_a_value_empties_the_form() {
    let mut harness = form_harness();
    harness.get_by_label("Name").focus();
    harness.get_by_label("Name").type_text("mine");
    harness.run_ok();
    apply(
        &mut harness,
        vec![value("f", "conflict", Payload::text("changed"))],
    );
    harness.get_by_label(RELOAD).click();
    harness.run_ok();
    assert_eq!(harness.get_by_label("Name").value().as_deref(), Some(""));
}

#[test]
fn reported_errors_show_on_fields_and_drafts_save_without_secrets() {
    let mut harness = form_harness();
    let errors = json!({"message": "Deploy failed", "errors": [{"pointer": "/region", "message": "Region is closed"}]});
    apply(
        &mut harness,
        vec![value("f", "errors", typed(ERROR, &errors.to_string()))],
    );
    harness.get_by_label("Deploy failed");
    harness.get_by_label("Region is closed");
    harness.get_by_label("Token").focus();
    harness.get_by_label("Token").type_text("secret");
    harness.run_ok();
    harness.get_by_label("Host").focus();
    harness.get_by_label("Host").type_text("h");
    harness.run_ok();
    harness.get_by_label("Password").focus();
    harness.get_by_label("Password").type_text("p");
    harness.run_ok();
    let saved = harness.state().view.ui_state();
    assert_eq!(saved.elements["f"].forms[""], json!({"db": {}}));
    let mut restored = PanelView::new(&form_compiled());
    restored.restore(saved);
    assert_eq!(
        restored.ui_state().elements["f"].forms.get(""),
        Some(&json!({"db": {}}))
    );
}

#[test]
fn a_form_without_a_schema_says_so() {
    let mut harness = harness(json!({"kind": "column", "children": [
        {"kind": "form", "id": "a", "schema": "missing"},
        {"kind": "form", "id": "none"},
        {"kind": "form", "id": "b", "schema": {"type": "object", "properties": {"x": {"type": "string"}}}}
    ]}));
    assert_eq!(harness.get_all_by_label(NO_SCHEMA).count(), 2);
    harness.get_by_label(SAVE).click();
    harness.run_ok();
    assert_eq!(take(&mut harness), [ev("b", "submit", json!({}))]);
}

#[test]
fn schema_fields_and_validation() {
    let fields = fields(&schema(), None);
    let tags = fields.iter().find(|field| field.key == "tags").unwrap();
    assert_eq!(tags.kind, FieldKind::Strings);
    assert!(
        fields
            .iter()
            .any(|field| field.key == "token" && field.secret)
    );
    let value = json!({"name": "a-very-long-name", "region": "mars", "workers": 1.5, "ratio": "x", "db": {"host": 1}});
    let messages: Vec<String> = validate(&fields, &value)
        .into_iter()
        .map(|error| error.message)
        .collect();
    assert!(messages.contains(&"Name takes at most 8 characters".to_owned()));
    assert!(messages.contains(&"Region must be one of the choices".to_owned()));
    assert!(messages.contains(&"Workers must be a whole number".to_owned()));
    assert!(messages.contains(&"Ratio must be a number".to_owned()));
    let bounds = validate(
        &fields,
        &json!({"name": "ok", "region": "us", "workers": 9}),
    );
    assert_eq!(
        bounds,
        [FieldError {
            pointer: "/workers".into(),
            message: "Workers must be at most 4".into()
        }]
    );
    let low = validate(&fields, &json!({"name": "", "region": "us", "workers": 0}));
    assert_eq!(low.len(), 2);
    let missing = validate(&fields, &json!({"region": null}));
    assert_eq!(missing.len(), 2);
    let mut root = Value::Null;
    set(&mut root, "/a/b", json!(1));
    set(&mut root, "/a/c", json!(2));
    assert_eq!(root, json!({"a": {"b": 1, "c": 2}}));
    let mut scalar = json!({"a": 3});
    set(&mut scalar, "/a/b", json!(1));
    assert_eq!(scalar, json!({"a": {"b": 1}}));
    assert_eq!(without_secrets(&fields, &json!(5)), json!(5));
    assert_eq!(
        without_secrets(&fields, &json!({"db": 1})),
        json!({"db": 1})
    );
    let mut state = FormState::restored(json!({"a": 1}));
    state.received_value();
    assert_eq!(state.saved(), Some(json!({"a": 1})));
    state.dirty = false;
    state.received_value();
    assert_eq!(state.saved(), None);
}

#[test]
fn prose_properties_are_multiline_and_enter_adds_a_line() {
    let schema = json!({"type": "object", "properties": {
        "title": {"type": "string"},
        "story": {"type": "string", "format": "textarea"},
        "notes": {"type": "string", "x-multiline": true},
        "synopsis": {"type": "string", "maxLength": 500},
        "code": {"type": "string", "maxLength": 200}
    }});
    let multiline: Vec<(String, bool)> = fields(&schema, None)
        .into_iter()
        .map(|field| (field.key, field.multiline))
        .collect();
    assert_eq!(
        multiline,
        [
            ("code".to_string(), false),
            ("notes".to_string(), true),
            ("story".to_string(), true),
            ("synopsis".to_string(), true),
            ("title".to_string(), false),
        ]
    );

    let compiled = compiled_doc(
        json!({"pipeui": 1, "id": "t", "title": "T", "schemas": {"cfg": schema},
        "ui": {"kind": "form", "id": "f", "schema": "cfg"}}),
    );
    let mut harness = bench(PanelView::new(&compiled), StandaloneHost::default());
    apply(
        &mut harness,
        vec![value("f", "value", Payload::json(&json!({})))],
    );
    let role = egui::accesskit::Role::MultilineTextInput;
    assert_eq!(harness.get_all_by_role(role).count(), 3);
    let story = harness.get_by_label("Story");
    story.focus();
    story.type_text("one");
    harness.run_ok();
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
    harness.get_by_label("Story").type_text("two");
    harness.run_ok();
    assert_eq!(
        harness.get_by_label("Story").value().as_deref(),
        Some("one\ntwo")
    );
}
