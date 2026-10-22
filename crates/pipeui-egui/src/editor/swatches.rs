//! `swatches`: a palette to pick from, of colors or of an atlas picture's
//! cells (tiles). It emits the pick (`"#rrggbb"`, or a cell's number), and
//! its first one when first shown, so what it drives starts in step with
//! it. An editable color palette adds a color typed in its field and
//! removes the picked one, emitting the list.

use egui::{Align, Color32, CornerRadius, Layout, Sense, Stroke, StrokeKind, Ui, vec2};
use pipeui_core::payload::Payload;
use serde_json::{Value, json};

use super::atlas;
use super::sheet::{hex, parse_hex};
use super::{Watched, button, sides, size};
use crate::controls::FieldSpec;
use crate::elements::{Cx, El};

/// A color swatch's side, in points.
pub const SWATCH: f32 = 20.0;
/// A cell swatch's side, in points.
pub const CELL: f32 = 28.0;
/// The color field's width.
pub const HEX_WIDTH: f32 = 96.0;
/// What the color field is called.
pub const NEW_COLOR: &str = "New color";
/// What the remove button says.
pub const REMOVE: &str = "Remove";
/// The size of an atlas's cells when the element names none.
pub const CELL_SIZE: [usize; 2] = [16, 16];

/// One palette's state.
#[derive(Debug, Default)]
pub(crate) struct SwatchState {
    /// The colors, once edited here.
    colors: Option<Vec<Color32>>,
    /// The `items` port.
    items_port: Watched,
    /// The pick, once picked or set.
    current: Option<Value>,
    /// The `value` port.
    value_port: Watched,
    /// The color field's draft, while it has focus.
    draft: Option<String>,
    /// Whether the pick has been emitted.
    sent: bool,
}

/// Draw a palette.
pub(crate) fn swatches(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let mut state = cx.state(el.key).swatches.take().unwrap_or_default();
    show(ui, el, cx, &mut state);
    cx.state(el.key).swatches = Some(state);
}

/// The colors a list names.
fn colors_of(list: Option<&Value>) -> Vec<Color32> {
    let items = list.and_then(Value::as_array).cloned().unwrap_or_default();
    items
        .iter()
        .filter_map(Value::as_str)
        .filter_map(parse_hex)
        .collect()
}

/// Draw it with `state`.
fn show(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>, state: &mut SwatchState) {
    if let Some(items) = state.items_port.changed(cx, el, "items") {
        state.colors = Some(colors_of(Some(&items)));
    }
    if let Some(value) = state.value_port.changed(cx, el, "value") {
        state.current = Some(value);
        state.sent = true;
    }
    if el.str("atlas").is_some() || cx.value(el.node, "atlas").is_some() {
        let given = cx
            .value(el.node, "cell")
            .and_then(|cell| cell.as_json().ok());
        let cell = given
            .as_ref()
            .and_then(Value::as_str)
            .and_then(|text| sides(text, 4096))
            .unwrap_or_else(|| size(el, "cell", CELL_SIZE, 4096));
        let set = atlas::load(ui, el, cx, ("atlas", el.str("atlas")), cell);
        let count = set.as_ref().map_or(atlas::PLAIN, |set| set.count);
        let count = el.f64("count").map_or(count, |n| (n as i64).min(count));
        let picked = grid(ui, cx, state, count, set);
        return finish(el, cx, state, picked, json!(0));
    }
    let colors = state
        .colors
        .clone()
        .unwrap_or_else(|| colors_of(el.element.prop("items")));
    let first = colors
        .first()
        .map_or(Value::Null, |color| json!(hex(*color)));
    let mut picked = palette(ui, cx, state, &colors);
    if el.bool("editable", false) {
        picked = picked.or(edit(ui, el, cx, state, colors));
    }
    finish(el, cx, state, picked, first);
}

/// Emit the pick, or the first one when nothing was emitted yet.
fn finish(
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut SwatchState,
    picked: Option<Value>,
    first: Value,
) {
    let current = state
        .current
        .clone()
        .or_else(|| el.element.prop("value").cloned())
        .unwrap_or(first);
    let send = match picked {
        Some(value) => Some(value),
        None if !state.sent && !current.is_null() => Some(current),
        None => None,
    };
    if let Some(value) = send {
        state.sent = true;
        cx.emit(el.node, "value", Payload::json(&value));
        state.current = Some(value);
    }
}

