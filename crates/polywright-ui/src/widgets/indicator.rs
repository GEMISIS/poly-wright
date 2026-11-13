//! Things that show state without being pressed: tags, status dots and
//! pills, spinners, skeletons, monograms, and the creator's step rail and
//! progress rows.
//!
//! ```ignore
//! tag(ui, "web app", Tone::Accent);
//! status_pill(ui, AgentStatus::Working);
//! spinner(ui, 16.0);
//! skeleton(ui, vec2(240.0, 14.0));
//! monogram(ui, "NO", "Northstar", 28.0);
//! progress_row(ui, "Set up the project", ProgressState::Running, Some("Installing packages"));
//! let row = ProgressRow::new("Set up the project", ProgressState::Waiting)
//!     .detail(Some("Waiting for your OK"))
//!     .action("Review")
//!     .show(ui);
//! step_list(ui, &["Describe the project", "Shape the approach", "Generate workspace"], 1);
//! ```

use std::f32::consts::TAU;

use eframe::egui::{
    Align, Align2, Color32, CornerRadius, Layout, Rect, Response, Role, Sense, Stroke, StrokeKind,
    Ui, UiBuilder, Vec2, WidgetInfo, WidgetText, pos2, vec2,
};

use super::fit;
use crate::icons::{self, Icon};
use crate::theme::palette::monogram_colors;
use crate::theme::{Text, Tone, Weight, colors, font, motion, radius, space};

/// How often an animation asks for its next frame, in seconds: about 60
/// frames a second, and only while it is on screen.
pub(crate) const FRAME_SECS: f32 = 1.0 / 60.0;

/// Ask for the next frame of an animation.
fn next_frame(ui: &Ui) {
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_secs_f32(FRAME_SECS));
}

/// A [`tag`]'s padding, both sides together, around its text.
pub(crate) const TAG_PADDING: f32 = 16.0;

/// The room a [`tag`] in `tone` keeps for its icon: a danger tag's x.
fn tag_icon(tone: Tone) -> f32 {
    if tone == Tone::Danger { 14.0 } else { 0.0 }
}

/// How wide a [`tag`] of `text` in `tone` is drawn when it has room, so a
/// row can keep that much for it before laying out what shares its line.
pub fn tag_width(ui: &Ui, text: &str, tone: Tone) -> f32 {
    let (galley, _) = fit::line(ui, text, Text::Mono.font(), f32::INFINITY);
    galley.size().x + TAG_PADDING + tag_icon(tone)
}

