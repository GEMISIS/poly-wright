//! The form widgets a kind's fields schema asks for: a dropdown, a
//! multi-select, item pickers, a switch, and numbers with a slider.

use egui_kittest::kittest::Queryable;
use pipeui_core::payload::Payload;
use serde_json::json;

use super::*;
use crate::schema::{FieldKind, fields, remove, slider_step, slides, validate};

fn kind_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "role": {"type": "string", "enum": ["player", "enemy"], "title": "Role"},
            "traits": {"type": "array", "items": {"type": "string", "enum": ["fast", "tough"]}, "title": "Traits"},
            "spells": {"type": "array", "items": {"type": "string", "format": "ref:spell"}, "title": "Spells"},
            "mentor": {"type": "string", "format": "ref:character", "title": "Mentor"},
            "rival": {"type": "string", "format": "ref:rival", "title": "Rival"},
            "allies": {"type": "array", "items": {"type": "string", "format": "ref:rival"}, "title": "Allies"},
            "alive": {"type": "boolean", "title": "Alive"},
            "health": {"type": "integer", "minimum": 1, "maximum": 100, "format": "unit:hp", "title": "Health", "x-widget": "slider"},
            "luck": {"type": "number", "minimum": 0, "maximum": 1, "title": "Luck", "x-widget": "slider"},
            "speed": {"type": "number", "minimum": 0, "maximum": 10, "title": "Speed"},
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
        egui::vec2(800.0, 1600.0),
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
    assert_eq!(of("health").unit.as_deref(), Some("hp"));
    // Only a number that asks for a slider is one.
    assert!(of("health").slider && of("luck").slider);
    assert!(!of("speed").slider && !of("gold").slider && !of("role").slider);
    for (asked, low, high) in [
        (true, Some(0.0), None),
        (true, None, Some(5.0)),
        (true, Some(5.0), Some(5.0)),
        (false, Some(0.0), Some(5.0)),
    ] {
        assert!(!slides(asked, low, high));
    }
    assert!(slides(true, Some(0.0), Some(5.0)));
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
fn a_fractional_slider_steps_in_a_power_of_ten() {
    for (low, high, step) in [
        (0.0, 1.0, 0.01),
        (0.0, 10.0, 0.1),
        (0.0, 100.0, 1.0),
        (-1.0, 1.0, 0.01),
        (0.0, 0.5, 0.001),
    ] {
        assert!(
            (slider_step(low, high) - step).abs() < 1e-12,
            "{low}..{high}"
        );
    }
}

#[test]
fn a_value_is_removed_at_one_or_two_levels() {
    let mut value = json!({"a": 1, "b": {"c": 2, "d": 3}});
    remove(&mut value, "/a");
    remove(&mut value, "/b/c");
    remove(&mut value, "/missing/x");
    remove(&mut value, "/b/zzz");
    assert_eq!(value, json!({"b": {"d": 3}}));
    let mut scalar = json!(5);
    remove(&mut scalar, "/a");
    assert_eq!(scalar, json!(5));
}

