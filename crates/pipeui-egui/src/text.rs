//! The text elements: text, code, progress and badge.

use egui::text::LayoutJob;
use egui::{
    Align2, Color32, CornerRadius, Margin, Rect, Sense, Stroke, TextFormat, Ui, pos2, vec2,
};
use pipeui_core::wellknown::Level;

use crate::decode::{self, Shown};
use crate::elements::{Cx, El};
use crate::layout::stacked;
use crate::theme::Theme;

/// A progress bar's thickness.
pub const BAR: f32 = 6.0;
/// The widest a progress bar gets beside other elements in a row; in a
/// column it takes the column's width.
pub const BAR_IN_ROW: f32 = 240.0;
/// The room around a badge's text.
pub const BADGE_PAD: egui::Vec2 = vec2(8.0, 2.0);

/// The text an element shows: its `value` port, else its `text` prop.
fn content(el: &El<'_>, cx: &Cx<'_>) -> String {
    match cx.value(el.node, "value") {
        Some(payload) => decode::text_of(payload),
        None => el.str("text").unwrap_or_default().to_owned(),
    }
}

/// A line or paragraph of plain text.
pub(crate) fn text(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let theme = cx.host.theme();
    let (shown, level) = match cx.value(el.node, "value") {
        Some(payload) => decode::spoken(payload),
        None => (el.str("text").unwrap_or_default().to_owned(), None),
    };
    let rich = egui::RichText::new(shown);
    let rich = match el.str("style") {
        Some("title") => rich.size(theme.title_size).strong().color(theme.text),
        Some("heading") => rich.size(theme.heading_size).strong().color(theme.text),
        Some("caption") => rich.size(theme.caption_size).color(theme.text_secondary),
        Some("mono") => rich.font(theme.mono()).color(theme.text),
        _ => rich.size(theme.body_size).color(theme.text),
    };
    // A level tones the text, as it does a badge.
    // Something still going on stays quiet.
    let rich = match level {
        Some(Level::Pending) => rich.color(theme.text_secondary),
        Some(level) => rich.color(theme.level(level)),
        None => rich,
    };
    let label = egui::Label::new(rich);
    let label = match el.bool("wrap", true) {
        true => label.wrap(),
        false => label.truncate(),
    };
    ui.add(label);
}

/// Code in a monospace block, JSON pretty-printed (a list of strings, such
/// as a log's last lines, as its lines), with optional line numbers.
pub(crate) fn code(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let theme = cx.host.theme().clone();
    let source = match cx.value(el.node, "value") {
        Some(payload) if payload.mime.is_json() => payload
            .as_json()
            .map(|value| {
                decode::string_lines(&value)
                    .unwrap_or_else(|| serde_json::to_string_pretty(&value).unwrap_or_default())
            })
            .unwrap_or_else(|_| decode::text_of(payload)),
        _ => content(el, cx),
    };
    let job = code_job(&source, &theme, el.bool("line_numbers", false));
    let wrap = el.bool("wrap", false);
    let height = el
        .f64("height")
        .map_or(f32::INFINITY, |height| height as f32);
    egui::Frame::NONE
        .fill(theme.inset)
        .stroke(Stroke::new(1.0, theme.hairline))
        .corner_radius(theme.radius)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            stacked(ui, |ui| {
                let scroll = match wrap {
                    true => egui::ScrollArea::vertical(),
                    false => egui::ScrollArea::both(),
                };
                scroll
                    .id_salt(el.id())
                    .max_height(height)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let label = egui::Label::new(job);
                        let label = match wrap {
                            true => label.wrap(),
                            false => label.extend(),
                        };
                        ui.add(label);
                    });
            });
        });
}

/// `source` as one layout job in the theme's mono type, each line after its
/// number when `numbers`.
pub fn code_job(source: &str, theme: &Theme, numbers: bool) -> LayoutJob {
    let mut job = LayoutJob::default();
    let text = TextFormat::simple(theme.mono(), theme.text);
    let number = TextFormat::simple(theme.mono(), theme.text_tertiary);
    let lines: Vec<&str> = source.split('\n').collect();
    let width = lines.len().to_string().len();
    for (at, line) in lines.iter().enumerate() {
        if numbers {
            job.append(&format!("{:>width$}  ", at + 1), 0.0, number.clone());
        }
        let end = if at + 1 < lines.len() { "\n" } else { "" };
        job.append(&format!("{line}{end}"), 0.0, text.clone());
    }
    job
}

