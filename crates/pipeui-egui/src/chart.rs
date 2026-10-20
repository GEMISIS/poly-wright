//! The chart element: line, bar or area charts of named series, optionally
//! stacked. Hairline gridlines at clean ticks, quiet axis text, bars no
//! thicker than 24 points, lines 2 points wide with ringed markers on short
//! series, a legend for two or more series, and a tooltip with every
//! series' value at the hovered label. A click on a mark emits `select` and
//! `click` with `{"series": s, "index": i}`.

use egui::{Align2, Color32, CornerRadius, Mesh, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use pipeui_core::wellknown::Series;
use serde_json::json;

use crate::decode;
use crate::elements::{Cx, El};
use crate::fit;
use crate::theme::Theme;

/// The plot's height when the chart names none.
pub const HEIGHT: f32 = 220.0;
/// The widest a bar gets.
const BAR_MAX: f32 = 24.0;
/// The gap between bars of one label.
const BAR_GAP: f32 = 2.0;
/// The share of its band a label's bars may take.
const GROUP_SHARE: f32 = 0.72;
/// A line's width.
const LINE: f32 = 2.0;
/// A marker's radius.
const MARKER: f32 = 4.0;
/// The most points that each carry a marker.
const MARKED_POINTS: usize = 16;
/// The room under the plot for the labels.
const X_AXIS: f32 = 22.0;

/// A chart's type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Lines through the values.
    Line,
    /// Grouped (or stacked) bars.
    Bar,
    /// Lines with a wash beneath.
    Area,
}

impl Kind {
    /// The type a `type` prop names; line for anything else.
    pub fn parse(name: Option<&str>) -> Self {
        match name {
            Some("bar") => Self::Bar,
            Some("area") => Self::Area,
            _ => Self::Line,
        }
    }
}

/// What a chart draws: each series' plotted values (running totals when
/// stacked) over its labels.
#[derive(Debug, Clone, PartialEq)]
pub struct Plot {
    /// The type.
    pub kind: Kind,
    /// Whether stacked.
    pub stacked: bool,
    /// The x labels.
    pub labels: Vec<String>,
    /// The series' names.
    pub names: Vec<String>,
    /// The values as given.
    pub values: Vec<Vec<Option<f64>>>,
    /// The values as plotted (running totals when stacked).
    pub tops: Vec<Vec<Option<f64>>>,
}

impl Plot {
    /// The plot of `series`.
    pub fn new(kind: Kind, stacked: bool, series: &Series) -> Self {
        let values: Vec<Vec<Option<f64>>> =
            series.series.iter().map(|one| one.values.clone()).collect();
        let points = values
            .iter()
            .map(Vec::len)
            .max()
            .unwrap_or(0)
            .max(series.labels.len());
        let labels = (0..points)
            .map(|at| {
                series
                    .labels
                    .get(at)
                    .map_or_else(|| (at + 1).to_string(), decode::json_text)
            })
            .collect();
        let tops = match stacked {
            true => running(&values),
            false => values.clone(),
        };
        Self {
            kind,
            stacked,
            labels,
            names: series.series.iter().map(|one| one.name.clone()).collect(),
            values,
            tops,
        }
    }

    /// Where series `series`'s mark at `index` starts: the series under it
    /// when stacked, else zero.
    fn base(&self, series: usize, index: usize) -> f64 {
        match (self.stacked, series.checked_sub(1)) {
            (true, Some(below)) => (0..=below)
                .rev()
                .find_map(|at| self.tops[at].get(index).copied().flatten())
                .unwrap_or(0.0),
            _ => 0.0,
        }
    }
}

/// Running totals per label; a gap stays a gap and adds nothing.
pub fn running(values: &[Vec<Option<f64>>]) -> Vec<Vec<Option<f64>>> {
    let mut sums: Vec<f64> = Vec::new();
    values
        .iter()
        .map(|one| {
            one.iter()
                .enumerate()
                .map(|(at, value)| {
                    if sums.len() <= at {
                        sums.resize(at + 1, 0.0);
                    }
                    value.map(|value| {
                        sums[at] += value;
                        sums[at]
                    })
                })
                .collect()
        })
        .collect()
}

