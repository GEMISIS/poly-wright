//! A chart, drawn natively from a panel's Chart: bars grouped by label, or
//! lines through them.
//!
//! The data is the only loud thing: hairline gridlines at clean ticks, the
//! axis text quiet, bars no thicker than 24 points with rounded ends and a
//! 2-point gap, lines 2 points wide with ringed markers, and a wash under a
//! lone line. Series take the theme's series hues in order. Two or more
//! series get a legend; hovering a label highlights it and shows every
//! series' value in a tooltip.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Mesh, Pos2, Rect, Role, Sense, Stroke, Ui, WidgetInfo,
    pos2, vec2,
};
use polywright_a2ui::{ChartKind, Series};

use crate::theme::{Text, Weight, colors, font, series as hue, space};
use crate::widgets::fit;

/// The plot's height, axis labels included.
pub(crate) const HEIGHT: f32 = 232.0;
/// The widest a bar gets.
const BAR_MAX: f32 = 24.0;
/// The gap between bars of one label.
const BAR_GAP: f32 = 2.0;
/// The share of its band a label's bars may take.
const GROUP_SHARE: f32 = 0.72;
/// A line's width.
const LINE: f32 = 2.0;
/// A marker's radius, and the ring of surface around it.
const MARKER: f32 = 4.0;
/// The ring around a marker.
const RING: f32 = 2.0;
/// The most points that each carry a marker; past it, only the hovered one
/// does.
const MARKED_POINTS: usize = 16;
/// The room under the plot for the labels.
const X_AXIS: f32 = 24.0;

/// Draw a chart of `kind` over `labels`, one mark per series per label.
pub(crate) fn show(ui: &mut Ui, kind: ChartKind, labels: &[String], series: &[Series]) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = space::S12;
        if series.len() > 1 {
            legend(ui, kind, series);
        }
        plot(ui, kind, labels, series);
    });
}

/// What screen readers call a chart.
pub(crate) fn summary(kind: ChartKind, series: &[Series]) -> String {
    let what = match kind {
        ChartKind::Bar => "Bar chart",
        ChartKind::Line => "Line chart",
    };
    let names: Vec<&str> = series.iter().map(|series| series.name.as_str()).collect();
    format!("{what} of {}", names.join(", "))
}

/// The series' names beside their keys.
fn legend(ui: &mut Ui, kind: ChartKind, series: &[Series]) {
    let p = colors(ui);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(space::S16, space::S4);
        for (index, one) in series.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8 - 2.0;
                key(ui, kind, hue(ui, index));
                ui.label(Text::Caption.color(&one.name, p.text_secondary));
            });
        }
    });
}

/// A series' key: a rounded square for bars, a short line with its marker
/// for lines.
fn key(ui: &mut Ui, kind: ChartKind, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
    match kind {
        ChartKind::Bar => {
            let square = Rect::from_center_size(rect.center(), vec2(10.0, 10.0));
            ui.painter()
                .rect_filled(square, CornerRadius::same(3), color);
        }
        ChartKind::Line => {
            ui.painter()
                .hline(rect.x_range(), rect.center().y, Stroke::new(LINE, color));
            ui.painter().circle_filled(rect.center(), 3.0, color);
        }
    }
}