/// A progress bar, a spinner while busy, or a finished run's outcome.
pub(crate) fn progress(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let theme = cx.host.theme().clone();
    let shown = cx
        .value(el.node, "value")
        .map_or(Shown::Resting, decode::progress_of);
    let prop = el.str("label").map(str::to_owned);
    match shown {
        Shown::Busy(label) => {
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::Spinner::new());
                let label = prop.or(label).unwrap_or_default();
                ui.label(egui::RichText::new(label).color(theme.text_secondary));
            });
        }
        Shown::Fraction(fraction, label) => {
            let label = prop.or(label);
            bar(ui, &theme, fraction, theme.ok, label.as_deref(), true);
        }
        Shown::Done(level, text) => {
            let label = prop.map_or(text.clone(), |prop| format!("{prop}: {text}"));
            bar(ui, &theme, 1.0, theme.level(level), Some(&label), false);
        }
        Shown::Resting => {}
    }
}

/// A labelled bar `fraction` full in `color`, with the percentage when
/// `percent`.
fn bar(
    ui: &mut Ui,
    theme: &Theme,
    fraction: f64,
    color: Color32,
    label: Option<&str>,
    percent: bool,
) {
    let text = match (label, percent) {
        (Some(label), true) => format!("{label} {}%", (fraction * 100.0).round()),
        (Some(label), false) => label.to_owned(),
        (None, _) => format!("{}%", (fraction * 100.0).round()),
    };
    let width = match ui.layout().is_horizontal() {
        true => ui.available_width().min(BAR_IN_ROW),
        false => ui.available_width(),
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
    let name = text.clone();
    response.widget_info(move || {
        egui::WidgetInfo::labeled(egui::Role::ProgressIndicator, true, name.clone())
    });
    ui.painter().text(
        rect.min,
        Align2::LEFT_TOP,
        &text,
        theme.font(theme.body_size),
        theme.text,
    );
    let track = Rect::from_min_max(pos2(rect.left(), rect.bottom() - BAR), rect.max);
    let corner = CornerRadius::same(3);
    ui.painter().rect_filled(track, corner, theme.hairline);
    if fraction > 0.0 {
        let filled = Rect::from_min_size(
            track.min,
            vec2((track.width() * fraction as f32).max(BAR), BAR),
        );
        ui.painter().rect_filled(filled, corner, color);
    }
}

/// A short colored status label.
pub(crate) fn badge(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let theme = cx.host.theme().clone();
    let level = el.str("level").map_or(Level::Unknown, decode::level_named);
    let status = match cx.value(el.node, "value") {
        Some(payload) => decode::status_of(payload, level),
        None => pipeui_core::wellknown::Status {
            level,
            text: el.str("text").unwrap_or_default().to_owned(),
            detail: None,
        },
    };
    let color = theme.level(status.level);
    // Sized to its text and nothing else: allocated at its own size, it
    // never takes a centred or stretched row's height.
    let text = egui::RichText::new(&status.text)
        .size(theme.caption_size)
        .color(color);
    // In a wrapping row the badge moves to the next line when it doesn't
    // fit what is left of this one; its text wraps only when it can't fit
    // a line of its own (the visible width), never into a sliver.
    let room = match ui.layout().main_wrap() && ui.layout().is_horizontal() {
        true => ui.available_width().max(ui.clip_rect().width()),
        false => ui.available_width(),
    };
    let wrap = (room - 2.0 * BADGE_PAD.x).max(0.0);
    let galley = egui::WidgetText::from(text).into_galley(
        ui,
        Some(egui::TextWrapMode::Wrap),
        wrap,
        theme.font(theme.caption_size),
    );
    let size = galley.size() + 2.0 * BADGE_PAD;
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(10),
        color.gamma_multiply(0.16),
        Stroke::new(1.0, color),
        egui::StrokeKind::Inside,
    );
    painter.galley(rect.min + BADGE_PAD, galley, color);
    let name = status.text.clone();
    response.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Status, true, name.clone()));
    if let Some(detail) = status.detail {
        response.on_hover_text(detail);
    }
}
