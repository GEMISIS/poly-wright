//! Input elements through the raw controls: button, text_input, number,
//! toggle, select; and the theme.

use egui_kittest::kittest::Queryable;
use pipeui_core::payload::Payload;
use pipeui_core::wellknown::{Level, RUN};
use serde_json::json;

use super::*;
use crate::controls::{CANCEL, CONFIRM};

#[test]
fn buttons_click_and_follow_their_ports() {
    let mut harness = harness(json!({"kind": "row", "children": [
        {"kind": "button", "id": "run", "label": "Run", "style": "primary"},
        {"kind": "button", "id": "del", "label": "Delete", "style": "danger", "icon": "trash"},
        {"kind": "button", "id": "off", "label": "Off", "disabled": true, "style": "plain"},
        {"kind": "button", "label": "Nameless"}
    ]}));
    harness.get_by_label("Run").click();
    harness.run_ok();
    harness.get_by_label("Off").click();
    harness.run_ok();
    harness.get_by_label("Nameless").click();
    harness.run_ok();
    assert_eq!(
        take(&mut harness),
        [ev("run", "click", pointer("click", None))]
    );
    apply(
        &mut harness,
        vec![
            value("run", "label", Payload::text("Rerun")),
            value("run", "busy", typed(RUN, r#"{"state": "running"}"#)),
            value("off", "disabled", Payload::json(&json!(false))),
        ],
    );
    harness.get_by_label("Rerun ...").click();
    harness.run_ok();
    harness.get_by_label("Off").click();
    harness.run_ok();
    assert_eq!(
        take(&mut harness),
        [ev("off", "click", pointer("click", None))]
    );
}

#[test]
fn a_confirm_popover_asks_first() {
    let mut harness = harness(
        json!({"kind": "button", "id": "wipe", "label": "Wipe", "confirm": "Really wipe?"}),
    );
    harness.get_by_label("Wipe").click();
    harness.run_ok();
    harness.get_by_label("Really wipe?");
    harness.get_by_label(CANCEL).click();
    harness.run_ok();
    assert!(harness.query_by_label("Really wipe?").is_none());
    assert!(take(&mut harness).is_empty());
    harness.get_by_label("Wipe").click();
    harness.run_ok();
    harness.get_by_label(CONFIRM).click();
    harness.run_ok();
    assert_eq!(
        take(&mut harness),
        [ev("wipe", "click", pointer("click", None))]
    );
}

#[test]
fn text_inputs_emit_drafts_and_values() {
    let mut harness = harness(json!({"kind": "column", "children": [
        {"kind": "text_input", "id": "name", "label": "Name", "placeholder": "who", "max_length": 5},
        {"kind": "text_input", "id": "token", "label": "Token", "secret": true},
        {"kind": "text_input", "id": "notes", "label": "Notes", "multiline": true}
    ]}));
    let name = harness.get_by_label("Name");
    name.focus();
    name.type_text("abcdefg");
    harness.run_ok();
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
    let events = take(&mut harness);
    assert_eq!(events.first(), Some(&ev("name", "draft", json!("abcde"))));
    assert_eq!(events.last(), Some(&ev("name", "value", json!("abcde"))));
    harness.get_by_label("Token").focus();
    harness.get_by_label("Token").type_text("s3");
    harness.run_ok();
    let saved = harness.state().view.ui_state();
    assert_eq!(saved.elements["name"].draft.as_deref(), Some("abcde"));
    assert_eq!(saved.elements.get("token"), None);
    apply(
        &mut harness,
        vec![value("name", "value", Payload::text("set"))],
    );
    assert_eq!(harness.get_by_label("Name").value().as_deref(), Some("set"));
}

#[test]
fn numbers_and_sliders_emit_values() {
    let mut harness = harness(json!({"kind": "column", "children": [
        {"kind": "number", "id": "n", "label": "Workers", "min": 1, "max": 16, "unit": "x"},
        {"kind": "number", "id": "s", "label": "Level", "min": 0, "max": 10, "step": 2, "slider": true},
        {"kind": "number", "id": "free", "label": "Free"},
        {"kind": "number", "id": "steady", "label": "Steady", "min": 0, "max": 1, "slider": true}
    ]}));
    let spin = egui::accesskit::Role::SpinButton;
    harness
        .get_all_by_role(spin)
        .next()
        .unwrap()
        .set_value_accesskit(4.0);
    harness.run_ok();
    harness
        .get_all_by_role(egui::accesskit::Role::Slider)
        .next()
        .unwrap()
        .set_value_accesskit(6.0);
    harness.run_ok();
    harness
        .get_all_by_role(spin)
        .nth(2)
        .unwrap()
        .set_value_accesskit(2.5);
    harness.run_ok();
    assert_eq!(
        take(&mut harness),
        [
            ev("n", "value", json!(4)),
            ev("s", "value", json!(6)),
            ev("free", "value", json!(2.5))
        ]
    );
    assert_eq!(
        harness.state().view.ui_state().elements["s"].number,
        Some(6.0)
    );
    apply(
        &mut harness,
        vec![value("n", "value", Payload::json(&json!(9)))],
    );
    assert_eq!(harness.state().view.ui_state().elements.get("n"), None);
    assert_eq!(number_json(1e16), json!(1e16));
}

#[test]
fn toggles_flip() {
    let mut harness = harness(json!({"kind": "toggle", "id": "w", "label": "Watch"}));
    harness.get_by_label("Watch").click();
    harness.run_ok();
    assert_eq!(take(&mut harness), [ev("w", "value", json!(true))]);
    apply(
        &mut harness,
        vec![value("w", "value", Payload::json(&json!(false)))],
    );
    harness.get_by_label("Watch").click();
    harness.run_ok();
    assert_eq!(take(&mut harness), [ev("w", "value", json!(true))]);
}

#[test]
fn selects_pick_options() {
    let mut harness = harness(json!({"kind": "column", "children": [
        {"kind": "select", "id": "r", "label": "Region", "options": ["us", {"value": 2, "label": "Two"}, {"value": "eu"}]},
        {"kind": "select", "id": "p", "label": "Port"},
        {"kind": "select", "id": "unlabelled", "options": ["x"]}
    ]}));
    harness.get_by_label(crate::controls::CHOICE);
    harness.get_by_label("Region").click();
    harness.run_ok();
    harness.get_by_label("Two").click();
    harness.run_ok();
    assert_eq!(take(&mut harness), [ev("r", "value", json!(2))]);
    harness.get_by_label("Region").click();
    harness.run_ok();
    harness.get_by_label("Two").click();
    harness.run_ok();
    assert!(take(&mut harness).is_empty());
    apply(
        &mut harness,
        vec![
            value("p", "options", Payload::json(&json!(["a", "b"]))),
            value("p", "value", Payload::json(&json!("b"))),
            value("r", "value", Payload::json(&json!("eu"))),
        ],
    );
    harness.get_by_label("Port").click();
    harness.run_ok();
    harness.get_by_label("a").click();
    harness.run_ok();
    assert_eq!(take(&mut harness), [ev("p", "value", json!("a"))]);
    assert_eq!(options_of(None), Vec::<(Value, String)>::new());
}

#[test]
fn a_select_in_a_row_sits_beside_its_label_and_above_it_elsewhere() {
    let harness = harness(json!({"kind": "column", "children": [
        {"kind": "row", "children": [
            {"kind": "text", "text": "Cuts"},
            {"kind": "select", "id": "which", "label": "Cut", "options": ["a"]}
        ]},
        {"kind": "select", "id": "alone", "label": "Region", "options": ["us"]}
    ]}));
    let (cut, cuts) = (harness.get_by_label("Cut"), harness.get_by_label("Cuts"));
    // In the row: the label is left of its dropdown, on the row's line.
    let label = harness.get_all_by_label("Cut").next().unwrap().rect();
    assert!((label.center().y - cuts.rect().center().y).abs() < 8.0);
    assert!(cut.rect().left() >= label.left());
    // Alone: the label is above the dropdown.
    let region = harness.get_by_label("Region").rect();
    assert!(region.top() > cuts.rect().bottom());
}

#[test]
fn themes_have_levels_and_series() {
    assert_eq!(StandaloneHost::new(Theme::light()).theme, Theme::light());
    let dark = Theme::default();
    assert_eq!(dark, Theme::for_visuals(&egui::Visuals::dark()));
    let light = Theme::for_visuals(&egui::Visuals::light());
    assert_eq!(light, Theme::light());
    for level in [
        Level::Ok,
        Level::Info,
        Level::Warn,
        Level::Error,
        Level::Pending,
        Level::Unknown,
    ] {
        assert_ne!(dark.level(level), egui::Color32::TRANSPARENT);
    }
    assert_eq!(dark.series(6), dark.series(0));
    let none = Theme {
        series: Vec::new(),
        ..Theme::dark()
    };
    assert_eq!(none.series(3), none.accent);
    assert_eq!(ButtonStyle::parse(None), ButtonStyle::Secondary);
}
