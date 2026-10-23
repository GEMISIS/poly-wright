//! The table element: a raised card with a header row, soft stripes and a
//! hover tint, cells cut with an ellipsis that show in full on hover, and
//! number columns on the right. Its columns fit its width; only when even
//! cut short they cannot does the table scroll sideways, inside itself. Sortable by a header click; a row click
//! emits `select` and `click` with `{"row": n}` (the row's index in the
//! data, whatever the sort), or, for a keyed row (one with a `$key`, as a
//! `selection` builtin's rows are), `{"key": k, "seq": n}` and never its
//! place: `seq` counts the picks, so picking the same row again reads as a
//! new pick. The open row is the one marked `$selected`, else the one last
//! picked. Long tables draw only the rows in view.

use std::cmp::Ordering;

use egui::{Color32, FontId, Id, Margin, Rect, Sense, Stroke, Ui, pos2, vec2};
use serde_json::json;

use crate::decode::{self, Grid};
use crate::elements::{Cx, El};
use crate::fit;
use crate::theme::Theme;
use crate::view::ElemState;

/// A row's height.
pub const ROW: f32 = 30.0;
/// The header's height.
pub const HEADER: f32 = 30.0;
/// The tallest the rows grow before they scroll, when the table names no
/// height.
pub const MAX_ROWS_HEIGHT: f32 = 400.0;
/// The space either side of a cell's text.
const PAD: f32 = 10.0;
/// The narrowest a crowded column gets while there is room for it.
pub const MIN_COLUMN: f32 = 56.0;
/// The narrowest a column is cut to (room for a few letters and the
/// ellipsis) before the table scrolls sideways instead.
pub const TIGHTEST: f32 = 2.0 * PAD + 24.0;
/// The widest a column gets while the table scrolls sideways.
pub const SCROLLED_COLUMN: f32 = 240.0;
/// How many rows are measured to size the columns.
const MEASURED: usize = 200;
/// What an empty table says when it names nothing.
pub const NO_ROWS: &str = "No rows";
/// What marks the sorted column, ascending and descending.
pub const SORT_MARKS: [&str; 2] = [" ^", " v"];

/// Rows and columns.
pub(crate) fn table(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let theme = cx.host.theme().clone();
    let columns = el.element.prop("columns");
    let grid = match cx.value(el.node, "value") {
        Some(payload) => decode::table_of(payload, columns),
        None => Ok(decode::grid(empty_table(), columns)),
    };
    let grid = match grid {
        Ok(grid) => grid,
        Err(why) => {
            ui.label(egui::RichText::new(why).color(theme.error));
            return;
        }
    };
    let sortable = el.bool("sortable", false);
    let sort = cx.state(el.key).sort.filter(|_| sortable);
    let order = sorted(&grid, sort);
    let numeric: Vec<bool> = (0..grid.columns.len())
        .map(|column| is_right(&grid, column))
        .collect();
    let max_height = el
        .f64("height")
        .map_or(MAX_ROWS_HEIGHT, |height| height as f32 - HEADER);
    let picked = picked(&grid, cx.state(el.key));
    let id = el.id();
    let mut out = Out::default();
    egui::Frame::NONE
        .fill(theme.raised)
        .stroke(Stroke::new(1.0, theme.hairline))
        .corner_radius(theme.radius)
        .inner_margin(Margin::same(4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let room = ui.available_width();
            let widths = widths(ui, &theme, &grid, room);
            let across: f32 = widths.iter().sum();
            let view = View {
                id,
                theme: &theme,
                grid: &grid,
                widths: &widths,
                numeric: &numeric,
                picked,
            };
            let mut body = |ui: &mut Ui| {
                out.header = header(ui, &view, sort, sortable);
                if grid.rows.is_empty() {
                    out.empty = empty(ui, &theme, el.str("empty").unwrap_or(NO_ROWS));
                    return;
                }
                egui::ScrollArea::vertical()
                    .id_salt(id.with("rows"))
                    .max_height(max_height)
                    .auto_shrink([false, true])
                    .show_rows(ui, ROW, order.len(), |ui, shown| {
                        for at in shown {
                            if row(ui, &view, at, order[at]) {
                                out.row = Some(order[at]);
                            }
                        }
                    });
            };
            if across > room + 0.5 {
                // Too many columns to fit even cut short: they scroll
                // sideways, inside the table.
                egui::ScrollArea::horizontal()
                    .id_salt(id.with("across"))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.set_width(across);
                        body(ui);
                    });
            } else {
                body(ui);
            }
        });
    if let Some(column) = out.header {
        let descending = sort.is_some_and(|(have, down)| have == column && !down);
        cx.state(el.key).sort = Some((column, descending));
    }
    if out.empty {
        cx.pointer(ui, el.node, "click", None);
    }
    if let Some(index) = out.row {
        let state = cx.state(el.key);
        let hit = match grid.keys.get(index).cloned().flatten() {
            Some(key) => {
                state.picks += 1;
                state.row_key = Some(key.clone());
                json!({"key": key, "seq": state.picks})
            }
            None => {
                state.row = Some(index);
                json!({"row": index})
            }
        };
        cx.pointer(ui, el.node, "select", Some(hit.clone()));
        cx.pointer(ui, el.node, "click", Some(hit));
    }
}

