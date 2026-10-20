//! A table, as a panel's Table and a document's Markdown table draw it: a
//! raised card with a header row that stays put while a long table's rows
//! scroll under it, soft stripes and a hover tint, and cells cut with "…"
//! that say themselves in full in a tooltip. Columns whose cells are all
//! numbers line up on the right.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Id, Margin, Rect, Role, Sense, Stroke, Ui,
    WidgetInfo, pos2, vec2,
};

use crate::theme::{Text, Weight, colors, font, radius, space};
use crate::widgets::fit;

/// The tallest the rows grow before they scroll.
pub(crate) const MAX_ROWS_HEIGHT: f32 = 400.0;
/// A row's height.
const ROW: f32 = 34.0;
/// The header's height.
const HEADER: f32 = 32.0;
/// The space either side of a cell's text.
const PAD: f32 = space::S12;
/// The narrowest a crowded column gets.
const MIN_COLUMN: f32 = 64.0;
/// How many rows are measured to size the columns.
const MEASURED: usize = 200;
/// What a table with no rows says.
pub(crate) const NO_ROWS: &str = "No rows yet.";

/// Draw the table `id` with `columns` and `rows`, one cell per column.
pub(crate) fn show(ui: &mut Ui, id: Id, columns: &[String], rows: &[Vec<String>]) {
    let p = colors(ui);
    egui::Frame::NONE
        .fill(p.raised)
        .stroke(Stroke::new(1.0, p.hairline))
        .corner_radius(radius::CARD)
        .inner_margin(Margin::symmetric(space::S4 as i8, space::S4 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let numeric: Vec<bool> = (0..columns.len())
                .map(|column| is_numeric(rows, column))
                .collect();
            let widths = widths(ui, columns, rows, ui.available_width());
            header(ui, id, columns, &widths, &numeric);
            if rows.is_empty() {
                let (rect, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
                response.widget_info(|| WidgetInfo::labeled(Role::Label, true, NO_ROWS));
                ui.painter().text(
                    pos2(rect.left() + PAD, rect.center().y),
                    Align2::LEFT_CENTER,
                    NO_ROWS,
                    Text::Callout.font(),
                    p.text_tertiary,
                );
                return;
            }
            // Rows that fit are drawn in place, so they never catch the
            // panel's scrolling; more scroll under the header, drawing only
            // the rows in view.
            if rows.len() as f32 * ROW <= MAX_ROWS_HEIGHT {
                for (index, cells) in rows.iter().enumerate() {
                    row(ui, id, index, cells, &widths, &numeric);
                }
                return;
            }
            egui::ScrollArea::vertical()
                .id_salt(id.with("rows"))
                .max_height(MAX_ROWS_HEIGHT)
                .auto_shrink([false, true])
                .show_rows(ui, ROW, rows.len(), |ui, shown| {
                    for index in shown {
                        row(ui, id, index, &rows[index], &widths, &numeric);
                    }
                });
        });
}

/// The header: each column's heading in small, medium-weight type, over a
/// hairline.
fn header(ui: &mut Ui, id: Id, columns: &[String], widths: &[f32], numeric: &[bool]) {
    let p = colors(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEADER), Sense::hover());
    let heading = font(Text::Caption.size(), Weight::Medium);
    let mut x = rect.left();
    for (index, (label, width)) in columns.iter().zip(widths).enumerate() {
        let cell = Cell {
            rect: Rect::from_min_size(pos2(x, rect.top()), vec2(*width, HEADER)),
            value: label,
            font: heading.clone(),
            color: p.text_secondary,
            right: numeric[index],
            role: Role::ColumnHeader,
        };
        cell.show(ui, id.with(("heading", index)));
        x += width;
    }
    let line = rect.bottom() - 0.5;
    ui.painter().hline(
        rect.x_range().shrink(space::S4),
        line,
        Stroke::new(1.0, p.hairline),
    );
}