/// A line, bar or area chart of named series.
pub(crate) fn chart(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let theme = cx.host.theme().clone();
    let series = match cx.value(el.node, "value").map(decode::series_of) {
        Some(Ok(series)) => series,
        Some(Err(why)) => {
            ui.label(egui::RichText::new(why).color(theme.error));
            return;
        }
        None => Series {
            labels: Vec::new(),
            series: Vec::new(),
            x_label: None,
            y_label: None,
        },
    };
    let plot = Plot::new(
        Kind::parse(el.str("type")),
        el.bool("stacked", false),
        &series,
    );
    let height = el.f64("height").map_or(HEIGHT, |height| height as f32);
    let clicked = ui
        .vertical(|ui| {
            if let Some(title) = el.str("title") {
                ui.label(
                    egui::RichText::new(title)
                        .size(theme.heading_size)
                        .color(theme.text),
                );
            }
            if plot.names.len() > 1 {
                legend(ui, &theme, &plot);
            }
            draw(ui, &theme, &plot, height)
        })
        .inner;
    match clicked {
        Some(Some((series, index))) => {
            let hit = json!({"series": series, "index": index});
            cx.pointer(ui, el.node, "select", Some(hit.clone()));
            cx.pointer(ui, el.node, "click", Some(hit));
        }
        Some(None) => cx.pointer(ui, el.node, "click", None),
        None => {}
    }
}

/// What screen readers call a chart.
pub fn summary(plot: &Plot) -> String {
    let what = match plot.kind {
        Kind::Bar => "Bar chart",
        Kind::Line => "Line chart",
        Kind::Area => "Area chart",
    };
    format!("{what} of {}", plot.names.join(", "))
}

/// The series' names beside their colors.
fn legend(ui: &mut Ui, theme: &Theme, plot: &Plot) {
    ui.horizontal_wrapped(|ui| {
        for (index, name) in plot.names.iter().enumerate() {
            let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            ui.painter()
                .rect_filled(rect, CornerRadius::same(3), theme.series(index));
            ui.label(
                egui::RichText::new(name)
                    .size(theme.caption_size)
                    .color(theme.text_secondary),
            );
        }
    });
}

/// Where values sit on the plot.
struct Axes {
    /// The plot's area, inside the axes.
    plot: Rect,
    /// The lowest value the plot shows.
    low: f64,
    /// The highest.
    high: f64,
    /// The width of one label's band.
    band: f32,
}

impl Axes {
    /// The height of `value`.
    fn y(&self, value: f64) -> f32 {
        let share = (value - self.low) / (self.high - self.low);
        self.plot.bottom() - share as f32 * self.plot.height()
    }

    /// The middle of label `index`'s band.
    fn x(&self, index: usize) -> f32 {
        self.plot.left() + self.band * (index as f32 + 0.5)
    }
}

/// The bars of one label: each series' rect, by series.
fn bar_rects(axes: &Axes, plot: &Plot, index: usize) -> Vec<(usize, Rect)> {
    let count = if plot.stacked {
        1.0
    } else {
        plot.tops.len().max(1) as f32
    };
    let group = axes.band * GROUP_SHARE;
    let width = ((group - BAR_GAP * (count - 1.0)) / count).clamp(1.0, BAR_MAX);
    let total = width * count + BAR_GAP * (count - 1.0);
    let mut out = Vec::new();
    for (series, tops) in plot.tops.iter().enumerate() {
        let Some(top) = tops.get(index).copied().flatten() else {
            continue;
        };
        let slot = if plot.stacked { 0.0 } else { series as f32 };
        let left = axes.x(index) - total / 2.0 + slot * (width + BAR_GAP);
        let base = axes.y(plot.base(series, index).clamp(axes.low, axes.high));
        let top = axes.y(top);
        let rect = Rect::from_x_y_ranges(
            left..=left + width,
            top.min(base)..=top.max(base).max(top.min(base) + 1.0),
        );
        out.push((series, rect));
    }
    out
}

