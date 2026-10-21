//! The input elements: button, text_input, number, toggle and select. Each
//! shows its port's latest value until the user changes it, and emits its
//! own value events.

use egui::Ui;
use pipeui_core::payload::Payload;
use serde_json::{Value, json};

use crate::controls::{ButtonSpec, ButtonStyle, FieldSpec, NumberSpec};
use crate::decode;
use crate::elements::{Cx, El};

/// A button: label, busy and disabled (or enabled) from ports or props, an optional
/// confirm popover, and `click` when pressed.
pub(crate) fn button(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let label = cx
        .value(el.node, "label")
        .map(decode::text_of)
        .unwrap_or_else(|| el.str("label").unwrap_or_default().to_owned());
    let busy = cx.value(el.node, "busy").is_some_and(decode::busy_of);
    let disabled = match cx.value(el.node, "enabled") {
        Some(enabled) => !decode::bool_of(enabled),
        None => cx
            .value(el.node, "disabled")
            .map_or_else(|| el.bool("disabled", false), decode::bool_of),
    };
    let spec = ButtonSpec {
        label: &label,
        style: ButtonStyle::parse(el.str("style")),
        icon: el.str("icon"),
        busy,
        enabled: !disabled,
    };
    let response = cx.host.controls().button(ui, &spec);
    let Some(question) = el.str("confirm") else {
        if response.clicked() {
            clicked(ui, el, cx);
        }
        return;
    };
    let mut open = cx.state(el.key).confirm_open || response.clicked();
    let answer = cx
        .host
        .controls()
        .confirm(ui, &response, question, &mut open);
    cx.state(el.key).confirm_open = open;
    if answer == Some(true) {
        clicked(ui, el, cx);
    }
}

/// Emit a button's `click`, carrying its `value` prop when it has one.
fn clicked(ui: &Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let modifiers = ui.input(|input| input.modifiers);
    let value = el.element.prop("value").cloned();
    let event = decode::event_valued("click", modifiers, None, value);
    cx.emit(el.node, "click", event);
}

/// A text field: `draft` on every edit, `value` on Enter or leaving it.
pub(crate) fn text_input(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let mut text = match cx.state(el.key).text.clone() {
        Some(text) => text,
        None => cx
            .value(el.node, "value")
            .map(decode::text_of)
            .unwrap_or_default(),
    };
    let spec = FieldSpec {
        id: el.id(),
        label: el.str("label").unwrap_or_default(),
        placeholder: el.str("placeholder").unwrap_or_default(),
        multiline: el.bool("multiline", false),
        secret: el.bool("secret", false),
        max_length: el.f64("max_length").map(|max| max as usize),
    };
    let response = cx.host.controls().text_field(ui, &spec, &mut text);
    if response.changed() {
        cx.state(el.key).text = Some(text.clone());
        cx.emit(el.node, "draft", Payload::text(&text));
    }
    if response.lost_focus() {
        cx.emit(el.node, "value", Payload::text(&text));
    }
}

/// A number as JSON: whole numbers as integers.
pub fn number_json(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 9.0e15 {
        json!(value as i64)
    } else {
        json!(value)
    }
}

/// A number field, or a slider; `value` when the user changes it.
pub(crate) fn number(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let min = el.f64("min");
    let mut value = cx
        .state(el.key)
        .number
        .or_else(|| cx.value(el.node, "value").and_then(decode::number_of))
        .or(min)
        .unwrap_or(0.0);
    let spec = NumberSpec {
        label: el.str("label").unwrap_or_default(),
        min,
        max: el.f64("max"),
        step: el.f64("step"),
        slider: el.bool("slider", false),
        integer: false,
        unit: el.str("unit"),
    };
    let response = cx.host.controls().number(ui, &spec, &mut value);
    if response.changed() {
        cx.state(el.key).number = Some(value);
        cx.emit(el.node, "value", Payload::json(&number_json(value)));
    }
}

/// An on/off switch; `value` when flipped.
pub(crate) fn toggle(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let mut on = cx
        .state(el.key)
        .toggle
        .or_else(|| cx.value(el.node, "value").map(decode::bool_of))
        .unwrap_or(false);
    let label = el.str("label").unwrap_or_default();
    let response = cx.host.controls().toggle(ui, label, &mut on);
    if response.changed() {
        cx.state(el.key).toggle = Some(on);
        cx.emit(el.node, "value", Payload::json(&Value::Bool(on)));
    }
}

/// A select's options: each one's value and label.
pub fn options_of(value: Option<&Value>) -> Vec<(Value, String)> {
    let items = value.and_then(Value::as_array).cloned().unwrap_or_default();
    items
        .into_iter()
        .map(|item| match item.get("value") {
            Some(value) => {
                let label = item
                    .get("label")
                    .map_or_else(|| decode::json_text(value), decode::json_text);
                (value.clone(), label)
            }
            None => {
                let label = decode::json_text(&item);
                (item, label)
            }
        })
        .collect()
}

/// A dropdown; `value` with the chosen option's value.
pub(crate) fn select(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let from_port = cx
        .value(el.node, "options")
        .and_then(|payload| payload.as_json().ok());
    let options = options_of(from_port.as_ref().or(el.element.prop("options")));
    let current = cx.state(el.key).choice.clone().or_else(|| {
        cx.value(el.node, "value")
            .and_then(|payload| payload.as_json().ok())
    });
    let mut selected =
        current.and_then(|current| options.iter().position(|(value, _)| *value == current));
    let labels: Vec<String> = options.iter().map(|(_, label)| label.clone()).collect();
    let label = el.str("label").unwrap_or_default();
    let response = cx
        .host
        .controls()
        .select(ui, el.id(), label, &labels, &mut selected);
    if let Some((value, _)) = selected
        .and_then(|at| options.get(at))
        .filter(|_| response.changed())
    {
        cx.state(el.key).choice = Some(value.clone());
        cx.emit(el.node, "value", Payload::json(value));
    }
}
