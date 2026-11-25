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
//! settles, and adding (at its defaults), moving or removing a row commits
//! at once (a tile sheet's order is its tiles' order; a row added and left
//! as it is is still a row). Undo, versions and the scope of
//! `ctl.field_edit` see one edit of one field, as for any other.

use egui::text::{CCursor, CCursorRange};
use egui::{Align, Id, Layout, Pos2, Response, RichText, Sense, Stroke, Ui, WidgetInfo, vec2};
use panel_spec::schema::plain::plain;
use panel_spec::schema::start::{self, Names};
use serde_json::Value;

use super::Grid;
use super::control::{self, Place};
use crate::controls::{self, ButtonStyle};
use crate::fields::{Field, FieldKind, count_rows, plural, row_noun};
use crate::theme::Theme;
use crate::views::table::GUTTER;

/// The side of a row's button.
pub const BUTTON: f32 = 22.0;
/// The space between a row's buttons.
pub const BUTTON_GAP: f32 = 2.0;
/// The width of a row's buttons: up, down and remove.
pub const ACTIONS: f32 = BUTTON * 3.0 + BUTTON_GAP * 2.0;

/// The rows `value` holds, as it holds them (nothing is copied to draw
/// them): its elements, when each is an object; none for null. `None` for
/// anything else, which the form shows rather than edits (an edit would
/// drop what it can't show).
pub fn rows_of(value: &Value) -> Option<&[Value]> {
    match value {
        Value::Null => Some(&[]),
        Value::Array(items) if items.iter().all(Value::is_object) => Some(items),
        _ => None,
    }
}

