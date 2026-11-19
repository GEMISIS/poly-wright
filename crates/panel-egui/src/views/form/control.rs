//! One control per kind of value, drawn in either of the two places a
//! form puts one: labelled, as a field of the form, or bare, in a cell of
//! a table of rows (whose header names it). Both places share these, so a
//! dropdown, a toggle or a list of strings edits the same way in a row as
//! on its own (live run 2026-11-10: a tile set's tiles could not be
//! entered until a list of objects became rows of these controls).

use egui::{Id, Response, Ui};
use serde_json::Value;

use crate::controls::{self, NumberSpec, settled};
use crate::fields::{Field, FieldKind, json_text, number_json, slider_step};

/// Where a control is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place<'a> {
    /// A field of the form: labelled with the field's label.
    Form,
    /// A cell of a table: unlabelled, kept to the cell's width, and called
    /// this for screen readers ("Shape 2").
    Cell(&'a str),
}

impl Place<'_> {
    /// The label drawn with the control: the field's in a form, none in a
    /// cell.
    fn label<'f>(&self, field: &'f Field) -> &'f str {
        match self {
            Place::Form => &field.label,
            Place::Cell(_) => "",
        }
    }

    /// The hint an empty text shows: in a form what to put in it, when
    /// its kind says ([`Field::hint`]); the column's name in a cell.
    fn hint<'f>(&self, field: &'f Field) -> &'f str {
        match self {
            Place::Form => field.hint.as_deref().unwrap_or_default(),
            Place::Cell(_) => &field.label,
        }
    }

    /// Give a cell's control its name for screen readers; a form's is
    /// named by its label already.
    fn name(&self, ui: &Ui, response: &Response) {
        if let Place::Cell(name) = self {
            named(ui, response, name);
        }
    }
}

/// Call `response` `name` for screen readers.
pub fn named(ui: &Ui, response: &Response, name: &str) {
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_label(name));
}

/// What a control did to its value this frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Edit {
    /// The value it holds now.
    pub value: Value,
    /// Whether the user changed it this frame.
    pub changed: bool,
    /// Whether it is to be committed: it settled, or was picked.
    pub commit: bool,
}

impl Edit {
    /// An edit when the control `changed` or settled (`commit`), else none.
    fn when(value: Value, changed: bool, commit: bool) -> Option<Self> {
        (changed || commit).then_some(Self {
            value,
            changed,
            commit,
        })
    }
}

/// `field`'s control for `current` in `place`, for a field a cell can hold
/// ([`FieldKind::is_cell`]); text for any other. What the user did, if
/// anything.
pub fn control(
    ui: &mut Ui,
    field: &Field,
    id: Id,
    place: Place<'_>,
    current: &Value,
) -> Option<Edit> {
    match &field.kind {
        FieldKind::Choice(options) => {
            let labels: Vec<String> = options.iter().map(json_text).collect();
            let mut selected = options.iter().position(|option| option == current);
            let response = match place {
                Place::Form => controls::select(ui, id, &field.label, &labels, &mut selected),
                Place::Cell(_) => {
                    let width = ui.available_width();
                    controls::select_within(ui, id, &labels, &mut selected, width)
                }
            };
            place.name(ui, &response);
            let picked = selected
                .and_then(|at| options.get(at))
                .filter(|_| response.changed())?;
            Edit::when(picked.clone(), true, true)
        }
        FieldKind::Number | FieldKind::Integer => {
            // A slider's rail doesn't fit a cell: a number field there.
            let slider = field.slider && place == Place::Form;
            let (response, number) = number_control(ui, field, place.label(field), slider, current);
            place.name(ui, &response);
            // A number nobody set, left alone, is not an edit.
            let number = number?;
            Edit::when(number, response.changed(), settled(&response))
        }
        FieldKind::Bool => {
            let mut on = current.as_bool().unwrap_or(false);
            let response = controls::toggle(ui, place.label(field), &mut on);
            place.name(ui, &response);
            let changed = response.changed();
            Edit::when(Value::Bool(on), changed, changed)
        }
        FieldKind::Chips(options) => {
            let labels: Vec<String> = options.iter().map(json_text).collect();
            let chosen = current.as_array().map(Vec::as_slice).unwrap_or_default();
            chips(ui, field, id, place, (&labels, options), chosen)
        }
        FieldKind::Strings => strings(ui, field, id, place, current),
        _ => text(ui, field, id, place, current),
    }
}

