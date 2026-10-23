//! `segmented`: a row of mutually exclusive choices (tools, modes), each a
//! button with an optional icon and a one-key shortcut that works while no
//! text field has focus. It emits the chosen option's value, and its first
//! choice when first shown, so what it drives starts in step with it.

use egui::{Key, Modifiers, Ui};
use pipeui_core::payload::Payload;
use serde_json::Value;

use super::Watched;
use crate::controls::{ButtonSpec, ButtonStyle};
use crate::decode;
use crate::elements::{Cx, El};

/// One choice.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Choice {
    /// What choosing it emits.
    pub value: Value,
    /// What its button says.
    pub label: String,
    /// The icon its button shows.
    pub icon: Option<String>,
    /// The key that chooses it.
    pub key: Option<Key>,
}

/// The choices a list names: `{"value", "label", "icon", "key"}`, or bare
/// values labelled by themselves.
pub(crate) fn choices(list: Option<&Value>) -> Vec<Choice> {
    let items = list.and_then(Value::as_array).cloned().unwrap_or_default();
    items
        .into_iter()
        .map(|item| {
            let text = |key: &str| item.get(key).and_then(Value::as_str).map(str::to_owned);
            match item.get("value") {
                Some(value) => Choice {
                    label: text("label").unwrap_or_else(|| decode::json_text(value)),
                    value: value.clone(),
                    icon: text("icon"),
                    key: text("key").as_deref().and_then(Key::from_name),
                },
                None => Choice {
                    label: decode::json_text(&item),
                    value: item,
                    icon: None,
                    key: None,
                },
            }
        })
        .collect()
}

/// One segmented control's state.
#[derive(Debug, Default)]
pub(crate) struct SegmentedState {
    /// The chosen value, once chosen or set.
    choice: Option<Value>,
    /// The `value` port.
    port: Watched,
    /// Whether the choice has been emitted.
    sent: bool,
}

/// Draw a segmented control.
pub(crate) fn segmented(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let mut state = cx.state(el.key).segmented.take().unwrap_or_default();
    show(ui, el, cx, &mut state);
    cx.state(el.key).segmented = Some(state);
}

/// Draw it with `state`.
fn show(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>, state: &mut SegmentedState) {
    let options = choices(el.element.prop("options"));
    if let Some(value) = state.port.changed(cx, el, "value") {
        state.choice = Some(value);
        state.sent = true;
    }
    let first = el
        .element
        .prop("value")
        .cloned()
        .or_else(|| options.first().map(|choice| choice.value.clone()));
    let current = state.choice.clone().or(first);
    let mut chosen = None;
    let label = el.str("label").unwrap_or_default().to_owned();
    let theme = cx.host.theme().clone();
    ui.horizontal_wrapped(|ui| {
        // The label, then the options close together as one control.
        if !label.is_empty() {
            ui.label(egui::RichText::new(&label).color(theme.text_secondary));
        }
        ui.spacing_mut().item_spacing.x = theme.label_gap;
        for choice in &options {
            let spec = ButtonSpec {
                label: &choice.label,
                style: match current.as_ref() == Some(&choice.value) {
                    true => ButtonStyle::Primary,
                    false => ButtonStyle::Secondary,
                },
                icon: choice.icon.as_deref(),
                busy: false,
                enabled: true,
            };
            let response = cx.host.controls().button(ui, &spec);
            let response = match choice.key {
                Some(key) => response.on_hover_text(key.name()),
                None => response,
            };
            if response.clicked() {
                chosen = Some(choice.value.clone());
            }
        }
    });
    if ui.is_enabled() && !ui.ctx().text_edit_focused() {
        for choice in &options {
            let Some(key) = choice.key else {
                continue;
            };
            if ui.input_mut(|input| input.consume_key(Modifiers::NONE, key)) {
                chosen = Some(choice.value.clone());
            }
        }
    }
    let send = match chosen {
        Some(value) => Some(value),
        None if !state.sent => current,
        None => None,
    };
    if let Some(value) = send {
        state.sent = true;
        cx.emit(el.node, "value", Payload::json(&value));
        state.choice = Some(value);
    }
}