/// The plot, its marks and labels; `Some` when clicked, with the mark hit.
fn draw(ui: &mut Ui, theme: &Theme, plot: &Plot, height: f32) -> Option<Option<(usize, usize)>> {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let name = summary(plot);
    response.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Image, true, name.clone()));
    let (low, high, ticks) = scale(&plot.tops);
    let font = theme.font(theme.caption_size);
    let tick_labels: Vec<String> = ticks.iter().map(|tick| compact(*tick)).collect();
    let axis = tick_labels
        .iter()
        .map(|label| fit::natural(ui, label, font.clone()))
        .fold(0.0, f32::max)
        + 10.0;
    let area = Rect::from_min_max(
        pos2(rect.left() + axis, rect.top() + 6.0),
        pos2(rect.right() - 4.0, rect.bottom() - X_AXIS),
    );
    let points = plot.labels.len().max(1);
    let axes = Axes {
        plot: area,
        low,
        high,
        band: area.width() / points as f32,
    };
    for (tick, label) in ticks.iter().zip(&tick_labels) {
        let y = axes.y(*tick).round() + 0.5;
        let line = if *tick == 0.0 {
            theme.border
        } else {
            theme.hairline
        };
        ui.painter()
            .hline(area.x_range(), y, Stroke::new(1.0, line));
        ui.painter().text(
            pos2(area.left() - 6.0, y),
            Align2::RIGHT_CENTER,
            label,
            font.clone(),
            theme.text_tertiary,
        );
    }
    let pointer = response.hover_pos();
    let hovered = pointer
        .filter(|at| area.x_range().contains(at.x) && !plot.labels.is_empty())
        .map(|at| (((at.x - area.left()) / axes.band) as usize).min(points - 1));
    let hit = match plot.kind {
        Kind::Bar => bars(ui, theme, &axes, plot, hovered, pointer),
        Kind::Line | Kind::Area => lines(ui, theme, &axes, plot, hovered, pointer),
    };
    x_labels(ui, theme, &axes, &plot.labels);
    let clicked = response.clicked();
    if let Some(index) = hovered {
        response.on_hover_ui_at_pointer(|ui| tooltip(ui, theme, plot, index));
    }
    clicked.then_some(hit)
}

/// The labels under the plot, every one that fits.
fn x_labels(ui: &Ui, theme: &Theme, axes: &Axes, labels: &[String]) {
    let font = theme.font(theme.caption_size);
    let widest = labels
        .iter()
        .map(|label| fit::natural(ui, label, font.clone()))
        .fold(0.0, f32::max);
    let stride = ((widest + 8.0) / axes.band).ceil().max(1.0) as usize;
    let room = axes.band * stride as f32 - 8.0;
    for index in (0..labels.len()).step_by(stride) {
        let (galley, _) = fit::line(ui, &labels[index], font.clone(), room);
        let at = pos2(
            axes.x(index) - galley.size().x / 2.0,
            axes.plot.bottom() + 6.0,
        );
        ui.painter().galley(at, galley, theme.text_tertiary);
    }
}

/// The bars, the hovered band tinted behind them; the bar under the pointer.
fn bars(
    ui: &Ui,
    theme: &Theme,
    axes: &Axes,
    plot: &Plot,
    hovered: Option<usize>,
    pointer: Option<Pos2>,
) -> Option<(usize, usize)> {
    if let Some(index) = hovered {
        let band = Rect::from_center_size(
            pos2(axes.x(index), axes.plot.center().y),
            vec2(axes.band - 2.0, axes.plot.height()),
        );
        ui.painter()
            .rect_filled(band, CornerRadius::same(6), theme.raised_hover);
    }
    let mut hit = None;
    for index in 0..plot.labels.len() {
        for (series, rect) in bar_rects(axes, plot, index) {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(2), theme.series(series));
            if pointer.is_some_and(|at| rect.expand2(vec2(0.0, 2.0)).contains(at)) {
                hit = Some((series, index));
            }
        }
    }
    hit
}

/// Lines through each series, broken at gaps, washed beneath for an area
/// chart; the point nearest the pointer at the hovered label.
fn lines(
    ui: &Ui,
    theme: &Theme,
    axes: &Axes,
    plot: &Plot,
    hovered: Option<usize>,
    pointer: Option<Pos2>,
) -> Option<(usize, usize)> {
    if let Some(index) = hovered {
        ui.painter().vline(
            axes.x(index),
            axes.plot.y_range(),
            Stroke::new(1.0, theme.border),
        );
    }
    let base = axes.y(0.0_f64.clamp(axes.low, axes.high));
    let mut hit: Option<(f32, usize, usize)> = None;
    for (series, tops) in plot.tops.iter().enumerate() {
        let color = theme.series(series);
        let points: Vec<Option<Pos2>> = tops
            .iter()
            .enumerate()
            .map(|(at, value)| value.map(|value| pos2(axes.x(at), axes.y(value))))
            .collect();
        for run in points.split(Option::is_none) {
            let run: Vec<Pos2> = run.iter().flatten().copied().collect();
            if plot.kind == Kind::Area || plot.names.len() == 1 {
                let alpha = if plot.kind == Kind::Area { 0.22 } else { 0.12 };
                ui.painter()
                    .add(wash(&run, base, color.gamma_multiply(alpha)));
            }
            ui.painter().line(run, Stroke::new(LINE, color));
        }
        let marked = points.len() <= MARKED_POINTS;
        for (at, point) in points.iter().enumerate() {
            let Some(point) = point else { continue };
            if marked || hovered == Some(at) {
                ui.painter()
                    .circle_filled(*point, MARKER + 2.0, theme.raised);
                ui.painter().circle_filled(*point, MARKER, color);
            }
            if let Some(pointer) = pointer.filter(|_| hovered == Some(at)) {
                let distance = (pointer.y - point.y).abs();
                if hit.is_none_or(|(best, _, _)| distance < best) {
                    hit = Some((distance, series, at));
                }
            }
        }
    }
    hit.map(|(_, series, index)| (series, index))
}