/// A small tinted label in mono type, such as `web app` or `proposed`. A
/// danger tag carries the x icon, since the danger red sits close to the
/// accent and a failure is never told by color alone. It stays on one line
/// and never grows wider than the space it is in: longer text is cut with
/// "…" and said in full in its tooltip.
pub fn tag(ui: &mut Ui, text: &str, tone: Tone) -> Response {
    let p = colors(ui);
    let icon = tag_icon(tone);
    let room = ui.max_rect().width() - TAG_PADDING - icon;
    let (galley, cut) = fit::line(ui, text, Text::Mono.font(), room);
    let size = vec2(galley.size().x + TAG_PADDING + icon, 20.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    let fill = p.tone_subtle(tone);
    let text_color = p.tone(tone);
    ui.painter()
        .rect_filled(rect, CornerRadius::same(radius::TAG), fill);
    if tone == Tone::Danger {
        let at =
            Rect::from_center_size(pos2(rect.left() + 13.0, rect.center().y), Vec2::splat(10.0));
        icons::paint(ui.painter(), at, Icon::Close, text_color);
    }
    ui.painter().galley(
        pos2(
            rect.left() + 8.0 + icon,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        text_color,
    );
    if cut {
        response.on_hover_text(text)
    } else {
        response
    }
}

/// The opacity of a pulsing dot at `time` seconds: from 0.45 to 1 and back
/// every [`motion::PULSE`].
pub fn pulse_alpha(time: f64) -> f32 {
    let phase = (time as f32 / motion::PULSE).fract();
    let wave = 0.5 - 0.5 * (phase * TAU).cos();
    0.45 + 0.55 * (1.0 - wave)
}

/// Paint a status dot of `radius` at `center`, pulsing if asked.
pub(crate) fn paint_dot(
    ui: &Ui,
    center: eframe::egui::Pos2,
    radius: f32,
    tone: Tone,
    pulsing: bool,
) {
    let p = colors(ui);
    let mut color = p.tone_dot(tone);
    if pulsing {
        let time = ui.input(|input| input.time);
        color = color.gamma_multiply(pulse_alpha(time));
        next_frame(ui);
    }
    ui.painter().circle_filled(center, radius, color);
}

/// A small round dot in `tone`; a pulsing one breathes while something
/// runs.
pub fn status_dot(ui: &mut Ui, tone: Tone, pulsing: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
    paint_dot(ui, rect.center(), 4.0, tone, pulsing);
    response
}

/// What the Project Agent is doing, as the toolbar's pill shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AgentStatus {
    /// Idle and able to help.
    Ready,
    /// A turn or a task is running.
    Working,
    /// A question or an approval waits for the user.
    Waiting,
    /// No API key, or the project is not set up.
    NeedsSetup,
    /// The last turn failed.
    Error,
}

impl AgentStatus {
    /// What the pill says.
    pub fn label(self) -> &'static str {
        match self {
            Self::Ready => "Ready",
            Self::Working => "Working",
            Self::Waiting => "Waiting for you",
            Self::NeedsSetup => "Needs setup",
            Self::Error => "Error",
        }
    }

    /// The dot's tone.
    pub fn tone(self) -> Tone {
        match self {
            Self::Ready => Tone::Success,
            Self::Working => Tone::Accent,
            Self::Waiting | Self::NeedsSetup => Tone::Warning,
            Self::Error => Tone::Danger,
        }
    }
}

/// A pill with a status dot and the status in words. The dot pulses while
/// the agent works.
pub fn status_pill(ui: &mut Ui, status: AgentStatus) -> Response {
    let p = colors(ui);
    let label = status.label();
    let galley = WidgetText::from(Text::Callout.rich(label)).into_galley(
        ui,
        Some(eframe::egui::TextWrapMode::Extend),
        f32::INFINITY,
        Text::Callout.font(),
    );
    let size = vec2(galley.size().x + 12.0 + 8.0 + 8.0 + 12.0, 26.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Status, true, label));
    ui.painter().rect(
        rect,
        CornerRadius::same(radius::PILL),
        p.raised,
        Stroke::new(1.0, p.hairline),
        StrokeKind::Inside,
    );
    paint_dot(
        ui,
        pos2(rect.left() + 12.0 + 4.0, rect.center().y),
        3.5,
        status.tone(),
        status == AgentStatus::Working,
    );
    ui.painter().galley(
        pos2(
            rect.left() + 12.0 + 8.0 + 8.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        p.text_secondary,
    );
    response
}

/// Paint a spinner in `rect`, turning with the clock.
pub(crate) fn paint_spinning(ui: &Ui, rect: Rect, color: Color32) {
    let time = ui.input(|input| input.time) as f32;
    let angle = time / motion::SPIN * TAU;
    icons::paint_spinner(ui.painter(), rect, color, angle);
    next_frame(ui);
}

/// An accent arc that turns while something loads.
pub fn spinner(ui: &mut Ui, size: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::ProgressIndicator, true, "Loading"));
    paint_spinning(ui, rect, colors(ui).accent);
    response
}

/// A small ring showing how far something has come: a faint track, and the
/// accent arc from the top, clockwise, for `fraction` (0 to 1) of it.
pub fn progress_ring(ui: &mut Ui, fraction: f32, size: f32) -> Response {
    let p = colors(ui);
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let fraction = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let percent = (fraction * 100.0).round();
    response.widget_info(|| {
        WidgetInfo::labeled(Role::ProgressIndicator, true, format!("{percent:.0}% done"))
    });
    let width = (size / 7.0).max(1.5);
    let radius = (size - width) / 2.0;
    let center = rect.center();
    ui.painter()
        .circle_stroke(center, radius, Stroke::new(width, p.hairline));
    let steps = (fraction * 48.0).ceil() as usize;
    if steps > 0 {
        let points: Vec<_> = (0..=steps)
            .map(|step| {
                let angle = fraction * TAU * step as f32 / steps as f32 - TAU / 4.0;
                center + radius * Vec2::angled(angle)
            })
            .collect();
        ui.painter().add(eframe::egui::Shape::line(
            points,
            Stroke::new(width, p.accent),
        ));
    }
    response
}

