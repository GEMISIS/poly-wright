//! A list of objects in a form ([`FieldKind::Rows`]), edited as a table:
//! a header of its columns, a row per element with a control per column,
//! buttons to move a row up or down or remove it, and one to add a row.
//!
//! Why: live run 2026-11-10: a tile set's tiles could not be entered. The
//! `tile_sheet@1` spec's `tiles` (each a name, a shape and a look) showed
//! as an empty, read-only line, so the user had no way to add a tile and
//! the agent then refused the set for having none.
//!
//! The whole list is one field: a cell's edit changes the list, which is
//! committed through the form's own path ([`Grid::edited`]) when the cell
//! settles, and adding, moving or removing a row commits at once (a tile
//! sheet's order is its tiles' order). Undo, versions and the scope of
//! `ctl.field_edit` see one edit of one field, as for any other.

use egui::{Align, Id, Layout, Pos2, Response, RichText, Sense, Stroke, Ui, WidgetInfo, vec2};
use serde_json::{Map, Value};

use super::{Grid, chosen_after, number_control};
use crate::controls::{self, ButtonStyle, settled};
use crate::fields::{Field, FieldKind, count_of, json_text, number_json, plural, singular};
use crate::theme::Theme;
use crate::views::table::GUTTER;

/// The side of a row's button.
pub const BUTTON: f32 = 22.0;
/// The space between a row's buttons.
pub const BUTTON_GAP: f32 = 2.0;
/// The width of a row's buttons: up, down and remove.
pub const ACTIONS: f32 = BUTTON * 3.0 + BUTTON_GAP * 2.0;

/// One element of the list: its properties by name.
pub type Row = Map<String, Value>;

/// The rows `value` holds: its elements, when each is an object; none for
/// null. `None` for anything else, which the form shows rather than edits
/// (an edit would drop what it can't show).
pub fn rows_of(value: &Value) -> Option<Vec<Row>> {
    match value {
        Value::Null => Some(Vec::new()),
        Value::Array(items) => items.iter().map(|item| item.as_object().cloned()).collect(),
        _ => None,
    }
}

/// `rows` as a read-only form says them: how many, then the first text
/// column's values ("3 tiles: grass, sand, water").
pub fn summary(field: &Field, columns: &[Field], rows: &[Row]) -> String {
    let count = count_of(rows.len(), &singular(&field.label));
    let names: Vec<&str> = columns
        .iter()
        .find(|column| column.kind == FieldKind::Text)
        .map(|column| {
            rows.iter()
                .filter_map(|row| row.get(&column.key).and_then(Value::as_str))
                .filter(|name| !name.is_empty())
                .collect()
        })
        .unwrap_or_default();
    match names.is_empty() {
        true => count,
        false => format!("{count}: {}", names.join(", ")),
    }
}

/// A row added to the list: each required column, and each with a
/// default, at its default, else empty ([`empty`]); the rest left out
/// until they are given.
pub fn new_row(columns: &[Field]) -> Row {
    columns
        .iter()
        .filter(|column| column.required || column.default.is_some())
        .map(|column| {
            let value = column.default.clone().unwrap_or_else(|| empty(column));
            (column.key.clone(), value)
        })
        .collect()
}

/// A column's value before anyone gives one: blank text, the first
/// option, the least number (or zero), off, or no entries.
pub fn empty(column: &Field) -> Value {
    match &column.kind {
        FieldKind::Choice(options) => options.first().cloned().unwrap_or(Value::Null),
        FieldKind::Number | FieldKind::Integer => number_json(column.min.unwrap_or(0.0)),
        FieldKind::Bool => Value::Bool(false),
        FieldKind::Strings | FieldKind::Chips(_) => Value::Array(Vec::new()),
        _ => Value::String(String::new()),
    }
}

/// The narrowest a column gets, by what it edits: a toggle needs a box,
/// a number its digits, a dropdown its option, chips and text more.
pub fn least_width(column: &Field) -> f32 {
    match column.kind {
        FieldKind::Bool => 44.0,
        FieldKind::Number | FieldKind::Integer => 80.0,
        FieldKind::Choice(_) => 110.0,
        FieldKind::Chips(_) => 160.0,
        _ => 120.0,
    }
}