/// The soft area between a run of points and the baseline.
fn wash(run: &[Pos2], base: f32, color: Color32) -> Mesh {
    let mut mesh = Mesh::default();
    for pair in run.windows(2) {
        let start = mesh.vertices.len() as u32;
        for corner in [
            pair[0],
            pair[1],
            pos2(pair[1].x, base),
            pos2(pair[0].x, base),
        ] {
            mesh.colored_vertex(corner, color);
        }
        mesh.add_triangle(start, start + 1, start + 2);
        mesh.add_triangle(start, start + 2, start + 3);
    }
    mesh
}

/// The tooltip over label `index`: the label, then each series' value.
fn tooltip(ui: &mut Ui, theme: &Theme, plot: &Plot, index: usize) {
    ui.label(
        egui::RichText::new(&plot.labels[index])
            .strong()
            .color(theme.text),
    );
    for (series, name) in plot.names.iter().enumerate() {
        let value = plot.values[series]
            .get(index)
            .copied()
            .flatten()
            .map_or_else(|| "-".to_owned(), full);
        ui.label(egui::RichText::new(format!("{name}: {value}")).color(theme.series(series)));
    }
}

/// The plot's range and ticks: from zero (or the lowest value, if below
/// zero) to the highest, widened to clean steps of 1, 2, 2.5 or 5 times a
/// power of ten, about four of them.
pub fn scale(series: &[Vec<Option<f64>>]) -> (f64, f64, Vec<f64>) {
    let values = series.iter().flat_map(|one| one.iter().flatten());
    let (low, high) = values.fold((0.0_f64, 0.0_f64), |(low, high), value| {
        (low.min(*value), high.max(*value))
    });
    let high = if high <= low { low + 1.0 } else { high };
    let step = nice((high - low) / 4.0);
    let low = (low / step).floor() * step;
    let high = (high / step).ceil() * step;
    let count = ((high - low) / step).round() as usize;
    let ticks = (0..=count).map(|at| low + at as f64 * step).collect();
    (low, high, ticks)
}

/// The clean step nearest above `raw`.
fn nice(raw: f64) -> f64 {
    let power = 10_f64.powf(raw.log10().floor());
    let mantissa = raw / power;
    let clean = [1.0, 2.0, 2.5, 5.0]
        .into_iter()
        .find(|clean| mantissa <= *clean + 1e-9)
        .unwrap_or(10.0);
    clean * power
}

/// `value` short, for an axis: `1.5K`, `20M`, `0.25`.
pub fn compact(value: f64) -> String {
    let size = value.abs();
    let (scaled, unit) = if size >= 1e9 {
        (value / 1e9, "B")
    } else if size >= 1e6 {
        (value / 1e6, "M")
    } else if size >= 1e3 {
        (value / 1e3, "K")
    } else {
        (value, "")
    };
    format!("{}{unit}", trimmed(scaled))
}

/// `value` in full, for a tooltip: digits grouped by thousands, at most two
/// decimals.
pub fn full(value: f64) -> String {
    let text = trimmed(value);
    let (sign, digits) = match text.strip_prefix('-') {
        Some(digits) => ("-", digits),
        None => ("", text.as_str()),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let mut grouped = String::new();
    for (at, digit) in whole.chars().enumerate() {
        if at > 0 && (whole.len() - at) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    let point = if fraction.is_empty() { "" } else { "." };
    format!("{sign}{grouped}{point}{fraction}")
}

/// `value` with at most two decimals and no trailing zeros.
fn trimmed(value: f64) -> String {
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}
