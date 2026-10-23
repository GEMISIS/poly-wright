//! The form element: fields generated from a JSON Schema subset
//! ([`crate::schema`]), validated inline, with a submit button. It emits
//! `draft` after every edit, `dirty` when that changes, and `submit` with a
//! valid value. A `conflict` while dirty shows "Changed on disk" with
//! Reload and Keep mine.
//!
//! A form bound to a subject ([`crate::subject`]) edits that record: its
//! fields when no value is piped, its edits kept under its key, and its
//! `draft` and `submit` say which record they are for, `{"key",
//! "fields"}`, as `item_update` takes them. Its edits stay unsaved until
//! the record comes back holding them, so a save a sink refused is never
//! lost.

use std::collections::BTreeSet;

use egui::{Margin, Stroke, Ui};
use pipeui_core::payload::Payload;
use pipeui_core::wellknown::{ErrorInfo, Subject};
use serde_json::{Map, Value, json};

use crate::controls::{ButtonSpec, ButtonStyle, FieldSpec, NumberSpec};
use crate::decode;
use crate::elements::{Cx, El};
use crate::inputs::number_json;
use crate::schema::{self, Field, FieldKind};
use crate::theme::Theme;

/// What the conflict strip says.
pub const CHANGED_ON_DISK: &str = "Changed on disk";
/// The conflict strip's buttons.
pub const RELOAD: &str = "Reload";
/// See [`RELOAD`].
pub const KEEP_MINE: &str = "Keep mine";
/// The submit button's label when the form names none.
pub const SAVE: &str = "Save";
/// A strings field's buttons.
pub const ADD: &str = "Add";
/// See [`ADD`].
pub const REMOVE: &str = "Remove";
/// An item picker's choice of no item.
pub const NONE: &str = "None";
/// What follows an id a field holds that none of the items has.
pub const MISSING: &str = "(missing)";
/// What a field the form can't edit says.
pub const UNSUPPORTED: &str = "Edited in the file, not here.";
/// What a form without a schema says.
pub const NO_SCHEMA: &str = "This form has no schema.";

/// A form's edits.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FormState {
    /// The edited value, once the user edited (or a draft was restored).
    pub draft: Option<Value>,
    /// Whether there are unsaved edits.
    pub dirty: bool,
    /// Whether the current conflict was answered.
    pub conflict_answered: bool,
    /// Whether to show every field's problems (after a submit attempt).
    pub show_all: bool,
    /// The fields the user touched, by pointer.
    pub touched: BTreeSet<String>,
    /// The fields, for saving drafts without the secret ones.
    pub fields: Vec<Field>,
    /// Whether to say `dirty` again when next drawn: the form took this
    /// state back from another record's, or its save landed.
    pub resend: bool,
    /// The fields a subject-bound form submitted, until its record comes
    /// back holding them: only then are the edits saved. A save the sink
    /// refused keeps them, still unsaved.
    pub submitted: Option<Value>,
}

impl FormState {
    /// A form restored from a saved draft.
    pub fn restored(draft: Value) -> Self {
        Self {
            draft: Some(draft),
            dirty: true,
            ..Self::default()
        }
    }

    /// A new value arrived: it replaces the fields unless dirty.
    pub fn received_value(&mut self) {
        if !self.dirty {
            self.draft = None;
            self.touched.clear();
            self.show_all = false;
        }
    }

    /// The record came back holding `fields`: a submit it holds has
    /// landed, so the form is clean.
    pub fn landed(&mut self, fields: &Value) {
        let Some(sent) = self.submitted.as_ref() else {
            return;
        };
        let holds = sent.as_object().is_some_and(|sent| {
            sent.iter().all(|(name, value)| match value {
                Value::Null => fields.get(name).is_none_or(Value::is_null),
                value => fields.get(name) == Some(value),
            })
        });
        if holds {
            self.submitted = None;
            self.dirty = false;
            self.draft = None;
            self.touched.clear();
            self.show_all = false;
            self.resend = true;
        }
    }

    /// A new conflict arrived.
    pub fn conflict(&mut self) {
        self.conflict_answered = false;
    }

    /// The draft to save, secret fields left out; none when clean.
    pub fn saved(&self) -> Option<Value> {
        let draft = self.draft.as_ref().filter(|_| self.dirty)?;
        Some(schema::without_secrets(&self.fields, draft))
    }
}

/// The schema a form's `schema` prop names: a name in the document's
/// `schemas`, or an inline schema.
fn schema_of<'a>(el: &'a El<'_>, cx: &'a Cx<'_>) -> Option<&'a Value> {
    match el.element.prop("schema")? {
        Value::String(name) => cx.schemas.get(name),
        inline => Some(inline),
    }
}