/// `rows` as a read-only form says them: how many, then the first text
/// column's values ("3 tiles: grass, sand, water").
pub fn summary(field: &Field, columns: &[Field], rows: &[Value]) -> String {
    let count = count_rows(rows.len(), &field.label, field.each.as_deref());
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

/// A row added to the list of `noun`s beside `rows`, by the schema of
/// one row (`items`): what the shared rule starts it with
/// ([`panel_spec::schema::start`]), so it fits the list's own rules (a
/// tile whose name has a pattern is `tile_1`, not blank). Or why no row
/// can start, as the kind's author is told it: the kind then says how
/// one does.
pub fn new_row(items: &Value, noun: &str, rows: &[Value]) -> Result<Value, String> {
    let taken = |key: &str, name: &str| start::held(rows, key, name);
    start::start(items, &Names::of_rows(noun, &taken))
        .map(Value::Object)
        .map_err(|error| {
            let column = error.pointer.trim_start_matches('/');
            format!("A {noun} can't be added: its {column:?} {}", error.message)
        })
}

/// What the person is told under an Add button no row can start for:
/// nothing they did, and who fixes it. The reason, in the kind's own
/// terms, shows on hover and in the panel's problems.
pub fn stuck_caption(noun: &str) -> String {
    format!(
        "A {noun} can't be added yet: this list's setup needs a fix. Ask the Project Agent to \
         fix this panel."
    )
}

/// What is said after a cell's problem: its list is held until it fits.
pub const HELD: &str = "This list isn't saved until that's fixed.";

/// What is wrong with the cells of `rows`, a list of `noun`s, by the
/// schema of their list (`list`): the row, the column's key and what is
/// wrong, once for each cell whose value the list's own rules refuse (a
/// name off its pattern, a name another row has). Said by the cell in
/// words for the person typing ([`plain`]: what to type, never a
/// pattern), and a list with any is not saved until it has none
/// ([`HELD`]): what a save would refuse is said where it is typed, not in
/// an error over the panel.
pub fn cell_problems(list: &Value, noun: &str, rows: &[Value]) -> Vec<(usize, String, String)> {
    let mut found: Vec<(usize, String, String)> = Vec::new();
    for error in panel_spec::schema::validate(list, &Value::Array(rows.to_vec())) {
        // A cell's pointer is `/<row>/<column>`, perhaps with more after.
        let mut tokens = error.pointer.splitn(4, '/').skip(1);
        let at = tokens.next().and_then(|at| at.parse::<usize>().ok());
        let Some((at, key)) = at.zip(tokens.next()) else {
            continue;
        };
        if found
            .iter()
            .any(|(row, column, _)| *row == at && column == key)
        {
            continue;
        }
        let property = &list["items"]["properties"][key];
        let value = &rows[at][key];
        // A value that fits its own column breaks a rule of the list:
        // the one it has is each row named once.
        let said = plain(property, value).unwrap_or_else(|| {
            let name = crate::fields::json_text(value);
            format!("Another {noun} is already called {name}.")
        });
        found.push((at, key.to_owned(), format!("{said} {HELD}")));
    }
    found
}

/// Give the text cell `id`, holding `text`, the keyboard with all of it
/// selected: a row just added is renamed by typing, its starting name
/// (`tile_1`) replaced, not typed after.
fn select_all(ui: &Ui, id: Id, text: &Value) {
    ui.memory_mut(|memory| memory.request_focus(id));
    let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    let end = CCursor::new(crate::fields::json_text(text).chars().count());
    state
        .cursor
        .set_char_range(Some(CCursorRange::two(CCursor::new(0), end)));
    state.store(ui.ctx(), id);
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
/// the buttons ([`ACTIONS`]) after. Each gets its least, then what its
/// values `want` beyond it (the longest look, not the shortest name: at
/// 960 points a tile's look was cut off while its name had room to
/// spare), all of it when there is room; what is still over is shared by
/// weight. When they want more than there is, the ones that want least
/// are given theirs first and the rest share what is left evenly: a
/// tile's name reads whole beside a look that is cut either way (live,
/// the names of 21 tiles got a fifth of what they wanted, as the looks
/// did, and `ground_inner_bottom_left` and `..._right` read the same).
/// With no room for their least, they keep it and the table scrolls
/// sideways (the second value), so a narrow pane still reads.
pub fn column_widths(columns: &[Field], want: &[f32], room: f32) -> (Vec<f32>, bool) {
    let least: Vec<f32> = columns.iter().map(least_width).collect();
    let used = least.iter().sum::<f32>() + GUTTER * columns.len() as f32 + ACTIONS;
    let over = room - used;
    if over < 0.0 {
        return (least, true);
    }
    let short: Vec<f32> = least
        .iter()
        .zip(want)
        .map(|(least, want)| (want - least).max(0.0))
        .collect();
    let wanted: f32 = short.iter().sum();
    if wanted > over {
        let mut order: Vec<usize> = (0..short.len()).collect();
        order.sort_by(|a, b| short[*a].total_cmp(&short[*b]));
        let mut widths = least;
        let mut left = over;
        for (done, at) in order.iter().enumerate() {
            let given = short[*at].min(left / (order.len() - done) as f32);
            widths[*at] += given;
            left -= given;
        }
        return (widths, false);
    }
    // With nothing to share it, the room over is left after the buttons.
    let left = over - wanted;
    let total = columns.iter().map(weight).sum::<f32>().max(1.0);
    let widths = least
        .iter()
        .zip(&short)
        .zip(columns)
        .map(|((least, short), column)| least + short + left * weight(column) / total)
        .collect();
    (widths, false)
}

/// How wide each of `columns` wants to be to show its values in `rows`
/// whole: the widest one's text and the field's padding for text, its
/// least ([`least_width`]) for anything else.
fn wants(ui: &Ui, columns: &[Field], rows: &[Value]) -> Vec<f32> {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let padding = ui.spacing().button_padding.x * 2.0 + 8.0;
    columns
        .iter()
        .map(|column| {
            let least = least_width(column);
            match column.kind {
                FieldKind::Text => rows
                    .iter()
                    .filter_map(|row| row.get(&column.key).and_then(Value::as_str))
                    .map(|text| crate::fit::natural(ui, text, font.clone()) + padding)
                    .fold(least, f32::max),
                _ => least,
            }
        })
        .collect()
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

/// `rows` once `action` is done; a row past either end (the first moved
/// up, the last down, one that isn't there) is left as it is.
pub fn apply(rows: &mut Vec<Value>, action: Action) {
    let count = rows.len();
    match action {
        Action::Up(at) if (1..count).contains(&at) => rows.swap(at - 1, at),
        Action::Down(at) if at + 1 < count => rows.swap(at, at + 1),
        Action::Remove(at) if at < count => {
            rows.remove(at);
        }
        _ => {}
    }
}

/// What a table did this frame.
#[derive(Debug, Default)]
struct Outcome {
    /// What its cells changed: the row, the column's key, the new value.
    cells: Vec<(usize, String, Value)>,
    /// The row that was added ([`new_row`]).
    added: Option<Value>,
    /// A row's button was pressed.
    action: Option<Action>,
    /// The list is to be committed: a cell settled, or a row was added,
    /// moved or removed.
    commit: bool,
}

impl Outcome {
    /// `rows` with what was done to them, or `None` when nothing was: only
    /// then are they copied.
    fn applied(self, rows: &[Value]) -> Option<Value> {
        if self.cells.is_empty() && self.added.is_none() && self.action.is_none() && !self.commit {
            return None;
        }
        let mut rows = rows.to_vec();
        // Each is an object ([`rows_of`]) the cell was drawn from.
        for (at, key, value) in self.cells {
            rows[at][key.as_str()] = value;
        }
        rows.extend(self.added);
        if let Some(action) = self.action {
            apply(&mut rows, action);
        }
        Some(Value::Array(rows))
    }
}

impl Grid<'_> {
    /// What `column` holds while a row leaves it empty, as text: the
    /// value of the item's field it inherits ([`Field::inherits`]), the
    /// item's own or else that field's default in the kind's schema.
    fn inherited(&self, column: &Field) -> Option<String> {
        let from = column.inherits.as_deref()?;
        let own = self.item.fields.get(from).filter(|value| !value.is_null());
        let schema = self.cx.host.kind_schema(&self.item.kind);
        let default = schema
            .as_ref()
            .and_then(|schema| schema.pointer(&format!("/properties/{from}/default")));
        own.or(default).map(crate::fields::json_text)
    }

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
        let Some(rows) = rows_of(current) else {
            self.read_only(ui, field, current);
            return;
        };
        let theme = self.cx.theme;
        let list = field.schema.as_ref().unwrap_or(&Value::Null);
        let noun = row_noun(&field.label, field.each.as_deref()).unwrap_or_else(|| "row".into());
        let shown = ui.vertical(|ui| {
            // The name sits on its header as a field's on its input.
            ui.spacing_mut().item_spacing.y = theme.label_gap;
            ui.label(RichText::new(&field.label).color(theme.text));
            // A column that takes one of the item's values while a row
            // leaves it empty says that value in the empty cell.
            let inheriting: Vec<Field> = columns
                .iter()
                .map(|column| Field {
                    hint: self.inherited(column).or_else(|| column.hint.clone()),
                    ..column.clone()
                })
                .collect();
            let columns = inheriting.as_slice();
            let want = wants(ui, columns, rows);
            let (widths, scroll) = column_widths(columns, &want, ui.available_width());
            let start = new_row(&list["items"], &noun, rows);
            let problems = cell_problems(list, &noun, rows);
            let table = Table {
                start: &start,
                problems: &problems,
                theme,
                id,
                columns,
                widths: &widths,
                noun: &noun,
            };
            match scroll {
                true => {
                    egui::ScrollArea::horizontal()
                        .id_salt(id.with("scroll"))
                        .show(ui, |ui| table.show(ui, rows))
                        .inner
                }
                false => table.show(ui, rows),
            }
        });
        let commit = shown.inner.commit;
        if let Some(value) = shown.inner.applied(rows) {
            // Held as a draft while a cell breaks the list's rules: the
            // cell says what is wrong, and nothing is sent to be refused.
            let fits =
                rows_of(&value).is_some_and(|rows| cell_problems(list, &noun, rows).is_empty());
            self.edited(field, value, commit && fits);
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
    noun: &'a str,
    /// The row Add adds ([`new_row`]), or why it can't add one.
    start: &'a Result<Value, String>,
    /// What is wrong with its cells ([`cell_problems`]).
    problems: &'a [(usize, String, String)],
}

impl Table<'_> {
    /// The header, a line per row, and Add; what the user did to `rows`.
    fn show(&self, ui: &mut Ui, rows: &[Value]) -> Outcome {
        let mut outcome = Outcome::default();
        let count = rows.len();
        if count > 0 {
            self.header(ui);
        }
        ui.spacing_mut().item_spacing.y = self.theme.gap;
        // The row Add just added, until it is drawn: its first text cell
        // is given the keyboard, its starting text selected.
        let fresh_id = self.id.with("fresh");
        let fresh: Option<usize> = ui.data(|data| data.get_temp(fresh_id));
        let renamed = self
            .columns
            .iter()
            .find(|column| column.kind == FieldKind::Text)
            .map(|column| column.key.as_str());
        if fresh.is_some_and(|fresh| fresh < count) {
            ui.data_mut(|data| data.remove::<usize>(fresh_id));
        }
        for (at, row) in rows.iter().enumerate() {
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
                        let value = column.held(row.get(&column.key)).unwrap_or(&Value::Null);
                        if fresh == Some(at) && renamed == Some(column.key.as_str()) {
                            select_all(ui, id, value);
                        }
                        let edit = control::control(ui, column, id, Place::Cell(&name), value);
                        if let Some(edit) = edit {
                            if edit.changed {
                                outcome.cells.push((at, column.key.clone(), edit.value));
                            }
                            outcome.commit |= edit.commit;
                        }
                        let wrong = self
                            .problems
                            .iter()
                            .find(|(row, key, _)| *row == at && *key == column.key);
                        if let Some((_, _, why)) = wrong {
                            ui.label(
                                RichText::new(why)
                                    .size(self.theme.caption_size)
                                    .color(self.theme.error),
                            );
                        }
                    });
                }
                ui.spacing_mut().item_spacing.x = spacing;
                if let Some(action) = self.buttons(ui, at, count) {
                    outcome.action = Some(action);
                    outcome.commit = true;
                }
            });
        }
        if count == 0 {
            let none = format!("No {} yet", plural(self.noun));
            ui.label(
                RichText::new(none)
                    .size(self.theme.caption_size)
                    .color(self.theme.text_tertiary),
            );
        }
        let add = format!("Add {}", self.noun);
        // Never a row the list's own rules refuse: a list no row can
        // start for says why instead of failing when pressed.
        let pressed = controls::button(ui, &add, ButtonStyle::Secondary, self.start.is_ok());
        match self.start {
            // Committed at once, as it starts: a row the user adds and
            // leaves as it is still counts (live run 2026-11-10's tile set
            // was refused for having no tiles).
            Ok(row) if pressed.clicked() => {
                outcome.added = Some(row.clone());
                outcome.commit = true;
                ui.data_mut(|data| data.insert_temp(fresh_id, count));
            }
            Ok(_) => {}
            Err(why) => {
                ui.label(
                    RichText::new(stuck_caption(self.noun))
                        .size(self.theme.caption_size)
                        .color(self.theme.text_tertiary),
                )
                .on_hover_text(why);
            }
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
        let noun = self.noun;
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

#[cfg(test)]
mod tests;
