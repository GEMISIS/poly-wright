//! `view.table_file`: a CSV or TSV file as a table, and its numbers as a
//! chart.
//!
//! The file's rows are read from what its slice carries of its text
//! ([`panel_spec::slice::SlicePart::head`]) by [`crate::delimited`]: the
//! first record names the columns unless the `header` prop says `no`.
//! Over the table, what the file is (its name, type and size) and how
//! many rows it has. The header stays in place while the rows scroll, a
//! column of numbers is set to the right, a cell too long for its column
//! is cut and reads whole on hover, and only the rows in sight are laid
//! out, so a long file costs no more than a short one. It shows and
//! nothing else: the file is edited in the app that opens it, which its
//! Open button asks the host for ([`crate::views::file::open_button`]).
//!
//! When the slice carries only the start of a large file, or the file has
//! more than [`MAX_ROWS`] rows, the table says how many it shows and that
//! there are more ([`cut_note`]).
//!
//! A file with a column of numbers has two tabs, [`MODES`]: the second
//! plots every number column over the first column that is none
//! ([`charted`]), as `view.chart` plots items. The `start` prop says
//! which it opens on.

use std::sync::Arc;

use egui::{Align, Layout, Sense, Stroke, Ui, UiBuilder, vec2};
use panel_spec::catalog::SECTION;
use panel_spec::schema::humanize;
use panel_spec::slice::{ModelSlice, SlicePart, split_slot};
use serde_json::Value;

use super::chart::Charted;
use super::chart_plot::{self as plot, Kind, Plot};
use crate::delimited::{self, Delimited};
use crate::media::{NOT_MADE, is_made, slot_file};
use crate::theme::Theme;
use crate::view::{ComponentState, Props, ViewComponent, ViewCx, ViewResponse};
use crate::views::file::{facts, open_button};
use crate::{controls, fit, states};

/// The most rows of a file shown.
pub const MAX_ROWS: usize = 50_000;
/// The tallest the rows get before they scroll, in a table that doesn't
/// fill its pane.
pub const MAX_HEIGHT: f32 = 420.0;
/// The least height a table needs: its header over a few rows.
pub const MIN_HEIGHT: f32 = 140.0;
/// How tall a row is.
const ROW: f32 = 24.0;
/// The space either side of a cell's text.
const PAD: f32 = 8.0;
/// The narrowest and the widest a column is.
const CELL: [f32; 2] = [56.0, 280.0];
/// How many rows a column's width, and whether it holds numbers, are
/// judged by.
const SAMPLED: usize = 60;
/// The most series a file's chart has.
pub const MAX_SERIES: usize = 6;

/// What a file with a header and nothing under it says there.
pub const NO_ROWS: &str = "No rows yet";
/// What a file whose text its slice doesn't carry says.
pub const NO_TEXT: &str = "This file's rows can't be read here";
/// The tabs of a file with a column of numbers.
pub const MODES: [&str; 2] = ["Table", "Chart"];

/// `view.table_file`.
pub struct TableFile;

/// A file's rows, read, with how its columns are shown.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    /// The rows.
    pub table: Delimited,
    /// Whether the file has more rows than `table` does.
    pub cut: bool,
    /// Whether each column holds numbers, by its first rows.
    pub numeric: Vec<bool>,
}

/// The rows of `part`'s file, from what its slice carries of its text;
/// `None` when it carries none. Its first record names its columns when
/// `header`. A last record the slice cut short is left out.
pub fn read(part: &SlicePart, header: bool) -> Option<Loaded> {
    let head = part.head.as_deref()?;
    let whole = part.size.is_none_or(|size| size <= head.len() as u64);
    let text = match whole {
        true => head,
        false => head.rsplit_once('\n').map_or("", |(lines, _)| lines),
    };
    let by = delimiter(part);
    let table = delimited::table(text, by, header, MAX_ROWS);
    let numeric = (0..table.columns.len())
        .map(|column| {
            let mut cells = (0..table.rows.len().min(SAMPLED))
                .map(|row| table.cell(row, column))
                .filter(|cell| !cell.trim().is_empty())
                .peekable();
            cells.peek().is_some() && cells.all(|cell| delimited::number(cell).is_some())
        })
        .collect();
    Some(Loaded {
        cut: !whole || table.more,
        table,
        numeric,
    })
}

/// What separates the cells of `part`'s file.
fn delimiter(part: &SlicePart) -> char {
    delimited::delimiter(part.mime.as_deref(), part.path.as_deref())
}

/// What tells one version of a file's rows from another: its
/// fingerprint, its size, how much of it the slice carries, and whether
/// it is read with a header.
type Print = (Option<String>, Option<u64>, usize, bool);

