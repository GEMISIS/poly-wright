//! `layer_list`: an ordered list of layers (or any stack) with visibility
//! and lock toggles, rename, reorder, add and remove. Each edit is shown
//! at once and emitted as a layer op (`layer_set`, `layer_move`,
//! `layer_add`, `layer_remove`), the ops `tile_grid` takes, so its
//! `change` pipes straight into a grid's `ops`.
//!
//! A name is picked with a click (or the arrow keys while one has focus);
//! a double-click or F2 renames it, Enter keeps the new name and Escape
//! drops it; Alt with an arrow key moves it.

use egui::{Align, Key, Layout, Modifiers, Sense, Stroke, StrokeKind, Ui, vec2};
use pipeui_core::payload::Payload;
use serde_json::{Value, json};

use super::{Watched, button};
use crate::controls::FieldSpec;
use crate::elements::{Cx, El};

/// A name row's height, in points.
pub const ROW: f32 = 24.0;
/// What the buttons say.
pub const HIDE: &str = "Hide";
/// See [`HIDE`].
pub const SHOW: &str = "Show";
/// See [`HIDE`].
pub const LOCK: &str = "Lock";
/// See [`HIDE`].
pub const UNLOCK: &str = "Unlock";
/// See [`HIDE`].
pub const ADD: &str = "Add";
/// See [`HIDE`].
pub const REMOVE: &str = "Remove";
/// See [`HIDE`].
pub const UP: &str = "Move up";
/// See [`HIDE`].
pub const DOWN: &str = "Move down";
/// What the rename field is called.
pub const RENAME: &str = "Name";

/// One layer as listed.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Item {
    /// Its name.
    pub name: String,
    /// Whether it shows.
    pub visible: bool,
    /// Whether it is kept from edits.
    pub locked: bool,
}

/// The layers a list names: `{"name", "visible", "locked"}`, or names.
pub(crate) fn items(value: &Value) -> Vec<Item> {
    let list = value.as_array().cloned().unwrap_or_default();
    list.iter()
        .map(|item| Item {
            name: item
                .as_str()
                .or_else(|| item.get("name").and_then(Value::as_str))
                .unwrap_or_default()
                .to_owned(),
            visible: item.get("visible").and_then(Value::as_bool).unwrap_or(true),
            locked: item.get("locked").and_then(Value::as_bool).unwrap_or(false),
        })
        .collect()
}

/// One layer list's state.
#[derive(Debug, Default)]
pub(crate) struct LayerListState {
    /// The layers.
    items: Option<Vec<Item>>,
    /// The `value` port.
    port: Watched,
    /// The picked layer.
    picked: usize,
    /// The layer being renamed, and the name so far.
    renaming: Option<(usize, String)>,
    /// Whether the picked row takes focus next frame.
    focus: bool,
}

/// Something the user did.
#[derive(Debug, Clone, PartialEq)]
enum Act {
    Pick(usize),
    Visible(usize),
    Lock(usize),
    Rename(usize, String),
    Move(usize, usize),
    Add,
    Remove,
}

/// Draw a layer list.
pub(crate) fn layer_list(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let mut state = cx.state(el.key).layers.take().unwrap_or_default();
    show(ui, el, cx, &mut state);
    cx.state(el.key).layers = Some(state);
}

/// Draw it with `state`.
fn show(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>, state: &mut LayerListState) {
    if let Some(value) = state.port.changed(cx, el, "value") {
        state.items = Some(items(&value));
    }
    let mut list = state
        .items
        .take()
        .unwrap_or_else(|| el.element.prop("items").map(items).unwrap_or_default());
    state.picked = state.picked.min(list.len().saturating_sub(1));
    let editable = el.bool("editable", true);
    let mut acts = Vec::new();
    for at in 0..list.len() {
        acts.extend(row(ui, el, cx, state, &list, at));
    }
    if editable {
        let picked = state.picked;
        ui.add_space(cx.host.theme().label_gap);
        ui.horizontal_wrapped(|ui| {
            let some = !list.is_empty();
            for (name, enabled, act) in [
                (ADD, true, Act::Add),
                (REMOVE, list.len() > 1, Act::Remove),
                (
                    UP,
                    some && picked > 0,
                    Act::Move(picked, picked.saturating_sub(1)),
                ),
                (
                    DOWN,
                    some && picked + 1 < list.len(),
                    Act::Move(picked, picked + 1),
                ),
            ] {
                if button(ui, cx, name, "", false, enabled) {
                    acts.push(act);
                }
            }
        });
    }
    for act in acts {
        apply(el, cx, state, &mut list, act);
    }
    state.items = Some(list);
}