/// Where values sit on the plot.
struct Axes {
    /// The plot's area, inside the axes.
    plot: Rect,
    /// The lowest and highest values the plot shows.
    low: f64,
    /// See `low`.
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

/// The plot: gridlines and ticks, the marks, the labels, and what the
/// pointer is over.
fn plot(ui: &mut Ui, kind: ChartKind, labels: &[String], series: &[Series]) {
    let p = colors(ui);
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Image, true, summary(kind, series)));
    let (low, high, ticks) = scale(series);
    let tick_font = Text::Caption.font();
    let tick_labels: Vec<String> = ticks.iter().map(|tick| compact(*tick)).collect();
    let axis = tick_labels
        .iter()
        .map(|label| fit::natural(ui, label, tick_font.clone()))
        .fold(0.0, f32::max)
        + space::S12;
    let plot = Rect::from_min_max(
        pos2(rect.left() + axis, rect.top() + space::S8),
        pos2(rect.right() - space::S4, rect.bottom() - X_AXIS),
    );
    let points = labels.len().max(1);
    let axes = Axes {
        plot,
        low,
        high,
        band: plot.width() / points as f32,
    };
    for (tick, label) in ticks.iter().zip(&tick_labels) {
        let y = axes.y(*tick).round() + 0.5;
        let line = if *tick == 0.0 { p.border } else { p.hairline };
        ui.painter()
            .hline(plot.x_range(), y, Stroke::new(1.0, line));
        ui.painter().text(
            pos2(plot.left() - space::S8, y),
            Align2::RIGHT_CENTER,
            label,
            tick_font.clone(),
            p.text_tertiary,
        );
    }
    let hovered = response
        .hover_pos()
        .filter(|pointer| plot.x_range().contains(pointer.x) && !labels.is_empty())
        .map(|pointer| (((pointer.x - plot.left()) / axes.band) as usize).min(points - 1));
    match kind {
        ChartKind::Bar => bars(ui, &axes, series, hovered),
        ChartKind::Line => lines(ui, &axes, series, hovered),
    }
    x_labels(ui, &axes, labels);
    if let Some(index) = hovered {
        response.on_hover_ui_at_pointer(|ui| tooltip(ui, kind, &labels[index], series, index));
    }
}

/// The labels under the plot, every one that fits: when they crowd, every
/// second (or third, ...) one, each cut to the room it has.
fn x_labels(ui: &Ui, axes: &Axes, labels: &[String]) {
    let p = colors(ui);
    let label_font = Text::Caption.font();
    let widest = labels
        .iter()
        .map(|label| fit::natural(ui, label, label_font.clone()))
        .fold(0.0, f32::max);
    let stride = ((widest + space::S8) / axes.band).ceil().max(1.0) as usize;
    let room = axes.band * stride as f32 - space::S8;
    for index in (0..labels.len()).step_by(stride) {
        let (galley, _) = fit::line(ui, &labels[index], label_font.clone(), room);
        let at = pos2(
            axes.x(index) - galley.size().x / 2.0,
            axes.plot.bottom() + space::S8,
        );
        ui.painter().galley(at, galley, p.text_tertiary);
    }
}

/// Grouped bars: each label's band holds one bar per series, side by
/// side, rising from zero (or hanging below it), with the hovered band
/// tinted behind them.
fn bars(ui: &Ui, axes: &Axes, series: &[Series], hovered: Option<usize>) {
    let p = colors(ui);
    let count = series.len().max(1) as f32;
    let group = axes.band * GROUP_SHARE;
    let width = ((group - BAR_GAP * (count - 1.0)) / count).clamp(1.0, BAR_MAX);
    let total = width * count + BAR_GAP * (count - 1.0);
    let base = axes.y(0.0_f64.clamp(axes.low, axes.high));
    if let Some(index) = hovered {
        let band = Rect::from_center_size(
            pos2(axes.x(index), axes.plot.center().y),
            vec2(axes.band - 2.0, axes.plot.height()),
        );
        ui.painter()
            .rect_filled(band, CornerRadius::same(6), p.raised_hover);
    }
    for (index, one) in series.iter().enumerate() {
        let color = hue(ui, index);
        let left = |at: usize| axes.x(at) - total / 2.0 + index as f32 * (width + BAR_GAP);
        for (at, value) in one.values.iter().enumerate() {
            let Some(value) = value else { continue };
            let top = axes.y(*value);
            let rect = Rect::from_x_y_ranges(
                left(at)..=left(at) + width,
                top.min(base)..=top.max(base).max(top.min(base) + 1.0),
            );
            let end = (width / 2.0).min(4.0).min(rect.height()) as u8;
            let corner = if *value >= 0.0 {
                CornerRadius {
                    nw: end,
                    ne: end,
                    sw: 0,
                    se: 0,
                }
            } else {
                CornerRadius {
                    nw: 0,
                    ne: 0,
                    sw: end,
                    se: end,
                }
            };
            ui.painter().rect_filled(rect, corner, color);
        }
    }
}