/// The open row, by its index in the data: the one marked `$selected`;
/// else, in keyed rows, the one keyed as last picked (wherever it is now);
/// else the one last picked.
fn picked(grid: &Grid, state: &ElemState) -> Option<usize> {
    if grid.marked.is_some() {
        return grid.marked;
    }
    match grid.keys.iter().any(Option::is_some) {
        true => {
            let key = state.row_key.as_deref()?;
            grid.keys.iter().position(|row| row.as_deref() == Some(key))
        }
        false => state.row,
    }
}

/// What an empty table says, `empty`; whether it was clicked.
fn empty(ui: &mut Ui, theme: &Theme, empty: &str) -> bool {
    // Wrapped to the table's width, so a narrow table says all of it.
    let width = ui.available_width();
    let galley = ui.painter().layout(
        empty.to_owned(),
        theme.font(theme.body_size),
        theme.text_tertiary,
        (width - 2.0 * PAD).max(1.0),
    );
    let height = (galley.size().y + ROW - theme.body_size).max(ROW);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let top = rect.center().y - galley.size().y / 2.0;
    ui.painter()
        .galley(pos2(rect.left() + PAD, top), galley, theme.text_tertiary);
    let name = empty.to_owned();
    response.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Label, true, name.clone()));
    response.clicked()
}

/// A table with no rows.
fn empty_table() -> pipeui_core::wellknown::Table {
    pipeui_core::wellknown::Table {
        columns: Vec::new(),
        rows: Vec::new(),
    }
}

/// What the user did in a table this frame.
#[derive(Default)]
struct Out {
    /// A header clicked, to sort by.
    header: Option<usize>,
    /// A row clicked, by its index in the data.
    row: Option<usize>,
    /// The empty table clicked.
    empty: bool,
}

/// What every row needs.
struct View<'a> {
    /// The table's id.
    id: Id,
    /// The look.
    theme: &'a Theme,
    /// The data.
    grid: &'a Grid,
    /// Each column's width.
    widths: &'a [f32],
    /// Which columns sit on the right.
    numeric: &'a [bool],
    /// The picked row, by its index in the data.
    picked: Option<usize>,
}

/// Whether a column's cells sit on the right: its `align` says so, or it
/// is a number column.
fn is_right(grid: &Grid, column: usize) -> bool {
    match grid.columns[column].align.as_deref() {
        Some("end") => true,
        Some(_) => false,
        None => {
            grid.columns[column].kind.as_deref() == Some("number")
                || decode::is_numeric(&grid.rows, column)
        }
    }
}

/// The row order: by `sort`'s column (numbers as numbers), else as given.
pub fn sorted(grid: &Grid, sort: Option<(usize, bool)>) -> Vec<usize> {
    let mut order: Vec<usize> = (0..grid.rows.len()).collect();
    let Some((column, descending)) = sort else {
        return order;
    };
    let cell = |row: usize| grid.rows[row].get(column).map_or("", String::as_str);
    order.sort_by(|a, b| {
        let (a, b) = (cell(*a), cell(*b));
        let ordering = match (decode::numeric(a), decode::numeric(b)) {
            (Some(a), Some(b)) => a.partial_cmp(&b).unwrap_or(Ordering::Equal),
            _ => a.cmp(b),
        };
        if descending {
            ordering.reverse()
        } else {
            ordering
        }
    });
    order
}

/// The header: each column's heading; a click on one sorts by it when
/// `sortable`.
fn header(
    ui: &mut Ui,
    view: &View<'_>,
    sort: Option<(usize, bool)>,
    sortable: bool,
) -> Option<usize> {
    let theme = view.theme;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEADER), Sense::hover());
    let mut x = rect.left();
    let mut clicked = None;
    for (index, (column, width)) in view.grid.columns.iter().zip(view.widths).enumerate() {
        let mark = match sort {
            Some((have, down)) if have == index => SORT_MARKS[usize::from(down)],
            _ => "",
        };
        let label = format!("{}{mark}", column.label.as_deref().unwrap_or(&column.key));
        let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(*width, HEADER));
        let sense = if sortable {
            Sense::click()
        } else {
            Sense::hover()
        };
        let cell = Cell {
            rect: cell,
            value: &label,
            font: theme.font(theme.caption_size),
            color: theme.text_secondary,
            right: view.numeric[index],
            sense,
        };
        let response = cell.show(ui, view.id.with(("heading", index)));
        if response.clicked() {
            clicked = Some(index);
        }
        x += width;
    }
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, theme.hairline),
    );
    clicked
}