/// One layer's row: its toggles and its name, or the field renaming it;
/// what the user did there.
fn row(
    ui: &mut Ui,
    el: &El<'_>,
    cx: &Cx<'_>,
    state: &mut LayerListState,
    list: &[Item],
    at: usize,
) -> Vec<Act> {
    let item = &list[at];
    let theme = cx.host.theme().clone();
    let editable = el.bool("editable", true);
    let mut acts = Vec::new();
    // The toggles take one width in every row, so every name starts at the
    // same place.
    let eye_width = el.id().with("eye-width");
    let lock_width = el.id().with("lock-width");
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme.gap;
        let eye = if item.visible { HIDE } else { SHOW };
        if cell(ui, eye_width, |ui| {
            button(ui, cx, eye, &item.name, false, true)
        }) {
            acts.push(Act::Visible(at));
        }
        if el.bool("locks", true) {
            let lock = if item.locked { UNLOCK } else { LOCK };
            if cell(ui, lock_width, |ui| {
                button(ui, cx, lock, &item.name, item.locked, true)
            }) {
                acts.push(Act::Lock(at));
            }
        }
        if let Some((_, draft)) = state.renaming.as_mut().filter(|(which, _)| *which == at) {
            let spec = FieldSpec {
                id: el.id().with(("rename", at)),
                label: RENAME,
                placeholder: "",
                multiline: false,
                secret: false,
                max_length: Some(64),
            };
            let response = cx.host.controls().text_field(ui, &spec, draft);
            if !response.has_focus() && !response.lost_focus() {
                response.request_focus();
            }
            if response.lost_focus() {
                let kept = !ui.input(|input| input.key_pressed(Key::Escape));
                let name = draft.trim().to_owned();
                state.renaming = None;
                if kept && !name.is_empty() && name != item.name {
                    acts.push(Act::Rename(at, name));
                }
            }
            return;
        }
        let width = ui.available_width().max(ROW);
        let (rect, response) = ui.allocate_exact_size(vec2(width, ROW), Sense::click());
        let picked = state.picked == at;
        if picked {
            ui.painter().rect_filled(rect, 3.0, theme.raised_hover);
            let stroke = Stroke::new(1.0, theme.accent);
            ui.painter()
                .rect_stroke(rect, 3.0, stroke, StrokeKind::Inside);
        }
        let color = match item.visible {
            true => theme.text,
            false => theme.text_tertiary,
        };
        let font = theme.font(theme.body_size);
        let at_left = rect.left_center() + vec2(8.0, 0.0);
        ui.painter()
            .text(at_left, egui::Align2::LEFT_CENTER, &item.name, font, color);
        let name = item.name.clone();
        response.widget_info(move || {
            egui::WidgetInfo::selected(egui::Role::ListItem, true, picked, &name)
        });
        if picked && std::mem::take(&mut state.focus) {
            response.request_focus();
        }
        if response.clicked() {
            acts.push(Act::Pick(at));
        }
        let rename = response.double_clicked() || response.has_focus() && key(ui, Key::F2);
        if editable && rename {
            state.renaming = Some((at, item.name.clone()));
        }
        if response.has_focus() {
            acts.extend(arrows(ui, at, list.len(), editable));
        }
    });
    acts
}

/// Draw `add` in a cell as wide as the widest this toggle `id` has been in
/// any row (as of last frame), left to right and centred on the line, so
/// the toggles of every row take one width, whatever each says; what `add`
/// returns.
fn cell(ui: &mut Ui, id: egui::Id, add: impl FnOnce(&mut Ui) -> bool) -> bool {
    let widest = ui.data(|data| data.get_temp::<f32>(id)).unwrap_or(0.0);
    let height = ui.spacing().interact_size.y;
    let layout = Layout::left_to_right(Align::Center);
    let shown = ui.allocate_ui_with_layout(vec2(widest, height), layout, |ui| {
        ui.set_min_width(widest);
        add(ui)
    });
    let width = shown.response.rect.width();
    if width > widest + 0.5 {
        ui.data_mut(|data| data.insert_temp(id, width));
        ui.ctx().request_repaint();
    }
    shown.inner
}

/// Whether `key` was pressed, with no modifiers; it is consumed.
fn key(ui: &Ui, key: Key) -> bool {
    ui.input_mut(|input| input.consume_key(Modifiers::NONE, key))
}

/// The arrow keys on row `at` of `count`: pick the row above or below, or
/// with Alt move this one there.
fn arrows(ui: &Ui, at: usize, count: usize, editable: bool) -> Vec<Act> {
    let mut acts = Vec::new();
    for (code, to) in [
        (Key::ArrowUp, at.checked_sub(1)),
        (Key::ArrowDown, Some(at + 1).filter(|to| *to < count)),
    ] {
        let Some(to) = to else {
            continue;
        };
        if editable && ui.input_mut(|input| input.consume_key(Modifiers::ALT, code)) {
            acts.push(Act::Move(at, to));
        } else if key(ui, code) {
            acts.push(Act::Pick(to));
        }
    }
    acts
}

/// Do what the user asked: show it, and emit it as a layer op (or the
/// pick).
fn apply(el: &El<'_>, cx: &mut Cx<'_>, state: &mut LayerListState, list: &mut Vec<Item>, act: Act) {
    let op = match act {
        Act::Pick(at) => {
            state.picked = at;
            state.focus = true;
            let value = json!({"index": at, "name": list[at].name});
            cx.emit(el.node, "select", Payload::json(&value));
            return;
        }
        Act::Visible(at) => {
            list[at].visible = !list[at].visible;
            json!({"op": "layer_set", "index": at, "visible": list[at].visible})
        }
        Act::Lock(at) => {
            list[at].locked = !list[at].locked;
            json!({"op": "layer_set", "index": at, "locked": list[at].locked})
        }
        Act::Rename(at, name) => {
            list[at].name = name.clone();
            json!({"op": "layer_set", "index": at, "name": name})
        }
        Act::Move(from, to) => {
            let item = list.remove(from);
            list.insert(to, item);
            state.picked = to;
            state.focus = true;
            json!({"op": "layer_move", "from": from, "to": to})
        }
        Act::Add => {
            let at = (state.picked + 1).min(list.len());
            let name = format!("Layer {}", list.len() + 1);
            list.insert(
                at,
                Item {
                    name: name.clone(),
                    visible: true,
                    locked: false,
                },
            );
            cx.emit(
                el.node,
                "change",
                Payload::json(&json!({"op": "layer_add", "name": name, "at": at})),
            );
            return apply(el, cx, state, list, Act::Pick(at));
        }
        Act::Remove => {
            let at = state.picked;
            list.remove(at);
            state.picked = at.min(list.len() - 1);
            json!({"op": "layer_remove", "index": at})
        }
    };
    cx.emit(el.node, "change", Payload::json(&op));
}