/// How much of the room over their least widths a column takes: text
/// and lists share it, prose taking more; a number, a choice or a toggle
/// keeps its least (a dropdown is no wider for a wider column).
fn weight(column: &Field) -> f32 {
    match (&column.kind, column.multiline) {
        (FieldKind::Text, true) => 3.0,
        (FieldKind::Text | FieldKind::Strings | FieldKind::Chips(_), _) => 2.0,
        _ => 0.0,
    }
}

/// The widths of `columns` in `room`, with [`GUTTER`] between them and
/// the buttons ([`ACTIONS`]) after: each its least, sharing what is over
/// by weight. With no room for their least, they keep it and the table
/// scrolls sideways (the second value), so a narrow pane still reads.
pub fn column_widths(columns: &[Field], room: f32) -> (Vec<f32>, bool) {
    let least: Vec<f32> = columns.iter().map(least_width).collect();
    let used = least.iter().sum::<f32>() + GUTTER * columns.len() as f32 + ACTIONS;
    let over = room - used;
    if over < 0.0 {
        return (least, true);
    }
    // With nothing to share it, the room over is left after the buttons.
    let total = columns.iter().map(weight).sum::<f32>().max(1.0);
    let widths = least
        .iter()
        .zip(columns)
        .map(|(width, column)| width + over * weight(column) / total)
        .collect();
    (widths, false)
}

/// What a row's button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Swap the row at this index with the one above.
    Up(usize),
    /// Swap it with the one below.
    Down(usize),
    /// Take it out.
    Remove(usize),
}

/// `rows` once `action` is done.
pub fn apply(rows: &mut Vec<Row>, action: Action) {
    match action {
        Action::Up(at) => rows.swap(at - 1, at),
        Action::Down(at) => rows.swap(at, at + 1),
        Action::Remove(at) => {
            rows.remove(at);
        }
    }
}

/// Call the control `response` `name` for screen readers: a cell has no
/// label of its own, its column's header says it for everyone else.
fn named(ui: &Ui, response: &Response, name: &str) {
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_label(name));
}

/// What a table did this frame.
#[derive(Debug, Default)]
struct Outcome {
    /// A value or a row changed.
    changed: bool,
    /// The list is to be committed: a cell settled, or a row was added,
    /// moved or removed.
    commit: bool,
}

impl Grid<'_> {
    /// The list `field` as a table of `columns`, reporting the whole list
    /// as the edit; a value that is not a list of objects is only shown.
    pub(super) fn rows(
        &mut self,
        ui: &mut Ui,
        field: &Field,
        id: Id,
        columns: &[Field],
        current: &Value,
    ) {
        let Some(mut rows) = rows_of(current) else {
            self.read_only(ui, field, current);
            return;
        };
        let theme = self.cx.theme;
        let shown = ui.vertical(|ui| {
            // The name sits on its header as a field's on its input.
            ui.spacing_mut().item_spacing.y = theme.label_gap;
            ui.label(RichText::new(&field.label).color(theme.text));
            let (widths, scroll) = column_widths(columns, ui.available_width());
            let mut draw = |ui: &mut Ui| {
                let table = Table {
                    theme,
                    id,
                    columns,
                    widths: &widths,
                    noun: singular(&field.label),
                };
                table.show(ui, &mut rows)
            };
            match scroll {
                true => {
                    egui::ScrollArea::horizontal()
                        .id_salt(id.with("scroll"))
                        .show(ui, draw)
                        .inner
                }
                false => draw(ui),
            }
        });
        let outcome = shown.inner;
        if outcome.changed || outcome.commit {
            let value = Value::Array(rows.into_iter().map(Value::Object).collect());
            self.edited(field, value, outcome.commit);
        }
    }
}

/// One table's drawing context.
struct Table<'a> {
    theme: &'a Theme,
    id: Id,
    columns: &'a [Field],
    widths: &'a [f32],
    /// What one row is, as "tile".
    noun: String,
}