/// A placeholder of `size` for content on its way: a rounded block with a
/// slow shimmer passing over it.
pub fn skeleton(ui: &mut Ui, size: Vec2) -> Response {
    let p = colors(ui);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let corner = CornerRadius::same(6);
    ui.painter().rect_filled(rect, corner, p.raised_hover);
    let time = ui.input(|input| input.time) as f32;
    let phase = (time / motion::SHIMMER).fract();
    let band = rect.width().max(1.0) * 0.4;
    let x = rect.left() - band + phase * (rect.width() + band * 2.0);
    let shine = Rect::from_x_y_ranges(
        x.max(rect.left())..=(x + band).min(rect.right()),
        rect.y_range(),
    );
    if shine.width() > 0.0 {
        ui.painter()
            .rect_filled(shine, corner, p.hairline.gamma_multiply(0.6));
    }
    next_frame(ui);
    response
}

/// A rounded tile holding up to two letters, colored by a hue chosen from
/// `seed` (the same seed, the same hue).
pub fn monogram(ui: &mut Ui, letters: &str, seed: &str, size: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Image, true, letters));
    let (fill, text) = monogram_colors(seed, ui.visuals().dark_mode);
    let corner = CornerRadius::same((size * 0.26).round() as u8);
    ui.painter().rect_filled(rect, corner, fill);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        letters,
        font((size * 0.4).round(), Weight::SemiBold),
        text,
    );
    response
}

/// The two letters a monogram shows for `title`: the initials of its first
/// two words, or the first two letters of a single word, in capitals.
pub fn initials(title: &str) -> String {
    let words: Vec<&str> = title.split_whitespace().collect();
    let letters: String = match words.as_slice() {
        [] => "?".to_string(),
        [one] => one.chars().take(2).collect(),
        [first, second, ..] => first
            .chars()
            .take(1)
            .chain(second.chars().take(1))
            .collect(),
    };
    letters.to_uppercase()
}

/// Where a step of a long piece of work is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProgressState {
    /// Not started.
    Pending,
    /// Under way.
    Running,
    /// Paused until the user answers something, such as an agent asking
    /// for their OK.
    Waiting,
    /// Finished.
    Done,
    /// Failed.
    Failed,
    /// Not needed.
    Skipped,
}

impl ProgressState {
    /// The state in a word or two, as screen readers hear it.
    pub fn words(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Waiting => "waiting for you",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
        }
    }
}

/// One row of a progress checklist, with an optional link at its end.
///
/// ```ignore
/// let row = ProgressRow::new("Set up the project", ProgressState::Waiting)
///     .detail(Some("Waiting for your OK"))
///     .action("Review")
///     .show(ui);
/// if row.action.is_some_and(|link| link.clicked()) { .. }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProgressRow<'a> {
    label: &'a str,
    state: ProgressState,
    detail: Option<&'a str>,
    action: Option<&'a str>,
}

/// What a [`ProgressRow`] answered.
pub struct ProgressOutput {
    /// The row.
    pub row: Response,
    /// Its link, when it has one.
    pub action: Option<Response>,
}

/// The height of a progress row.
pub const PROGRESS_ROW: f32 = 40.0;

/// Where a progress row's text starts, past its mark.
const PROGRESS_TEXT: f32 = 34.0;

/// How wide a tooltip holding long text grows before it wraps.
pub const TOOLTIP_WIDTH: f32 = 420.0;

impl<'a> ProgressRow<'a> {
    /// A row for the step `label`, in `state`.
    pub fn new(label: &'a str, state: ProgressState) -> Self {
        Self {
            label,
            state,
            detail: None,
            action: None,
        }
    }