/// The pick shown: the current one, matched as a color.
fn current_color(state: &SwatchState, colors: &[Color32]) -> Option<Color32> {
    match &state.current {
        Some(value) => value.as_str().and_then(parse_hex),
        None => colors.first().copied(),
    }
}

/// The color swatches; the one picked.
fn palette(ui: &mut Ui, cx: &Cx<'_>, state: &SwatchState, colors: &[Color32]) -> Option<Value> {
    let theme = cx.host.theme().clone();
    let current = current_color(state, colors);
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        for swatch in colors {
            let (rect, response) = ui.allocate_exact_size(vec2(SWATCH, SWATCH), Sense::click());
            let stroke = match Some(*swatch) == current {
                true => Stroke::new(2.0, theme.accent),
                false => Stroke::new(1.0, theme.hairline),
            };
            let corner = CornerRadius::same(3);
            ui.painter()
                .rect(rect, corner, *swatch, stroke, StrokeKind::Inside);
            let name = format!("Color {}", hex(*swatch));
            response.widget_info(move || {
                egui::WidgetInfo::labeled(egui::Role::Button, true, name.clone())
            });
            if response.clicked() {
                picked = Some(json!(hex(*swatch)));
            }
        }
    });
    picked
}

/// The field adding a color and the button removing the picked one; a
/// color added is picked.
fn edit(
    ui: &mut Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut SwatchState,
    mut colors: Vec<Color32>,
) -> Option<Value> {
    let current = current_color(state, &colors);
    let mut text = state.draft.take().unwrap_or_default();
    let spec = FieldSpec {
        id: el.id().with("new"),
        label: NEW_COLOR,
        placeholder: "#rrggbb",
        multiline: false,
        secret: false,
        max_length: Some(9),
    };
    let (response, remove) = ui
        .horizontal_wrapped(|ui| {
            let layout = Layout::top_down(Align::Min);
            let response = ui
                .allocate_ui_with_layout(vec2(HEX_WIDTH, 0.0), layout, |ui| {
                    cx.host.controls().text_field(ui, &spec, &mut text)
                })
                .inner;
            // Level with the field, under the label's line.
            let theme = cx.host.theme().clone();
            let label = ui.fonts_mut(|fonts| fonts.row_height(&theme.font(theme.body_size)));
            let remove = ui
                .vertical(|ui| {
                    ui.add_space(label + ui.spacing().item_spacing.y);
                    button(ui, cx, REMOVE, "", false, current.is_some())
                })
                .inner;
            (response, remove)
        })
        .inner;
    // A draft lives while the field has focus; a valid color is added when
    // it loses it (Enter, or a click elsewhere).
    let added = parse_hex(&text).filter(|_| response.lost_focus());
    if response.has_focus() {
        state.draft = Some(text);
    }
    let picked = match added {
        Some(color) => {
            if !colors.contains(&color) {
                colors.push(color);
            }
            json!(hex(color))
        }
        None => {
            let color = current.filter(|_| remove)?;
            colors.retain(|have| *have != color);
            colors
                .first()
                .map_or(Value::Null, |first| json!(hex(*first)))
        }
    };
    let list: Vec<Value> = colors.iter().map(|color| json!(hex(*color))).collect();
    cx.emit(el.node, "change", Payload::json(&Value::Array(list)));
    state.colors = Some(colors);
    Some(picked)
}

/// The atlas's cells, numbered; the one picked.
fn grid(
    ui: &mut Ui,
    cx: &Cx<'_>,
    state: &SwatchState,
    count: i64,
    set: Option<atlas::Atlas>,
) -> Option<Value> {
    let theme = cx.host.theme().clone();
    let current = state.current.as_ref().and_then(Value::as_i64).unwrap_or(0);
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        for cell in 0..count {
            let (rect, response) = ui.allocate_exact_size(vec2(CELL, CELL), Sense::click());
            atlas::draw(ui.painter(), &theme, set.as_ref(), cell, rect);
            let stroke = match cell == current {
                true => Stroke::new(2.0, theme.accent),
                false => Stroke::new(1.0, theme.hairline),
            };
            ui.painter()
                .rect_stroke(rect, 2.0, stroke, StrokeKind::Inside);
            let name = format!("Cell {cell}");
            response.widget_info(move || {
                egui::WidgetInfo::labeled(egui::Role::Button, true, name.clone())
            });
            if response.clicked() {
                picked = Some(json!(cell));
            }
        }
    });
    picked
}