impl Table<'_> {
    /// The header, a line per row, and Add; edits `rows` in place.
    fn show(&self, ui: &mut Ui, rows: &mut Vec<Row>) -> Outcome {
        let mut outcome = Outcome::default();
        let mut action = None;
        let count = rows.len();
        if count > 0 {
            self.header(ui);
        }
        ui.spacing_mut().item_spacing.y = self.theme.gap;
        for (at, row) in rows.iter_mut().enumerate() {
            ui.horizontal_top(|ui| {
                let spacing = ui.spacing().item_spacing.x;
                ui.spacing_mut().item_spacing.x = GUTTER;
                for (column, width) in self.columns.iter().zip(self.widths) {
                    let layout = Layout::top_down(Align::Min);
                    ui.allocate_ui_with_layout(vec2(*width, 0.0), layout, |ui| {
                        ui.set_width(*width);
                        ui.spacing_mut().item_spacing.x = spacing;
                        let id = self.id.with(at).with(&column.key);
                        let name = format!("{} {}", column.label, at + 1);
                        let (value, settles) = cell(ui, column, id, &name, row.get(&column.key));
                        if let Some(value) = value {
                            row.insert(column.key.clone(), value);
                            outcome.changed = true;
                        }
                        outcome.commit |= settles;
                    });
                }
                ui.spacing_mut().item_spacing.x = spacing;
                action = self.buttons(ui, at, count).or(action);
            });
        }
        if count == 0 {
            let none = format!("No {} yet", plural(&self.noun));
            ui.label(
                RichText::new(none)
                    .size(self.theme.caption_size)
                    .color(self.theme.text_tertiary),
            );
        }
        let add = format!("Add {}", self.noun);
        if controls::button(ui, &add, ButtonStyle::Secondary, true).clicked() {
            rows.push(new_row(self.columns));
            outcome.changed = true;
        }
        if let Some(action) = action {
            apply(rows, action);
            outcome.changed = true;
            outcome.commit = true;
        }
        outcome
    }

    /// The columns' names, each over its column, its description on hover.
    fn header(&self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GUTTER;
            for (column, width) in self.columns.iter().zip(self.widths) {
                let layout = Layout::top_down(Align::Min);
                ui.allocate_ui_with_layout(vec2(*width, 0.0), layout, |ui| {
                    ui.set_width(*width);
                    let text = RichText::new(&column.label)
                        .size(self.theme.caption_size)
                        .color(self.theme.text_secondary);
                    let label = ui.add(egui::Label::new(text).truncate());
                    if let Some(help) = &column.help {
                        label.on_hover_text(help);
                    }
                });
            }
        });
    }

    /// Row `at`'s buttons, of `count` rows: up (not the first), down (not
    /// the last) and remove; what was pressed.
    fn buttons(&self, ui: &mut Ui, at: usize, count: usize) -> Option<Action> {
        let noun = &self.noun;
        let row = at + 1;
        let buttons = [
            (format!("Move {noun} {row} up"), at > 0, Action::Up(at)),
            (
                format!("Move {noun} {row} down"),
                row < count,
                Action::Down(at),
            ),
            (format!("Remove {noun} {row}"), true, Action::Remove(at)),
        ];
        let mut pressed = None;
        ui.allocate_ui_with_layout(
            vec2(ACTIONS, 0.0),
            Layout::left_to_right(Align::Min),
            |ui| {
                ui.spacing_mut().item_spacing.x = BUTTON_GAP;
                for (words, enabled, action) in buttons {
                    if icon_button(ui, self.theme, action, &words, enabled).clicked() {
                        pressed = Some(action);
                    }
                }
            },
        );
        pressed
    }
}