/// The record the form edits, when it is bound to one.
fn subject_of(el: &El<'_>, cx: &Cx<'_>) -> Option<Subject> {
    let value = cx.value(el.node, "subject")?.as_json().ok()?;
    Subject::of(&value)
}

/// The value to edit, before the user's edits: the `value` port's, else
/// the subject's fields, else nothing.
fn base(el: &El<'_>, cx: &Cx<'_>, subject: Option<&Subject>) -> Value {
    cx.value(el.node, "value")
        .and_then(|payload| payload.as_json().ok())
        .or_else(|| subject.map(Subject::fields))
        .unwrap_or_else(|| Value::Object(Map::new()))
}

/// `value` as the form emits it: for a form bound to a subject, with the
/// key of the record it is for.
fn keyed(value: &Value, subject: Option<&Subject>) -> Payload {
    match subject {
        Some(subject) => Payload::json(&json!({"key": subject.key, "fields": value})),
        None => Payload::json(value),
    }
}

/// The items a form's pickers list, by kind: each one's id and the label
/// shown for it.
pub type Pickable = std::collections::BTreeMap<String, Vec<(Value, String)>>;

/// One pickable item: a bare id, or an item (an object with an `id` and
/// a `name` or `title`, on it or in its `fields`) shown by its name.
fn pickable(item: &Value) -> Option<(Value, String)> {
    let Some(map) = item.as_object() else {
        return Some((item.clone(), decode::json_text(item)));
    };
    let id = map.get("id").filter(|id| !id.is_null())?;
    let named = |from: &Map<String, Value>| {
        ["name", "title"]
            .iter()
            .find_map(|key| from.get(*key).and_then(Value::as_str))
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
    };
    let label = map
        .get("fields")
        .and_then(Value::as_object)
        .and_then(named)
        .or_else(|| named(map))
        .unwrap_or_else(|| decode::json_text(id));
    Some((id.clone(), label))
}

/// Take the `items` port's `value` into `into`: `{"<kind>": [ids]}`, or an
/// items source's payload (`{"kind", "items": [...]}`) for one kind. A
/// kind it names replaces the kind's earlier items; the rest stay.
pub(crate) fn take_items(into: &mut Pickable, payload: &Payload) {
    let Ok(Value::Object(map)) = payload.as_json() else {
        return;
    };
    let source = map.get("kind").and_then(Value::as_str).zip(
        map.get("items")
            .and_then(Value::as_array)
            .filter(|items| items.iter().all(Value::is_object)),
    );
    let shapes = match source {
        Some((kind, items)) => vec![(kind.to_owned(), items.clone())],
        None => map
            .iter()
            .filter_map(|(kind, ids)| Some((kind.clone(), ids.as_array()?.clone())))
            .collect(),
    };
    for (kind, items) in shapes {
        into.insert(kind, items.iter().filter_map(pickable).collect());
    }
}

/// The items to pick, by kind: the `items` prop, then those the port gave.
fn pickables(prop: Option<&Value>, port: &Pickable) -> Pickable {
    let mut all = Pickable::new();
    if let Some(Value::Object(map)) = prop {
        for (kind, ids) in map {
            let items = ids.as_array().into_iter().flatten();
            all.insert(kind.clone(), items.filter_map(pickable).collect());
        }
    }
    all.extend(
        port.iter()
            .map(|(kind, items)| (kind.clone(), items.clone())),
    );
    all
}