/// Row `index`: every other one striped, the one under the pointer tinted.
fn row(ui: &mut Ui, id: Id, index: usize, cells: &[String], widths: &[f32], numeric: &[bool]) {
    let p = colors(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let band = rect.shrink2(vec2(0.0, 1.0));
    let corner = CornerRadius::same(radius::CONTROL - 2);
    if ui.rect_contains_pointer(rect) {
        ui.painter().rect_filled(band, corner, p.raised_hover);
    } else if index % 2 == 1 {
        ui.painter()
            .rect_filled(band, corner, p.raised_hover.gamma_multiply(0.55));
    }
    let mut x = rect.left();
    for (column, (value, width)) in cells.iter().zip(widths).enumerate() {
        let cell = Cell {
            rect: Rect::from_min_size(pos2(x, rect.top()), vec2(*width, ROW)),
            value,
            font: Text::Callout.font(),
            color: p.text,
            right: numeric[column],
            role: Role::Cell,
        };
        cell.show(ui, id.with(("cell", index, column)));
        x += width;
    }
}

/// One cell of the header or a row.
struct Cell<'a> {
    /// Where it is.
    rect: Rect,
    /// What it says.
    value: &'a str,
    /// Its type.
    font: FontId,
    /// Its text color.
    color: Color32,
    /// Whether its text sits on the right, as numbers do.
    right: bool,
    /// What screen readers call it.
    role: Role,
}

impl Cell<'_> {
    /// Draw its value on one line, cut with "…" where it does not fit and
    /// then said in full in a tooltip.
    fn show(self, ui: &mut Ui, id: Id) {
        let room = (self.rect.width() - 2.0 * PAD).max(0.0);
        let (galley, cut) = fit::line(ui, self.value, self.font, room);
        let x = if self.right {
            self.rect.right() - PAD - galley.size().x
        } else {
            self.rect.left() + PAD
        };
        let at = pos2(x, self.rect.center().y - galley.size().y / 2.0);
        ui.painter().galley(at, galley, self.color);
        let response = ui.interact(self.rect, id, Sense::hover());
        let (role, value) = (self.role, self.value);
        response.widget_info(|| WidgetInfo::labeled(role, true, value));
        if cut {
            response.on_hover_text(value);
        }
    }
}

/// Whether every cell of `column` that says something is a number, such as
/// `12`, `-3.5`, `1,204` or `40%`.
pub(crate) fn is_numeric(rows: &[Vec<String>], column: usize) -> bool {
    let mut cells = rows
        .iter()
        .filter_map(|row| row.get(column))
        .map(|cell| cell.trim())
        .filter(|cell| !cell.is_empty())
        .peekable();
    cells.peek().is_some()
        && cells.all(|cell| {
            let bare = cell.strip_suffix('%').unwrap_or(cell).replace(',', "");
            bare.parse::<f64>().is_ok()
        })
}

/// Each column's width in `room`: as wide as its widest text when they all
/// fit, sharing what is left over in proportion; when they do not, the
/// narrow columns keep their width and the wide ones share the rest, down
/// to [`MIN_COLUMN`].
fn widths(ui: &Ui, columns: &[String], rows: &[Vec<String>], room: f32) -> Vec<f32> {
    let heading = font(Text::Caption.size(), Weight::Medium);
    let natural: Vec<f32> = columns
        .iter()
        .enumerate()
        .map(|(index, label)| {
            let cells = rows
                .iter()
                .take(MEASURED)
                .filter_map(|row| row.get(index))
                .map(|cell| fit::natural(ui, cell, Text::Callout.font()));
            cells
                .fold(fit::natural(ui, label, heading.clone()), f32::max)
                .max(MIN_COLUMN - 2.0 * PAD)
                + 2.0 * PAD
        })
        .collect();
    share(&natural, room)
}

/// [`widths`]' arithmetic: `natural` widths fitted to `room`.
pub(crate) fn share(natural: &[f32], room: f32) -> Vec<f32> {
    let total: f32 = natural.iter().sum();
    if total <= room {
        return natural.iter().map(|width| width * room / total).collect();
    }
    let fair = room / natural.len() as f32;
    let narrow: f32 = natural.iter().filter(|width| **width <= fair).sum();
    let wide: f32 = natural.iter().filter(|width| **width > fair).sum();
    let left = (room - narrow).max(0.0);
    natural
        .iter()
        .map(|width| {
            if *width <= fair {
                *width
            } else {
                (width * left / wide).max(MIN_COLUMN)
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