/// A row's button, [`BUTTON`] square: a chevron up or down, or a cross
/// for remove, drawn rather than typed (a font may lack the arrows), its
/// `words` on hover and for screen readers. A disabled one is faint and
/// can't be pressed.
fn icon_button(ui: &mut Ui, theme: &Theme, action: Action, words: &str, enabled: bool) -> Response {
    let sense = match enabled {
        true => Sense::click(),
        false => Sense::hover(),
    };
    let (rect, response) = ui.allocate_exact_size(vec2(BUTTON, BUTTON), sense);
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, enabled, words));
    let hovered = enabled && response.hovered();
    if hovered {
        ui.painter()
            .rect_filled(rect, f32::from(theme.radius), theme.raised_hover);
    }
    let color = match (enabled, hovered) {
        (false, _) => theme.text_tertiary.gamma_multiply(0.5),
        (true, true) => theme.text,
        (true, false) => theme.text_secondary,
    };
    let stroke = Stroke::new(1.5, color);
    let c = rect.center();
    let lines: Vec<[Pos2; 2]> = match action {
        Action::Up(_) | Action::Down(_) => {
            // A chevron: its point up, or flipped down.
            let flip = if matches!(action, Action::Up(_)) {
                1.0
            } else {
                -1.0
            };
            let tip = c - vec2(0.0, 2.5 * flip);
            vec![
                [tip, c + vec2(-4.5, 2.5 * flip)],
                [tip, c + vec2(4.5, 2.5 * flip)],
            ]
        }
        Action::Remove(_) => vec![
            [c - vec2(4.0, 4.0), c + vec2(4.0, 4.0)],
            [c + vec2(-4.0, 4.0), c + vec2(4.0, -4.0)],
        ],
    };
    for line in lines {
        ui.painter().line_segment(line, stroke);
    }
    response.on_hover_text(words)
}

/// One cell: `column`'s control for `value`, unlabelled (its header says
/// what it is; screen readers hear `name`). The value it holds when the
/// user changed it, and whether it settled ([`settled`]) or was picked.
fn cell(
    ui: &mut Ui,
    column: &Field,
    id: Id,
    name: &str,
    value: Option<&Value>,
) -> (Option<Value>, bool) {
    let current = value.cloned().unwrap_or(Value::Null);
    match &column.kind {
        FieldKind::Choice(options) => {
            let labels: Vec<String> = options.iter().map(json_text).collect();
            let mut selected = options.iter().position(|option| *option == current);
            let response = controls::select(ui, id, "", &labels, &mut selected);
            named(ui, &response, name);
            let picked = selected
                .and_then(|at| options.get(at))
                .filter(|_| response.changed())
                .cloned();
            let commit = picked.is_some();
            (picked, commit)
        }
        FieldKind::Number | FieldKind::Integer => {
            let (response, number) = number_control(ui, column, "", &current);
            named(ui, &response, name);
            (response.changed().then_some(number), settled(&response))
        }
        FieldKind::Bool => {
            let mut on = current.as_bool().unwrap_or(false);
            let response = controls::toggle(ui, "", &mut on);
            named(ui, &response, name);
            let changed = response.changed();
            (changed.then_some(Value::Bool(on)), changed)
        }
        FieldKind::Chips(options) => {
            let labels: Vec<String> = options.iter().map(json_text).collect();
            let chosen = current.as_array().map(Vec::as_slice).unwrap_or_default();
            let mut picked: Vec<bool> = options
                .iter()
                .map(|option| chosen.contains(option))
                .collect();
            let changed = controls::chips(ui, id, "", &labels, &mut picked).changed();
            let value = changed.then(|| chosen_after(options, chosen, &picked));
            (value, changed)
        }
        FieldKind::Strings => {
            // One line, the entries split by ", ": joined and split back
            // as typed, so typing a comma doesn't lose it.
            let mut text = current
                .as_array()
                .map(|items| items.iter().map(json_text).collect::<Vec<_>>().join(", "))
                .unwrap_or_default();
            let response = controls::text_field(ui, id, "", &column.label, false, &mut text);
            named(ui, &response, name);
            let entries = || match text.is_empty() {
                true => Value::Array(Vec::new()),
                false => Value::Array(text.split(", ").map(Value::from).collect()),
            };
            (response.changed().then(entries), settled(&response))
        }
        _ => {
            let mut text = json_text(&current);
            let response =
                controls::text_field(ui, id, "", &column.label, column.multiline, &mut text);
            named(ui, &response, name);
            (
                response.changed().then_some(Value::String(text)),
                settled(&response),
            )
        }
    }
}

#[cfg(test)]
mod tests;