/// Fields from a JSON Schema, validated before submit.
pub(crate) fn form(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let theme = cx.host.theme().clone();
    let Some(schema) = schema_of(el, cx).cloned() else {
        ui.label(egui::RichText::new(NO_SCHEMA).color(theme.error));
        return;
    };
    let fields = schema::fields(&schema, el.element.prop("fields"));
    let subject = subject_of(el, cx);
    let base = base(el, cx, subject.as_ref());
    let reported = cx
        .value(el.node, "errors")
        .and_then(|payload| payload.from_json::<ErrorInfo>().ok())
        .unwrap_or_default();
    let has_conflict = cx.value(el.node, "conflict").is_some();
    let items = pickables(el.element.prop("items"), &cx.state(el.key).form_items);
    let mut state = cx.state(el.key).form.take().unwrap_or_default();
    state.fields = fields.clone();
    let mut value = state.draft.clone().unwrap_or(base);
    // A new or empty record starts at the schema's defaults.
    schema::apply_defaults(&fields, &mut value);
    let errors = schema::validate(&fields, &value);
    let shown = |pointer: &str| {
        let local = errors
            .iter()
            .filter(|error| state.show_all || state.touched.contains(&error.pointer))
            .find(|error| error.pointer == pointer)
            .map(|error| error.message.clone());
        local.or_else(|| {
            reported
                .errors
                .iter()
                .find(|error| error.pointer == pointer)
                .map(|error| error.message.clone())
        })
    };
    let mut edits: Vec<String> = Vec::new();
    let mut submit = false;
    let mut answer = None;
    ui.push_id(el.id(), |ui| {
        ui.vertical(|ui| {
            // Fields a field gap apart; their labels sit close to them.
            ui.spacing_mut().item_spacing.y = theme.field_gap;
            if has_conflict && state.dirty && !state.conflict_answered {
                answer = conflict_strip(ui, &theme, cx);
            }
            if !reported.message.is_empty() {
                ui.label(egui::RichText::new(&reported.message).color(theme.error));
            }
            let mut form = FormUi {
                theme: &theme,
                cx: &mut *cx,
                value: &mut value,
                edits: &mut edits,
                shown: &shown,
                items: &items,
            };
            for field in &fields {
                form.field(ui, field);
            }
            // The action sits a group gap under the last field.
            ui.add_space((theme.group_gap - theme.field_gap).max(0.0));
            let label = el.str("submit_label").unwrap_or(SAVE);
            let spec = ButtonSpec {
                label,
                style: ButtonStyle::Primary,
                icon: None,
                busy: false,
                enabled: true,
            };
            submit = cx.host.controls().button(ui, &spec).clicked();
        });
    });
    match answer {
        Some(true) => {
            state.draft = None;
            state.touched.clear();
            state.conflict_answered = true;
            set_dirty(&mut state, false, el, cx);
            value = self::base(el, cx, subject.as_ref());
        }
        Some(false) => state.conflict_answered = true,
        None => {}
    }
    if !edits.is_empty() {
        for pointer in edits {
            state.touched.insert(pointer);
        }
        state.draft = Some(value.clone());
        cx.emit(el.node, "draft", keyed(&value, subject.as_ref()));
        set_dirty(&mut state, true, el, cx);
    }
    if submit {
        state.show_all = true;
        if schema::validate(&fields, &value).is_empty() {
            cx.emit(el.node, "submit", keyed(&value, subject.as_ref()));
            // A record's form is clean once its save lands ([`FormState::landed`]).
            match subject {
                Some(_) => state.submitted = Some(value.clone()),
                None => set_dirty(&mut state, false, el, cx),
            }
        }
    }
    if std::mem::take(&mut state.resend) {
        cx.emit(el.node, "dirty", Payload::json(&Value::Bool(state.dirty)));
    }
    cx.state(el.key).form = Some(state);
}

/// Set the dirty flag, emitting `dirty` when it changes.
fn set_dirty(state: &mut FormState, dirty: bool, el: &El<'_>, cx: &mut Cx<'_>) {
    if state.dirty != dirty {
        state.dirty = dirty;
        cx.emit(el.node, "dirty", Payload::json(&Value::Bool(dirty)));
    }
}

/// The conflict strip: `Some(true)` for Reload, `Some(false)` for Keep mine.
fn conflict_strip(ui: &mut Ui, theme: &Theme, cx: &mut Cx<'_>) -> Option<bool> {
    egui::Frame::NONE
        .fill(theme.warn.gamma_multiply(0.14))
        .stroke(Stroke::new(1.0, theme.warn))
        .corner_radius(theme.radius)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(CHANGED_ON_DISK).color(theme.warn));
                let reload = button(ui, cx, RELOAD, ButtonStyle::Secondary);
                let keep = button(ui, cx, KEEP_MINE, ButtonStyle::Plain);
                match (reload, keep) {
                    (true, _) => Some(true),
                    (_, true) => Some(false),
                    _ => None,
                }
            })
            .inner
        })
        .inner
}

/// A plain enabled button; whether it was pressed.
fn button(ui: &mut Ui, cx: &mut Cx<'_>, label: &str, style: ButtonStyle) -> bool {
    let spec = ButtonSpec {
        label,
        style,
        icon: None,
        busy: false,
        enabled: true,
    };
    cx.host.controls().button(ui, &spec).clicked()
}

/// Drawing a form's fields.
struct FormUi<'a, 'c> {
    /// The look.
    theme: &'a Theme,
    /// The drawing context.
    cx: &'a mut Cx<'c>,
    /// The value being edited.
    value: &'a mut Value,
    /// The pointers edited this frame.
    edits: &'a mut Vec<String>,
    /// A field's problem to show, by pointer.
    shown: &'a dyn Fn(&str) -> Option<String>,
    /// The items to pick, by kind.
    items: &'a Pickable,
}

