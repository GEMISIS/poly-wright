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
//! progress_row(ui, "Scaffold the project", ProgressState::Running, Some("Installing packages"));
//! step_list(ui, &["Describe the product", "Shape the approach", "Generate workspace"], 1);
//! ```

use std::f32::consts::TAU;

use eframe::egui::{
    Align2, Color32, CornerRadius, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, Vec2,
    WidgetInfo, WidgetText, pos2, vec2,
};

use crate::icons::{self, Icon};
use crate::theme::palette::monogram_colors;
use crate::theme::{Text, Tone, Weight, colors, font, motion, radius};

/// How often an animation asks for its next frame, in seconds: about 60
/// frames a second, and only while it is on screen.
pub(crate) const FRAME_SECS: f32 = 1.0 / 60.0;

/// Ask for the next frame of an animation.
fn next_frame(ui: &Ui) {
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_secs_f32(FRAME_SECS));
}

/// A small tinted label in mono type, such as `web app` or `proposed`. A
/// danger tag carries the x icon, since the danger red sits close to the
/// accent and a failure is never told by color alone.
pub fn tag(ui: &mut Ui, text: &str, tone: Tone) -> Response {
    let p = colors(ui);
    let galley = WidgetText::from(Text::Mono.rich(text)).into_galley(
        ui,
        Some(eframe::egui::TextWrapMode::Extend),
        f32::INFINITY,
        Text::Mono.font(),
    );
    let icon = if tone == Tone::Danger { 14.0 } else { 0.0 };
    let size = vec2(galley.size().x + 16.0 + icon, 20.0);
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
    response
}

/// The opacity of a pulsing dot at `time` seconds: from 0.45 to 1 and back
/// every [`motion::PULSE`].
pub fn pulse_alpha(time: f64) -> f32 {
    let phase = (time as f32 / motion::PULSE).fract();
    let wave = 0.5 - 0.5 * (phase * TAU).cos();
    0.45 + 0.55 * (1.0 - wave)
}

/// Paint a status dot of `radius` at `center`, pulsing if asked.
fn paint_dot(ui: &Ui, center: eframe::egui::Pos2, radius: f32, tone: Tone, pulsing: bool) {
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
    /// Finished.
    Done,
    /// Failed.
    Failed,
    /// Not needed.
    Skipped,
}

/// One row of a progress checklist: an indicator, the step, and on the
/// right `detail` (what it is doing, or why it failed) or "done".
pub fn progress_row(
    ui: &mut Ui,
    label: &str,
    state: ProgressState,
    detail: Option<&str>,
) -> Response {
    let p = colors(ui);
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
    let words = match state {
        ProgressState::Pending => "pending",
        ProgressState::Running => "running",
        ProgressState::Done => "done",
        ProgressState::Failed => "failed",
        ProgressState::Skipped => "skipped",
    };
    let name = format!("{label}: {words}");
    response.widget_info(|| WidgetInfo::labeled(Role::ListItem, true, &name));
    let mark = Rect::from_center_size(pos2(rect.left() + 11.0, rect.center().y), Vec2::splat(20.0));
    let painter = ui.painter();
    match state {
        ProgressState::Pending => {
            painter.circle_stroke(mark.center(), 8.0, Stroke::new(1.5, p.border_strong));
        }
        ProgressState::Running => paint_spinning(ui, mark.shrink(2.0), p.accent),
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
    let label_color = match state {
        ProgressState::Pending | ProgressState::Skipped => p.text_secondary,
        _ => p.text,
    };
    let text_left = rect.left() + 34.0;
    ui.painter().text(
        pos2(text_left, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        Text::Body.font(),
        label_color,
    );
    let (right, right_color) = match (state, detail) {
        (ProgressState::Done, _) => (Some("done"), p.text_tertiary),
        (ProgressState::Skipped, _) => (Some("skipped"), p.text_tertiary),
        (ProgressState::Failed, Some(detail)) => (Some(detail), p.danger),
        (_, detail) => (detail, p.text_tertiary),
    };
    if let Some(right) = right {
        ui.painter().text(
            pos2(rect.right(), rect.center().y),
            Align2::RIGHT_CENTER,
            right,
            Text::Mono.font(),
            right_color,
        );
    }
    response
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
