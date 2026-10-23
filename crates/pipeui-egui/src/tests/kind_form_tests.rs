//! The form widgets a kind's fields schema asks for: a dropdown, a
//! multi-select, item pickers, a switch, and numbers with a slider.

use egui_kittest::kittest::Queryable;
use pipeui_core::payload::Payload;
use serde_json::json;

use super::*;
use crate::schema::{FieldKind, fields, slides, validate};

fn kind_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "role": {"type": "string", "enum": ["player", "enemy"], "title": "Role"},
            "traits": {"type": "array", "items": {"type": "string", "enum": ["fast", "tough"]}, "title": "Traits"},
            "spells": {"type": "array", "items": {"type": "string", "format": "ref:spell"}, "title": "Spells"},
            "mentor": {"type": "string", "format": "ref:character", "title": "Mentor"},
            "rival": {"type": "string", "format": "ref:rival", "title": "Rival"},
            "alive": {"type": "boolean", "title": "Alive"},
            "health": {"type": "integer", "minimum": 1, "maximum": 100, "format": "unit:hp", "title": "Health"},
            "gold": {"type": "integer", "minimum": 0, "maximum": 100000, "title": "Gold"}
        }
    })
}

fn kind_harness() -> Harness<'static, Bench> {
    let compiled = compiled_doc(
        json!({"pipeui": 1, "id": "t", "title": "T", "schemas": {"kind": kind_schema()},
        "ui": {"kind": "form", "id": "f", "schema": "kind",
            "items": {"spell": ["fireball", "frost"], "character": ["mira", 7]}}}),
    );
    sized(
        PanelView::new(&compiled),
        StandaloneHost::default(),
        egui::vec2(800.0, 1400.0),
    )
}

#[test]
fn a_schema_shape_picks_its_widget() {
    let fields = fields(&kind_schema(), None);
    let of = |key: &str| fields.iter().find(|field| field.key == key).unwrap();
    assert_eq!(
        of("role").kind,
        FieldKind::Choice(vec![json!("player"), json!("enemy")])
    );
    assert_eq!(
        of("traits").kind,
        FieldKind::Chips(vec![json!("fast"), json!("tough")])
    );
    assert_eq!(
        of("spells").kind,
        FieldKind::Item {
            kind: "spell".into(),
            many: true
        }
    );
    assert_eq!(
        of("mentor").kind,
        FieldKind::Item {
            kind: "character".into(),
            many: false
        }
    );
    assert_eq!(of("alive").kind, FieldKind::Bool);
    assert!(of("health").slider);
    assert_eq!(of("health").unit.as_deref(), Some("hp"));
    // A range too wide for a slider, no range, or an empty one stays a field.
    assert!(!of("gold").slider);
    assert!(!of("role").slider);
    for (low, high) in [(Some(0.0), None), (None, Some(5.0)), (Some(5.0), Some(5.0))] {
        assert!(!slides(low, high));
    }
    // A format is a ref only when it says so, and only on a string or a
    // list of them.
    let plain = json!({"type": "object", "properties": {
        "a": {"type": "string", "format": "email"},
        "b": {"type": "array", "items": {"type": "string", "format": "date"}},
        "c": {"type": "number", "format": "ref:spell"},
        "d": {"type": "array", "items": {"type": "string"}},
        "e": {"type": "string", "format": 3},
    }});
    let kinds: Vec<FieldKind> = fields_of(&plain);
    assert_eq!(
        kinds,
        [
            FieldKind::Text,
            FieldKind::Strings,
            FieldKind::Number,
            FieldKind::Strings,
            FieldKind::Text
        ]
    );
}

fn fields_of(schema: &Value) -> Vec<FieldKind> {
    fields(schema, None)
        .into_iter()
        .map(|field| field.kind)
        .collect()
}

#[test]
fn chips_and_items_are_checked() {
    let fields = fields(&kind_schema(), None);
    let bad = validate(
        &fields,
        &json!({"traits": ["fast", "slow"], "spells": [1], "mentor": 3}),
    );
    let messages: Vec<String> = bad.into_iter().map(|error| error.message).collect();
    assert_eq!(
        messages,
        [
            "Mentor must name an item",
            "Spells must name an item",
            "Traits has a value that is not one of the choices",
        ]
    );
    assert!(
        validate(
            &fields,
            &json!({"traits": "x", "spells": ["a"], "mentor": "m"})
        )
        .is_empty()
    );
}

#[test]
fn chips_and_item_pickers_edit_their_values() {
    let mut harness = kind_harness();
    apply(
        &mut harness,
        vec![value(
            "f",
            "value",
            Payload::json(&json!({"traits": ["other"], "spells": ["frost"], "mentor": "mira"})),
        )],
    );
    // A chip lights a choice; a value the options lack is kept.
    harness.get_by_label("fast").click();
    harness.run_ok();
    let events = take(&mut harness);
    assert_eq!(events[0].2["traits"], json!(["other", "fast"]));
    harness.get_by_label("fast").click();
    harness.run_ok();
    let events = take(&mut harness);
    assert_eq!(events[0].2["traits"], json!(["other"]));
    // Chips for a list of items.
    harness.get_by_label("fireball").click();
    harness.run_ok();
    let events = take(&mut harness);
    assert_eq!(events[0].2["spells"], json!(["fireball", "frost"]));
    // A dropdown for one item, with None to clear it.
    harness.get_by_label("Mentor").click();
    harness.run_ok();
    harness.get_by_label(crate::form::NONE).click();
    harness.run_ok();
    let events = take(&mut harness);
    assert!(events[0].2["mentor"].is_null());
    harness.get_by_label("Mentor").click();
    harness.run_ok();
    harness.get_by_label("7").click();
    harness.run_ok();
    let events = take(&mut harness);
    assert_eq!(events[0].2["mentor"], json!("7"));
}

#[test]
fn an_item_with_nothing_to_pick_from_is_typed() {
    let mut harness = kind_harness();
    let rival = harness.get_by_label("Rival");
    rival.focus();
    rival.type_text("zed");
    harness.run_ok();
    let events = take(&mut harness);
    assert_eq!(events[0].2["rival"], json!("zed"));
}

#[test]
fn a_switch_and_a_slider_edit_their_values() {
    let mut harness = kind_harness();
    harness.get_by_label("Alive").click();
    harness.run_ok();
    let events = take(&mut harness);
    assert_eq!(events[0].2["alive"], json!(true));
    harness
        .get_all_by_label("Health")
        .next()
        .unwrap()
        .set_value_accesskit(40.0);
    harness.run_ok();
    let events = take(&mut harness);
    assert_eq!(events.last().unwrap().2["health"], json!(40));
}