impl FormUi<'_, '_> {
    /// One field, its help and its problem.
    fn field(&mut self, ui: &mut Ui, field: &Field) {
        let current = self
            .value
            .pointer(&field.pointer)
            .cloned()
            .unwrap_or(Value::Null);
        let id = ui.scope_id().with(&field.pointer);
        let changed = match &field.kind {
            FieldKind::Text => {
                let mut text = current.as_str().unwrap_or_default().to_owned();
                let spec = FieldSpec {
                    id,
                    label: &field.label,
                    placeholder: "",
                    multiline: field.multiline,
                    secret: field.secret,
                    max_length: None,
                };
                let edited = self
                    .cx
                    .host
                    .controls()
                    .text_field(ui, &spec, &mut text)
                    .changed();
                edited.then_some(Value::String(text))
            }
            FieldKind::Choice(options) => {
                let labels: Vec<String> = options.iter().map(decode::json_text).collect();
                let mut selected = options.iter().position(|option| *option == current);
                let edited = self
                    .cx
                    .host
                    .controls()
                    .select(ui, id, &field.label, &labels, &mut selected)
                    .changed();
                selected
                    .and_then(|at| options.get(at).cloned())
                    .filter(|_| edited)
            }
            FieldKind::Number | FieldKind::Integer => {
                let integer = field.kind == FieldKind::Integer;
                // Never shown below the least, nor above the most.
                let low = field.min.unwrap_or(f64::NEG_INFINITY);
                let high = field.max.unwrap_or(f64::INFINITY);
                let mut number = current.as_f64().unwrap_or(0.0).clamp(low, high.max(low));
                let spec = NumberSpec {
                    label: &field.label,
                    min: field.min,
                    max: field.max,
                    step: match (integer, field.slider) {
                        (true, _) => Some(1.0),
                        (false, true) => Some(schema::slider_step(low, high)),
                        (false, false) => None,
                    },
                    slider: field.slider,
                    integer,
                    unit: field.unit.as_deref(),
                };
                let edited = self
                    .cx
                    .host
                    .controls()
                    .number(ui, &spec, &mut number)
                    .changed();
                let number = if integer { number.round() } else { number };
                edited.then(|| number_json(number))
            }
            FieldKind::Bool => {
                let mut on = current.as_bool().unwrap_or(false);
                let edited = self
                    .cx
                    .host
                    .controls()
                    .toggle(ui, &field.label, &mut on)
                    .changed();
                edited.then_some(Value::Bool(on))
            }
            FieldKind::Strings => self.strings(ui, field, &current),
            FieldKind::Chips(options) => {
                let labels: Vec<String> = options.iter().map(decode::json_text).collect();
                let chosen = current.as_array().map(Vec::as_slice).unwrap_or_default();
                self.chips(ui, field, &labels, options, chosen)
            }
            FieldKind::Item { kind, many } => {
                let ids = self.items_of(kind);
                self.item(ui, field, ids, *many, &current)
            }
            FieldKind::Object(children) => {
                ui.label(
                    egui::RichText::new(&field.label)
                        .strong()
                        .color(self.theme.text),
                );
                egui::Frame::NONE
                    .inner_margin(Margin {
                        left: 12,
                        ..Margin::ZERO
                    })
                    .show(ui, |ui| {
                        for child in children {
                            self.field(ui, child);
                        }
                    });
                None
            }
            FieldKind::Unsupported => {
                ui.label(egui::RichText::new(&field.label).color(self.theme.text));
                ui.label(egui::RichText::new(UNSUPPORTED).color(self.theme.text_tertiary));
                None
            }
        };
        if let Some(help) = &field.help {
            ui.label(
                egui::RichText::new(help)
                    .size(self.theme.caption_size)
                    .color(self.theme.text_secondary),
            );
        }
        if let Some(problem) = (self.shown)(&field.pointer) {
            ui.label(
                egui::RichText::new(problem)
                    .size(self.theme.caption_size)
                    .color(self.theme.error),
            );
        }
        if let Some(new) = changed {
            // No value (an item picker's None) removes the key, rather than
            // writing a null the schema would refuse.
            match new.is_null() {
                true => schema::remove(self.value, &field.pointer),
                false => schema::set(self.value, &field.pointer, new),
            }
            self.edits.push(field.pointer.clone());
        }
    }

    /// The items of `kind` the form was given, as they were given.
    fn items_of(&self, kind: &str) -> Vec<(Value, String)> {
        self.items.get(kind).cloned().unwrap_or_default()
    }