/// Row `at` (data row `index`): striped, tinted under the pointer or when
/// picked. Whether it was clicked.
fn row(ui: &mut Ui, view: &View<'_>, at: usize, index: usize) -> bool {
    let theme = view.theme;
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    let band = rect.shrink2(vec2(0.0, 1.0));
    let tint = if view.picked == Some(index) {
        theme.accent.gamma_multiply(0.22)
    } else if response.hovered() {
        theme.raised_hover
    } else if at % 2 == 1 {
        theme.raised_hover.gamma_multiply(0.55)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(band, 4.0, tint);
    let mut x = rect.left();
    let cells = &view.grid.rows[index];
    for (column, (value, width)) in cells.iter().zip(view.widths).enumerate() {
        let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(*width, ROW));
        let cell = Cell {
            rect: cell,
            value,
            font: theme.font(theme.body_size),
            color: theme.text,
            right: view.numeric[column],
            sense: Sense::hover(),
        };
        cell.show(ui, view.id.with(("cell", index, column)));
        x += width;
    }
    response.clicked()
}

/// One cell of the header or a row.
struct Cell<'a> {
    /// Where it is.
    rect: Rect,
    /// What it says.
    value: &'a str,
    /// Its type.
    font: FontId,
    /// Its color.
    color: Color32,
    /// Whether it sits on the right, as numbers do.
    right: bool,
    /// What it senses.
    sense: Sense,
}

impl Cell<'_> {
    /// Its text on one line, cut where it does not fit and then shown in
    /// full on hover.
    fn show(self, ui: &mut Ui, id: Id) -> egui::Response {
        let room = (self.rect.width() - 2.0 * PAD).max(0.0);
        let (galley, cut) = fit::line(ui, self.value, self.font, room);
        let x = if self.right {
            self.rect.right() - PAD - galley.size().x
        } else {
            self.rect.left() + PAD
        };
        let at = pos2(x, self.rect.center().y - galley.size().y / 2.0);
        ui.painter().galley(at, galley, self.color);
        let response = ui.interact(self.rect, id, self.sense);
        // Copy (Cmd/Ctrl+C) with the pointer over a cell copies its text:
        // painted text can't be selected like a label.
        let copy = ui.input(|input| input.events.contains(&egui::Event::Copy));
        if response.hovered() && copy {
            ui.ctx().copy_text(self.value.to_owned());
        }
        let name = self.value.to_owned();
        response
            .widget_info(move || egui::WidgetInfo::labeled(egui::Role::Label, true, name.clone()));
        match cut {
            true => response.on_hover_text(self.value),
            false => response,
        }
    }
}

/// Each column's width in `room`: see [`columns`].
fn widths(ui: &Ui, theme: &Theme, grid: &Grid, room: f32) -> Vec<f32> {
    let natural: Vec<f32> = grid
        .columns
        .iter()
        .enumerate()
        .map(|(index, column)| {
            let label = column.label.as_deref().unwrap_or(&column.key);
            let heading = fit::natural(ui, label, theme.font(theme.caption_size)) + 16.0;
            grid.rows
                .iter()
                .take(MEASURED)
                .filter_map(|row| row.get(index))
                .map(|cell| fit::natural(ui, cell, theme.font(theme.body_size)))
                .fold(heading, f32::max)
                .max(MIN_COLUMN - 2.0 * PAD)
                + 2.0 * PAD
        })
        .collect();
    columns(&natural, room)
}

/// The widths of columns of `natural` widths in `room`: [`share`]d so they
/// fit, cut short down to [`TIGHTEST`]; when even that is too wide, each
/// as wide as its text up to [`SCROLLED_COLUMN`], and the table scrolls
/// sideways.
pub fn columns(natural: &[f32], room: f32) -> Vec<f32> {
    match room / natural.len().max(1) as f32 >= TIGHTEST {
        true => share(natural, room),
        false => natural
            .iter()
            .map(|width| width.min(SCROLLED_COLUMN))
            .collect(),
    }
}

/// How columns of `natural` widths share `room`, never more than `room`
/// in all: scaled up when they all fit; otherwise the narrow ones keep
/// theirs and the wide ones share the rest in proportion, none narrower
/// than [`MIN_COLUMN`] (or an equal share of `room`, when that is less).
pub fn share(natural: &[f32], room: f32) -> Vec<f32> {
    let total: f32 = natural.iter().sum();
    if total <= room {
        return natural.iter().map(|width| width * room / total).collect();
    }
    let fair = room / natural.len() as f32;
    let least = MIN_COLUMN.min(fair);
    let mut pinned: Vec<Option<f32>> = natural
        .iter()
        .map(|width| (*width <= fair).then_some(*width))
        .collect();
    loop {
        let kept: f32 = pinned.iter().flatten().sum();
        let free: f32 = natural
            .iter()
            .zip(&pinned)
            .filter(|(_, pin)| pin.is_none())
            .map(|(width, _)| width)
            .sum();
        let scale = (room - kept).max(0.0) / free;
        let mut more = false;
        for (width, pin) in natural.iter().zip(&mut pinned) {
            if pin.is_none() && width * scale < least {
                *pin = Some(least);
                more = true;
            }
        }
        if !more {
            return natural
                .iter()
                .zip(&pinned)
                .map(|(width, pin)| pin.unwrap_or_else(|| width * scale))
                .collect();
        }
    }
}