/// A text input, committed when it settles. In a cell too narrow for its
/// text, the whole text shows on hover.
pub fn text(ui: &mut Ui, field: &Field, id: Id, place: Place<'_>, current: &Value) -> Option<Edit> {
    let mut text = json_text(current);
    let response = controls::text_field(
        ui,
        id,
        place.label(field),
        place.hint(field),
        field.multiline,
        &mut text,
    );
    place.name(ui, &response);
    let font = egui::TextStyle::Body.resolve(ui.style());
    let room = response.rect.width() - ui.spacing().button_padding.x * 2.0;
    let cut = matches!(place, Place::Cell(_)) && crate::fit::natural(ui, &text, font) > room;
    let response = match cut {
        true => response.on_hover_text(&text),
        false => response,
    };
    Edit::when(Value::String(text), response.changed(), settled(&response))
}

/// A multi-select: a chip for each of `options` (their labels, then
/// values); `chosen` values the options lack are kept, in front.
pub fn chips(
    ui: &mut Ui,
    field: &Field,
    id: Id,
    place: Place<'_>,
    (labels, options): (&[String], &[Value]),
    chosen: &[Value],
) -> Option<Edit> {
    let mut picked: Vec<bool> = options
        .iter()
        .map(|option| chosen.contains(option))
        .collect();
    let response = controls::chips(ui, id, place.label(field), labels, &mut picked);
    place.name(ui, &response);
    let changed = response.changed();
    Edit::when(chosen_after(options, chosen, &picked), changed, changed)
}

/// A list of strings: a field per entry with Remove, then Add. Each entry
/// is edited on its own, so one holding a comma is never split.
pub fn strings(
    ui: &mut Ui,
    field: &Field,
    id: Id,
    place: Place<'_>,
    current: &Value,
) -> Option<Edit> {
    let mut items: Vec<String> = current
        .as_array()
        .map(|items| items.iter().map(json_text).collect())
        .unwrap_or_default();
    let mut changed = false;
    let mut commit = false;
    let mut removed = None;
    let label = place.label(field);
    if !label.is_empty() {
        ui.label(label);
    }
    for (at, entry) in items.iter_mut().enumerate() {
        ui.horizontal_wrapped(|ui| {
            if controls::button(ui, "Remove", controls::ButtonStyle::Plain, true).clicked() {
                removed = Some(at);
            }
            let response = match place {
                Place::Form => {
                    let label = format!("{label} {}", at + 1);
                    controls::text_field(ui, id.with(at), &label, "", false, entry)
                }
                Place::Cell(name) => {
                    let response =
                        controls::text_field(ui, id.with(at), "", &field.label, false, entry);
                    named(ui, &response, &format!("{name}, entry {}", at + 1));
                    response
                }
            };
            changed |= response.changed();
            commit |= settled(&response);
        });
    }
    if let Some(at) = removed {
        items.remove(at);
        changed = true;
        commit = true;
    }
    if controls::button(ui, "Add", controls::ButtonStyle::Plain, true).clicked() {
        items.push(String::new());
        changed = true;
    }
    let value = Value::Array(items.into_iter().map(Value::String).collect());
    Edit::when(value, changed, commit)
}

/// A number control for `field`, labelled `label`, a slider when `slider`
/// (and bounded): its response, and the number it holds now (kept within
/// the field's bounds, whole for an integer). A number nobody set
/// (`current` holds none) shows as an empty field, and is `None` until the
/// user gives it one.
pub fn number_control(
    ui: &mut Ui,
    field: &Field,
    label: &str,
    slider: bool,
    current: &Value,
) -> (Response, Option<Value>) {
    let integer = field.kind == FieldKind::Integer;
    let low = field.min.unwrap_or(f64::NEG_INFINITY);
    let high = field.max.unwrap_or(f64::INFINITY);
    let unset = current.as_f64().is_none();
    let mut number = current.as_f64().unwrap_or(0.0).clamp(low, high.max(low));
    let spec = NumberSpec {
        label,
        min: field.min,
        max: field.max,
        step: match (integer, slider) {
            (true, _) => Some(1.0),
            (false, true) => Some(slider_step(low, high)),
            (false, false) => None,
        },
        slider,
        integer,
        unit: field.unit.as_deref(),
    };
    let response = controls::number_or_unset(ui, &spec, &mut number, unset);
    let number = if integer { number.round() } else { number };
    let given = !unset || response.changed();
    (response, given.then(|| number_json(number)))
}

/// What a multi-select holds once its chips are `picked`: the `chosen`
/// values its `options` lack, kept in front, then the options lit.
pub fn chosen_after(options: &[Value], chosen: &[Value], picked: &[bool]) -> Value {
    let kept = chosen.iter().filter(|value| !options.contains(value));
    let lit = options
        .iter()
        .zip(picked)
        .filter_map(|(option, on)| on.then_some(option));
    Value::Array(kept.chain(lit).cloned().collect())
}