/// Lines through each series' values, broken where one is missing: a wash
/// under a lone series, a hairline at the hovered label, and markers at
/// every point of a short series or at the hovered one.
fn lines(ui: &Ui, axes: &Axes, series: &[Series], hovered: Option<usize>) {
    let p = colors(ui);
    if let Some(index) = hovered {
        let x = axes.x(index).round() + 0.5;
        ui.painter()
            .vline(x, axes.plot.y_range(), Stroke::new(1.0, p.border_strong));
    }
    let base = axes.y(0.0_f64.clamp(axes.low, axes.high));
    for (index, one) in series.iter().enumerate() {
        let color = hue(ui, index);
        let points: Vec<Option<Pos2>> = one
            .values
            .iter()
            .enumerate()
            .map(|(at, value)| value.map(|value| pos2(axes.x(at), axes.y(value))))
            .collect();
        for run in points.split(Option::is_none) {
            let run: Vec<Pos2> = run.iter().flatten().copied().collect();
            if series.len() == 1 {
                ui.painter()
                    .add(wash(&run, base, color.gamma_multiply(0.12)));
            }
            ui.painter().line(run, Stroke::new(LINE, color));
        }
        let marked = points.len() <= MARKED_POINTS;
        for (at, point) in points.iter().enumerate() {
            let isolated = |next: Option<usize>| {
                next.and_then(|next| points.get(next))
                    .is_none_or(Option::is_none)
            };
            let alone = isolated(at.checked_sub(1)) && isolated(Some(at + 1));
            if let Some(point) = point.filter(|_| marked || alone || hovered == Some(at)) {
                ui.painter().circle_filled(point, MARKER + RING, p.raised);
                ui.painter().circle_filled(point, MARKER, color);
            }
        }
    }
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

/// What the tooltip over label `index` shows: the label, then each
/// series' key, name and value there.
fn tooltip(ui: &mut Ui, kind: ChartKind, label: &str, series: &[Series], index: usize) {
    let p = colors(ui);
    ui.label(
        Text::Caption
            .rich(label)
            .font(font(Text::Caption.size(), Weight::SemiBold))
            .color(p.text),
    );
    egui::Grid::new("chart-tooltip")
        .num_columns(3)
        .spacing(vec2(space::S8, space::S4))
        .show(ui, |ui| {
            for (at, one) in series.iter().enumerate() {
                key(ui, kind, hue(ui, at));
                ui.label(Text::Caption.color(&one.name, p.text_secondary));
                let value = one
                    .values
                    .get(index)
                    .copied()
                    .flatten()
                    .map_or_else(|| "–".to_owned(), full);
                ui.label(Text::Mono.color(value, p.text));
                ui.end_row();
            }
        });
}

/// The plot's range and its ticks: from zero (or the lowest value, if it
/// is below zero) to the highest, widened to clean steps of 1, 2, 2.5 or 5
/// times a power of ten, about four of them.
pub(crate) fn scale(series: &[Series]) -> (f64, f64, Vec<f64>) {
    let values = series.iter().flat_map(|one| one.values.iter().flatten());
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
    let clean = [1.0, 2.0, 2.5, 5.0, 10.0]
        .into_iter()
        .find(|clean| mantissa <= *clean + 1e-9)
        .unwrap_or(10.0);
    clean * power
}

/// `value` short, for an axis: `1.5K`, `20M`, `0.25`.
pub(crate) fn compact(value: f64) -> String {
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
pub(crate) fn full(value: f64) -> String {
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

/// `value` with at most two decimals, and no trailing zeros.
fn trimmed(value: f64) -> String {
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}