    /// A multi-select: a chip for each of `options`, lit when chosen.
    /// Chosen values the options lack are kept, in front.
    fn chips(
        &mut self,
        ui: &mut Ui,
        field: &Field,
        labels: &[String],
        options: &[Value],
        chosen: &[Value],
    ) -> Option<Value> {
        let id = ui.scope_id().with(&field.pointer);
        let mut picked: Vec<bool> = options
            .iter()
            .map(|option| chosen.contains(option))
            .collect();
        let edited = self
            .cx
            .host
            .controls()
            .chips(ui, id, &field.label, labels, &mut picked)
            .changed();
        edited.then(|| {
            let kept = chosen.iter().filter(|value| !options.contains(value));
            let lit = options
                .iter()
                .zip(&picked)
                .filter_map(|(option, on)| on.then_some(option));
            Value::Array(kept.chain(lit).cloned().collect())
        })
    }

    /// An item picker over `ids`: a dropdown for one item (with None),
    /// chips for many. An id the field holds that no item has is shown as
    /// missing, never as None, and keeps its type. Without items to pick
    /// from, one is typed and many are a list of texts, so an item is never
    /// out of reach.
    fn item(
        &mut self,
        ui: &mut Ui,
        field: &Field,
        ids: Vec<(Value, String)>,
        many: bool,
        current: &Value,
    ) -> Option<Value> {
        let id = ui.scope_id().with(&field.pointer);
        if ids.is_empty() && many {
            return self.strings(ui, field, current);
        }
        if ids.is_empty() {
            let mut text = match current.is_null() {
                true => String::new(),
                false => decode::json_text(current),
            };
            let spec = FieldSpec {
                id,
                label: &field.label,
                placeholder: "",
                multiline: false,
                secret: false,
                max_length: None,
            };
            let edited = self
                .cx
                .host
                .controls()
                .text_field(ui, &spec, &mut text)
                .changed();
            return edited.then_some(Value::String(text));
        }
        let held: Vec<Value> = match (many, current) {
            (true, Value::Array(items)) => items.clone(),
            (false, Value::Null) | (true, _) => Vec::new(),
            (false, one) => vec![one.clone()],
        };
        let (mut options, names): (Vec<Value>, Vec<String>) = ids.into_iter().unzip();
        let known = options.len();
        for value in held
            .iter()
            .filter(|value| !options.contains(value))
            .cloned()
            .collect::<Vec<_>>()
        {
            options.push(value);
        }
        let labels: Vec<String> = options
            .iter()
            .enumerate()
            .map(|(at, option)| match at < known {
                true => names[at].clone(),
                false => format!("{} {MISSING}", decode::json_text(option)),
            })
            .collect();
        if many {
            return self.chips(ui, field, &labels, &options, &held);
        }
        let mut shown = vec![NONE.to_owned()];
        shown.extend(labels);
        let mut selected = Some(
            held.first()
                .and_then(|now| options.iter().position(|option| option == now))
                .map_or(0, |at| at + 1),
        );
        let edited = self
            .cx
            .host
            .controls()
            .select(ui, id, &field.label, &shown, &mut selected)
            .changed();
        let at = selected.filter(|_| edited)?;
        Some(
            at.checked_sub(1)
                .map_or(Value::Null, |at| options[at].clone()),
        )
    }

    /// A list of strings: a field per item with Remove, then Add.
    fn strings(&mut self, ui: &mut Ui, field: &Field, current: &Value) -> Option<Value> {
        let mut items: Vec<String> = current
            .as_array()
            .map(|items| items.iter().map(decode::json_text).collect())
            .unwrap_or_default();
        let mut edited = false;
        let mut removed = None;
        ui.label(egui::RichText::new(&field.label).color(self.theme.text));
        for (at, item) in items.iter_mut().enumerate() {
            ui.horizontal_wrapped(|ui| {
                if button(ui, self.cx, REMOVE, ButtonStyle::Plain) {
                    removed = Some(at);
                }
                let spec = FieldSpec {
                    id: ui.scope_id().with((&field.pointer, at)),
                    label: &format!("{} {}", field.label, at + 1),
                    placeholder: "",
                    multiline: false,
                    secret: field.secret,
                    max_length: None,
                };
                edited |= self
                    .cx
                    .host
                    .controls()
                    .text_field(ui, &spec, item)
                    .changed();
            });
        }
        if let Some(at) = removed {
            items.remove(at);
            edited = true;
        }
        if button(ui, self.cx, ADD, ButtonStyle::Plain) {
            items.push(String::new());
            edited = true;
        }
        edited.then(|| Value::Array(items.into_iter().map(Value::String).collect()))
    }
}
