//! Panel polish: text says what an object holds rather than its JSON, panel
//! text can be selected and table cells copied, a collapsible card has a
//! chevron, and a form lists its fields in the schema's order, labelled
//! from their names, starting at their defaults and never below their
//! least.

use egui_kittest::kittest::Queryable;
use pipeui_core::payload::Payload;
use serde_json::json;

use super::*;
use crate::decode::{spoken, summary};
use crate::schema::{apply_defaults, fields, humanize};

#[test]
fn text_says_an_object_s_text_in_its_level_never_its_json() {
    let mut harness = harness(json!({"kind": "column", "children": [
        {"kind": "text", "id": "a", "style": "caption"},
        {"kind": "text", "id": "b"},
        {"kind": "text", "id": "c"},
        {"kind": "text", "id": "d"}
    ]}));
    let object = |value: serde_json::Value| Payload::json(&value);
    apply(
        &mut harness,
        vec![
            value(
                "a",
                "value",
                object(json!({"level": "pending", "text": "Started Compose sound"})),
            ),
            value(
                "b",
                "value",
                object(json!({"level": "error", "text": "It broke"})),
            ),
            value("c", "value", object(json!({"text": "No level"}))),
            value(
                "d",
                "value",
                object(
                    json!({"name": "Mira", "tags": ["a", "b"], "deep": {"x": 1}, "n": 3, "on": true, "max_hp": 9}),
                ),
            ),
        ],
    );
    harness.get_by_label("Started Compose sound");
    harness.get_by_label("It broke");
    harness.get_by_label("No level");
    harness.get_by_label("deep: ..., max hp: 9, n: 3, name: Mira, on: true, tags: a, b");
    assert!(harness.query_by_label_contains("{").is_none());
}

#[test]
fn what_a_text_says_of_a_payload() {
    let json = |value: serde_json::Value| Payload::json(&value);
    assert_eq!(spoken(&Payload::text("plain")), ("plain".to_owned(), None));
    assert_eq!(spoken(&json(json!("quoted"))), ("quoted".to_owned(), None));
    assert_eq!(spoken(&json(json!(4))), ("4".to_owned(), None));
    let said = spoken(&json(json!({"text": "ok", "level": "ok"})));
    assert_eq!(said.1, Some(pipeui_core::wellknown::Level::Ok));
    assert_eq!(spoken(&json(json!({"text": "t", "level": 3}))).1, None);
    assert_eq!(summary(&serde_json::Map::new()), "");
}

#[test]
fn a_panel_s_text_is_selectable_whatever_the_host_says() {
    let mut harness = harness(json!({"kind": "text", "text": "Copy me"}));
    harness
        .ctx
        .all_styles_mut(|style| style.interaction.selectable_labels = false);
    harness.run_ok();
    // The panel's text is selectable while it draws; the host's setting
    // comes back after.
    assert!(!harness.ctx.global_style().interaction.selectable_labels);
    harness.get_by_label("Copy me");
}

#[test]
fn a_cell_under_the_pointer_copies_its_text() {
    let mut harness = harness(json!({"kind": "table", "id": "t"}));
    let rows = json!({"columns": [{"key": "name", "label": "Name"}], "rows": [{"name": "Mira"}]});
    apply(
        &mut harness,
        vec![value("t", "value", Payload::json(&rows))],
    );
    harness.get_by_label("Mira").hover();
    harness.run_ok();
    harness.event(egui::Event::Copy);
    harness.step();
    let copied = harness
        .output()
        .platform_output
        .commands
        .iter()
        .any(|command| *command == egui::OutputCommand::CopyText("Mira".to_owned()));
    assert!(copied);
}

#[test]
fn a_collapsible_card_has_a_chevron_not_a_sign() {
    let mut harness = harness(json!({"kind": "card", "id": "c", "title": "Level",
        "collapsible": true, "children": [{"kind": "text", "text": "Inside"}]}));
    harness.get_by_label("Level");
    assert!(harness.query_by_label_contains("- Level").is_none());
    harness.get_by_label("Level").click();
    harness.run_ok();
    assert!(harness.query_by_label("Inside").is_none());
}

#[test]
fn fields_keep_the_schema_s_order_and_read_from_their_names() {
    let schema = json!({"type": "object",
    "x-order": ["name", "role", "missing", "name"],
    "required": ["speed", "role", "ghost"],
    "properties": {
        "description": {"type": "string"}, "health": {"type": "integer"},
        "movementSpeed": {"type": "number", "title": "Move rate"},
        "name": {"type": "string"}, "role": {"type": "string"},
        "speed": {"type": "number", "minimum": 1, "default": 3}
    }});
    let keys: Vec<String> = fields(&schema, None).into_iter().map(|f| f.key).collect();
    assert_eq!(
        keys,
        [
            "name",
            "role",
            "speed",
            "description",
            "health",
            "movementSpeed"
        ]
    );
    let labels: Vec<String> = fields(&schema, None).into_iter().map(|f| f.label).collect();
    assert_eq!(labels[3], "Description");
    assert_eq!(labels[5], "Move rate");
    for (key, label) in [
        ("story_purpose", "Story purpose"),
        ("movementSpeed", "Movement speed"),
        ("max-hp", "Max hp"),
        ("HP", "HP"),
        ("", ""),
    ] {
        assert_eq!(humanize(key), label);
    }
}

#[test]
fn a_new_value_starts_at_the_schema_s_defaults() {
    let schema = json!({"type": "object", "properties": {
        "speed": {"type": "number", "default": 3},
        "name": {"type": "string", "default": "Hero"},
        "stats": {"type": "object", "properties": {"hp": {"type": "integer", "default": 10}}},
        "gear": {"type": "object", "default": {"hp": 1},
                 "properties": {"hp": {"type": "integer", "default": 7}, "ac": {"type": "integer"}}}
    }});
    let all = fields(&schema, None);
    let mut value = json!({"name": null, "stats": {"hp": 2}});
    apply_defaults(&all, &mut value);
    assert_eq!(
        value,
        json!({"speed": 3, "name": "Hero", "stats": {"hp": 2}, "gear": {"hp": 1}})
    );
}

#[test]
fn a_number_is_never_shown_below_its_minimum() {
    let schema = json!({"type": "object", "properties": {
        "speed": {"type": "number", "minimum": 2, "maximum": 5},
        "gap": {"type": "number", "minimum": 5, "maximum": 1}
    }});
    let mut harness = harness(json!({"kind": "form", "id": "f", "schema": schema}));
    apply(
        &mut harness,
        vec![value(
            "f",
            "value",
            Payload::json(&json!({"speed": 0, "gap": 9})),
        )],
    );
    assert_eq!(
        harness
            .get_all_by_label("Speed")
            .find_map(|node| node.value())
            .as_deref(),
        Some("2.00")
    );
    assert_eq!(harness.get_by_label("Gap").value().as_deref(), Some("5"));
}