/// [`read`], kept between frames under the view's id until the file or
/// the way it is read changes, so a large file is read once and not
/// every frame.
pub fn loaded(ui: &Ui, id: egui::Id, part: &SlicePart, header: bool) -> Option<Arc<Loaded>> {
    let carried = part.head.as_ref().map_or(0, String::len);
    let print: Print = (part.sha256.clone(), part.size, carried, header);
    let id = id.with("rows read");
    let kept: Option<(Print, Arc<Loaded>)> = ui.data(|data| data.get_temp(id));
    if let Some((_, kept)) = kept.filter(|(known, _)| *known == print) {
        return Some(kept);
    }
    let fresh = Arc::new(read(part, header)?);
    ui.data_mut(|data| data.insert_temp(id, (print, Arc::clone(&fresh))));
    Some(fresh)
}

/// What is said under a table that shows only the first `shown` rows of
/// its file.
pub fn cut_note(shown: usize) -> String {
    let rows = match shown {
        1 => "row".to_owned(),
        n => format!("{} rows", plot::full(n as f64)),
    };
    format!("Showing the first {rows}. The file has more: open it to see them all.")
}

/// How many rows and columns `table` has, in words.
pub fn counted(table: &Delimited) -> String {
    let count = |n: usize, one: &str| match n {
        1 => format!("1 {one}"),
        n => format!("{} {one}s", plot::full(n as f64)),
    };
    format!(
        "{}, {}",
        count(table.rows.len(), "row"),
        count(table.columns.len(), "column")
    )
}

/// What a file's rows plot: each row labelled by its cell in the first
/// column that holds no numbers (by the first column, when they all do,
/// and placed along it), and a series for each other column of numbers,
/// [`MAX_SERIES`] at most. `None` when no column is left to plot.
pub fn charted(loaded: &Loaded) -> Option<Charted> {
    let table = &loaded.table;
    let numbers = |at: &usize| loaded.numeric.get(*at) == Some(&true);
    let all = 0..table.columns.len();
    let label = all.clone().find(|at| !numbers(at)).unwrap_or(0);
    let plotted: Vec<usize> = all
        .filter(|at| *at != label && numbers(at))
        .take(MAX_SERIES)
        .collect();
    if plotted.is_empty() {
        return None;
    }
    let rows = 0..table.rows.len();
    let along: Vec<Option<f64>> = rows
        .clone()
        .map(|row| delimited::number(table.cell(row, label)))
        .collect();
    let series = plotted
        .into_iter()
        .map(|column| {
            let values = rows
                .clone()
                .map(|row| delimited::number(table.cell(row, column)));
            (table.columns[column].clone(), values.collect())
        })
        .collect();
    Some(Charted {
        labels: rows
            .clone()
            .map(|row| table.cell(row, label).to_owned())
            .collect(),
        series,
        keys: vec![None; table.rows.len()],
        xs: along.iter().copied().collect(),
    })
}

/// How wide each column of `loaded` is: what its name and its first rows
/// need, within [`CELL`].
fn widths(ui: &Ui, theme: &Theme, loaded: &Loaded) -> Vec<f32> {
    let table = &loaded.table;
    let font = theme.font(theme.body_size);
    (0..table.columns.len())
        .map(|column| {
            let cells = (0..table.rows.len().min(SAMPLED)).map(|row| table.cell(row, column));
            let widest = std::iter::once(table.columns[column].as_str())
                .chain(cells)
                .map(|text| fit::natural(ui, text, font.clone()))
                .fold(0.0, f32::max);
            // A point to spare, so text as wide as its column is never cut.
            (widest.ceil() + 1.0 + PAD * 2.0).clamp(CELL[0], CELL[1])
        })
        .collect()
}

/// One row of cells, each in its column's width, numbers to the right.
fn row<'a>(
    ui: &mut Ui,
    theme: &Theme,
    widths: &[f32],
    numeric: &[bool],
    heads: bool,
    cell: &dyn Fn(usize) -> &'a str,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (at, width) in widths.iter().enumerate() {
            let (rect, _) = ui.allocate_exact_size(vec2(*width, ROW), Sense::hover());
            let layout = match numeric[at] {
                true => Layout::right_to_left(Align::Center),
                false => Layout::left_to_right(Align::Center),
            };
            let room = rect.shrink2(vec2(PAD, 0.0));
            let mut inner = ui.new_child(UiBuilder::new().max_rect(room).layout(layout));
            // In the font the columns were measured in.
            let text = egui::RichText::new(cell(at)).font(theme.font(theme.body_size));
            let text = match heads {
                true => text.color(theme.text_secondary).strong(),
                false => text.color(theme.text),
            };
            inner.add(egui::Label::new(text).truncate());
        }
    });
}