    /// What it is doing, why it failed, or what it waits for, on the right.
    pub fn detail(mut self, detail: Option<&'a str>) -> Self {
        self.detail = detail;
        self
    }

    /// A link at the row's end, such as "Review".
    pub fn action(mut self, text: &'a str) -> Self {
        self.action = Some(text);
        self
    }

    /// Draw it: an indicator, the step, and on the right the detail (or
    /// "done", for a done row given none, or "skipped") in mono, then the
    /// link. Everything stays on one
    /// line, whatever the text: the step and the detail are cut with "…"
    /// to the room there is, and the row's tooltip says them in full.
    pub fn show(self, ui: &mut Ui) -> ProgressOutput {
        let p = colors(ui);
        let width = ui.available_width();
        let (rect, response) = ui.allocate_exact_size(vec2(width, PROGRESS_ROW), Sense::hover());
        let state = self.state;
        let name = format!("{}: {}", self.label, state.words());
        let (right_text, right_color) = match (state, self.detail) {
            (ProgressState::Done, detail) => (detail.or(Some("done")), p.text_tertiary),
            (ProgressState::Skipped, _) => (Some("skipped"), p.text_tertiary),
            (ProgressState::Failed, detail) => (detail, p.danger),
            (ProgressState::Waiting, detail) => (detail, p.tone(Tone::Warning)),
            (_, detail) => (detail, p.text_tertiary),
        };
        let value = right_text.map(fit::one_line);
        response.widget_info(|| WidgetInfo {
            current_text_value: value.clone(),
            ..WidgetInfo::labeled(Role::ListItem, true, &name)
        });
        paint_progress_mark(ui, rect, state);
        let mut right = rect.right();
        let action = self.action.map(|text| {
            let size = vec2(fit::natural(ui, text, Text::Callout.font()), PROGRESS_ROW);
            let at = Rect::from_min_size(pos2(right - size.x, rect.top()), size);
            right = at.left() - space::S12;
            let mut child = ui.new_child(
                UiBuilder::new()
                    .max_rect(at)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            super::link(&mut child, text)
        });
        let text_left = rect.left() + PROGRESS_TEXT;
        let label_font = Text::Body.font();
        let lead = fit::natural(ui, self.label, label_font.clone());
        let trail = right_text.map_or(0.0, |text| fit::natural(ui, text, Text::Mono.font()));
        let (lead, trail) = fit::share(right - text_left, lead, trail, space::S16);
        let label_color = match state {
            ProgressState::Pending | ProgressState::Skipped => p.text_secondary,
            _ => p.text,
        };
        let (label, mut cut) = fit::line(ui, self.label, label_font, lead);
        let middle = rect.center().y;
        ui.painter().galley(
            pos2(text_left, middle - label.size().y / 2.0),
            label,
            label_color,
        );
        if let Some(text) = right_text {
            let (detail, detail_cut) = fit::line(ui, text, Text::Mono.font(), trail);
            cut |= detail_cut;
            let at = pos2(right - detail.size().x, middle - detail.size().y / 2.0);
            ui.painter().galley(at, detail, right_color);
        }
        let row = if cut {
            let (label, detail) = (self.label, right_text);
            response.on_hover_ui(|ui| progress_tooltip(ui, label, detail))
        } else {
            response
        };
        ProgressOutput { row, action }
    }
}

/// A progress row's tooltip: the step, and the detail in full, wrapped.
fn progress_tooltip(ui: &mut Ui, label: &str, detail: Option<&str>) {
    let p = colors(ui);
    ui.set_max_width(TOOLTIP_WIDTH);
    ui.label(Text::BodyStrong.color(label, p.text));
    if let Some(detail) = detail {
        ui.add(eframe::egui::Label::new(Text::Mono.color(detail, p.text_secondary)).wrap());
    }
}

/// Paint a progress row's indicator for `state`, at the start of `row`.
fn paint_progress_mark(ui: &Ui, row: Rect, state: ProgressState) {
    let p = colors(ui);
    let mark = Rect::from_center_size(pos2(row.left() + 11.0, row.center().y), Vec2::splat(20.0));
    let painter = ui.painter();
    match state {
        ProgressState::Pending => {
            painter.circle_stroke(mark.center(), 8.0, Stroke::new(1.5, p.border_strong));
        }
        ProgressState::Running => paint_spinning(ui, mark.shrink(2.0), p.accent),
        ProgressState::Waiting => {
            painter.circle_filled(mark.center(), 10.0, p.tone_subtle(Tone::Warning));
            painter.circle_filled(mark.center(), 4.0, p.tone_dot(Tone::Warning));
        }
        ProgressState::Done => {
            painter.circle_filled(mark.center(), 10.0, p.success_subtle);
            icons::paint(painter, mark.shrink(4.0), Icon::Check, p.success);
        }
        ProgressState::Failed => {
            painter.circle_filled(mark.center(), 10.0, p.danger_subtle);
            icons::paint(painter, mark.shrink(5.0), Icon::Close, p.danger);
        }
        ProgressState::Skipped => {
            painter.hline(
                (mark.center().x - 5.0)..=(mark.center().x + 5.0),
                mark.center().y,
                Stroke::new(1.5, p.text_tertiary),
            );
        }
    }
}

/// One row of a progress checklist: an indicator, the step, and on the
/// right `detail` (what it is doing, or why it failed) or "done". It stays
/// on its line whatever the text; see [`ProgressRow::show`].
pub fn progress_row(
    ui: &mut Ui,
    label: &str,
    state: ProgressState,
    detail: Option<&str>,
) -> Response {
    ProgressRow::new(label, state).detail(detail).show(ui).row
}

/// The creator's rail: numbered steps, the ones before `current` done
/// (accent with a check), `current` filled and bold, the rest outlined.
pub fn step_list(ui: &mut Ui, steps: &[&str], current: usize) -> Response {
    let p = colors(ui);
    let row = 40.0;
    let width = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(vec2(width, row * steps.len() as f32), Sense::hover());
    for (index, label) in steps.iter().enumerate() {
        let top = rect.top() + row * index as f32;
        let center = pos2(rect.left() + 12.0, top + row / 2.0);
        let (circle_fill, number_color, text, text_font) = match index.cmp(&current) {
            std::cmp::Ordering::Less => {
                (p.accent, p.on_accent, p.text_secondary, Text::Body.font())
            }
            std::cmp::Ordering::Equal => {
                (p.accent, p.on_accent, p.text, font(14.0, Weight::SemiBold))
            }
            std::cmp::Ordering::Greater => (
                Color32::TRANSPARENT,
                p.text_tertiary,
                p.text_tertiary,
                Text::Body.font(),
            ),
        };
        let painter = ui.painter();
        painter.circle(
            center,
            11.0,
            circle_fill,
            Stroke::new(
                1.5,
                if index > current {
                    p.border_strong
                } else {
                    p.accent
                },
            ),
        );
        if index < current {
            icons::paint(
                painter,
                Rect::from_center_size(center, Vec2::splat(12.0)),
                Icon::Check,
                number_color,
            );
        } else {
            painter.text(
                center,
                Align2::CENTER_CENTER,
                (index + 1).to_string(),
                font(12.0, Weight::SemiBold),
                number_color,
            );
        }
        painter.text(
            pos2(rect.left() + 34.0, center.y),
            Align2::LEFT_CENTER,
            *label,
            text_font,
            text,
        );
        let id = response.id.with(index);
        let state = match index.cmp(&current) {
            std::cmp::Ordering::Less => "done",
            std::cmp::Ordering::Equal => "current",
            std::cmp::Ordering::Greater => "to do",
        };
        let name = format!("Step {}: {label} ({state})", index + 1);
        let step = ui.interact(
            Rect::from_min_size(pos2(rect.left(), top), vec2(width, row)),
            id,
            Sense::hover(),
        );
        step.widget_info(|| WidgetInfo::labeled(Role::ListItem, true, &name));
    }
    response
}