#[test]
fn chips_and_items_are_checked() {
    let fields = fields(&kind_schema(), None);
    let bad = validate(
        &fields,
        &json!({"traits": ["fast", "slow"], "spells": [true], "mentor": false}),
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
    // An id keeps the type it was stored with.
    assert!(
        validate(
            &fields,
            &json!({"traits": "x", "spells": ["a", 2], "mentor": 7})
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
    // A dropdown for one item, with None to clear it: the key is removed,
    // never set to null.
    harness.get_by_label("Mentor").click();
    harness.run_ok();
    harness.get_by_label(crate::form::NONE).click();
    harness.run_ok();
    let events = take(&mut harness);
    assert!(events[0].2.get("mentor").is_none(), "{:?}", events[0].2);
    // An id keeps its type when it is picked.
    harness.get_by_label("Mentor").click();
    harness.run_ok();
    harness.get_by_label("7").click();
    harness.run_ok();
    let events = take(&mut harness);
    assert_eq!(events[0].2["mentor"], json!(7));
}

#[test]
fn an_id_no_item_has_is_shown_as_missing_and_kept() {
    let mut harness = kind_harness();
    apply(
        &mut harness,
        vec![value(
            "f",
            "value",
            Payload::json(&json!({"spells": ["gone"], "mentor": "ghost"})),
        )],
    );
    // Not None: the stored id, flagged.
    assert_eq!(
        harness.get_by_label("Mentor").value().as_deref(),
        Some("ghost (missing)")
    );
    harness.get_by_label("gone (missing)").click();
    harness.run_ok();
    let events = take(&mut harness);
    assert_eq!(events[0].2["spells"], json!([]));
    harness.get_by_label("Mentor").click();
    harness.run_ok();
    harness.get_by_label("mira").click();
    harness.run_ok();
    let events = take(&mut harness);
    assert_eq!(events[0].2["mentor"], json!("mira"));
}

#[test]
fn an_item_with_nothing_to_pick_from_is_typed_or_listed() {
    let mut harness = kind_harness();
    apply(
        &mut harness,
        vec![value(
            "f",
            "value",
            Payload::json(&json!({"rival": 4, "allies": ["a"]})),
        )],
    );
    let rival = harness.get_by_label("Rival");
    rival.focus();
    rival.type_text("2");
    harness.run_ok();
    let events = take(&mut harness);
    assert_eq!(events[0].2["rival"], json!("42"));
    // Many ids and no items: the list of texts editor, with Add.
    harness.get_by_label(crate::form::ADD).click();
    harness.run_ok();
    let events = take(&mut harness);
    assert_eq!(events.last().unwrap().2["allies"], json!(["a", ""]));
}

#[test]
fn a_switch_and_the_sliders_edit_their_values() {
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
    let mut harness = kind_harness();
    // An integer reads as "40", a fraction steps by hundredths, and a number
    // that did not ask for a slider stays a field.
    apply(
        &mut harness,
        vec![value(
            "f",
            "value",
            Payload::json(&json!({"health": 2, "luck": 0.5, "speed": 3})),
        )],
    );
    let shown = |harness: &Harness<'static, Bench>, label: &str| {
        harness
            .get_all_by_label(label)
            .find_map(|node| node.value())
            .unwrap()
    };
    assert_eq!(shown(&harness, "Health"), "2 hp");
    assert_eq!(shown(&harness, "Luck"), "0.50");
    assert_eq!(harness.get_by_label("Speed").value().as_deref(), Some("3"));
}

#[test]
fn the_items_port_updates_the_pickers_over_the_prop() {
    let mut harness = kind_harness();
    // A kind's items piped in replace its prop's; other kinds keep theirs.
    apply(
        &mut harness,
        vec![value(
            "f",
            "items",
            Payload::json(&json!({"spell": ["bolt"], "skip": 3})),
        )],
    );
    harness.get_by_label("bolt").click();
    harness.run_ok();
    let events = take(&mut harness);
    assert_eq!(events[0].2["spells"], json!(["bolt"]));
    assert!(harness.query_by_label("fireball").is_none());
    harness.get_by_label("Mentor").click();
    harness.run_ok();
    assert!(harness.query_by_label("mira").is_some());
}

#[test]
fn an_items_source_shows_names_and_picks_ids() {
    let mut harness = kind_harness();
    let source = |kind: &str, items: Value| {
        value(
            "f",
            "items",
            Payload::json(&json!({"kind": kind, "items": items})),
        )
    };
    apply(
        &mut harness,
        vec![source(
            "spell",
            json!([
                {"key": "spell/a", "id": "a", "fields": {"name": "Arc"}},
                {"id": "b", "title": "Bolt"},
                {"id": "c", "fields": {"name": ""}},
                {"fields": {"name": "no id"}}
            ]),
        )],
    );
    // Another kind's list joins; it does not replace the first.
    apply(
        &mut harness,
        vec![source(
            "character",
            json!([{"id": "z", "fields": {"title": "Zed"}}]),
        )],
    );
    harness.get_by_label("Arc").click();
    harness.run_ok();
    let events = take(&mut harness);
    assert_eq!(events[0].2["spells"], json!(["a"]));
    assert!(harness.query_by_label("Bolt").is_some());
    assert!(harness.query_by_label("c").is_some());
    assert!(harness.query_by_label("no id").is_none());
    harness.get_by_label("Mentor").click();
    harness.run_ok();
    harness.get_by_label("Zed").click();
    harness.run_ok();
    let events = take(&mut harness);
    assert_eq!(events[0].2["mentor"], json!("z"));
    // Not an object, or no kinds: nothing changes.
    apply(
        &mut harness,
        vec![value("f", "items", Payload::json(&json!([1])))],
    );
    apply(
        &mut harness,
        vec![value("f", "items", Payload::json(&json!({"x": 1})))],
    );
    assert!(harness.query_by_label("Bolt").is_some());
}