/// The table: its header in place over its rows, which scroll.
fn rows(ui: &mut Ui, cx: &ViewCx<'_>, loaded: &Loaded, most: f32) {
    let theme = cx.theme;
    let table = &loaded.table;
    let widths = widths(ui, theme, loaded);
    let total: f32 = widths.iter().sum();
    egui::ScrollArea::horizontal()
        .id_salt(cx.id.with("across"))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_min_width(total);
                ui.spacing_mut().item_spacing.y = 0.0;
                row(ui, theme, &widths, &loaded.numeric, true, &|at| {
                    table.columns[at].as_str()
                });
                let under = ui.cursor().top();
                let across = ui.max_rect().left()..=ui.max_rect().left() + total;
                ui.painter()
                    .hline(across, under, Stroke::new(1.0, theme.hairline));
                if table.rows.is_empty() {
                    ui.add_space(theme.gap);
                    states::empty(ui, theme, NO_ROWS);
                    return;
                }
                egui::ScrollArea::vertical()
                    .id_salt(cx.id.with("rows"))
                    .max_height(most)
                    .auto_shrink([false, !cx.fill])
                    .show_rows(ui, ROW, table.rows.len(), |ui, shown| {
                        for at in shown {
                            row(ui, theme, &widths, &loaded.numeric, false, &|column| {
                                table.cell(at, column)
                            });
                        }
                    });
            });
        });
}

impl ViewComponent for TableFile {
    fn id(&self) -> &'static str {
        "view.table_file"
    }

    fn render(
        &self,
        ui: &mut Ui,
        cx: &ViewCx<'_>,
        slice: &ModelSlice,
        props: &Props<'_>,
        state: &mut ComponentState,
    ) -> ViewResponse {
        if states::stateful(ui, cx.theme, slice, cx.empty_hint) {
            return ViewResponse::default();
        }
        let Some((_, part)) = slot_file(slice, "") else {
            states::unsupported(ui, cx.theme, self.id(), slice);
            return ViewResponse::default();
        };
        let theme = cx.theme;
        let quiet = |text: String| {
            egui::RichText::new(text)
                .size(theme.caption_size)
                .color(theme.text_tertiary)
        };
        let label = props
            .str("label")
            .map_or_else(|| humanize(split_slot(&part.slot).0), str::to_owned);
        let header = props.str("header") != Some("no");
        crate::view::keep_least_height(ui, cx, MIN_HEIGHT);
        let top = ui.cursor().top();
        let room = ui.available_height();
        let mut out = ViewResponse::default();
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            // As a part of an item's area it is called so over it, as
            // every part is.
            if props.str(SECTION).is_none() {
                ui.label(egui::RichText::new(label).color(theme.text).strong());
            }
            if !is_made(&part) {
                ui.label(quiet(NOT_MADE.to_owned()));
                return;
            }
            let Some(loaded) = loaded(ui, cx.id, &part, header) else {
                ui.add(egui::Label::new(quiet(facts(&part))).wrap());
                ui.label(quiet(NO_TEXT.to_owned()));
                open_button(ui, &part, &mut out);
                return;
            };
            let said = format!("{} · {}", facts(&part), counted(&loaded.table));
            ui.add(egui::Label::new(quiet(said)).wrap());
            open_button(ui, &part, &mut out);
            let plotted = charted(&loaded);
            let mut mode = match state.get("mode").and_then(Value::as_u64) {
                Some(mode) => mode as usize,
                None => usize::from(props.str("start") == Some("chart")),
            };
            if plotted.is_some() {
                let labels = MODES.map(str::to_owned);
                if controls::tabs(ui, cx.id.with("mode"), &labels, &mut mode).changed() {
                    *state = serde_json::json!({ "mode": mode });
                }
            }
            ui.add_space(theme.gap / 2.0);
            match plotted.filter(|_| mode == 1) {
                Some(charted) => {
                    let plot = Plot::new(Kind::Line, &charted.labels, charted.series);
                    if plot.names.len() > 1 {
                        plot::legend(ui, theme, &plot);
                    }
                    plot::draw(ui, theme, &plot, plot::HEIGHT);
                }
                None => {
                    let under = if loaded.cut { ROW } else { 0.0 };
                    let most = match cx.fill && room.is_finite() {
                        true => (room - (ui.cursor().top() - top) - ROW - under).max(ROW * 3.0),
                        false => MAX_HEIGHT,
                    };
                    rows(ui, cx, &loaded, most);
                }
            }
            if loaded.cut {
                ui.label(quiet(cut_note(loaded.table.rows.len())));
            }
        });
        out
    }
}

#[cfg(test)]
mod tests;
