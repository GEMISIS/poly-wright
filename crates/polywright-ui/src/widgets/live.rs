//! The project window's live pieces: the agent pill in the toolbar, the
//! pace sparkline in the status bar, and the dashed tile that adds a panel.
//!
//! ```ignore
//! let pill = AgentPill { label: "agents", count: Some(3), tone: Tone::Accent, pulse: Some(0.8) };
//! if agent_pill(ui, pill).on_hover_text("Project Agent · coder (+2 sub-agents)").clicked() { .. }
//! sparkline(ui, &pace.recent_buckets(now), vec2(60.0, 14.0));
//! if add_tile(ui, "New panel", "Ask the Project Agent for one", 120.0).clicked() { .. }
//! ```
//!
//! The pill is meant to feel alive without feeling like a game: small mono
//! numerals, and a dot that breathes a little faster as the agents get
//! busier ([`pulse_period`]).

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use eframe::egui::{
    CornerRadius, Pos2, Rect, Response, Role, Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
    WidgetInfo, WidgetText, epaint::PathShape, pos2, vec2,
};

use super::{blend, ease, focus_ring, hand};
use crate::icons::{self, Icon};
use crate::theme::{Text, Tone, Weight, colors, font, motion, radius};

/// How long one breath of the agent pill's dot takes, in seconds, when the
/// agents took `per_min` actions over the last minute: the calm
/// [`motion::PULSE`] when idle, quickening to half of it at 120 a minute
/// and no faster.
pub fn pulse_period(per_min: u32) -> f32 {
    let busy = (per_min as f32 / 120.0).min(1.0);
    motion::PULSE * (1.0 - 0.5 * busy)
}

/// The opacity of a dot breathing once every `period` seconds, at `time`:
/// from 1 down to 0.45 and back.
pub fn breath(time: f64, period: f32) -> f32 {
    let phase = (time as f32 / period).fract();
    let wave = 0.5 - 0.5 * (phase * TAU).cos();
    0.45 + 0.55 * (1.0 - wave)
}

/// What an [`agent_pill`] shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AgentPill<'a> {
    /// The words, such as `agents` after a count, or `Ready`.
    pub label: &'a str,
    /// A count drawn in mono numerals before the words.
    pub count: Option<u32>,
    /// The dot's tone.
    pub tone: Tone,
    /// How long one breath of the dot takes, in seconds, or `None` for a
    /// still dot.
    pub pulse: Option<f32>,
}

/// A pill-shaped button: a status dot, an optional count in mono numerals,
/// and a few words. Screen readers call it by what it says, such as
/// `3 agents` or `Ready`.
pub fn agent_pill(ui: &mut Ui, pill: AgentPill<'_>) -> Response {
    let p = colors(ui);
    let count = pill.count.map(|count| {
        WidgetText::from(count.to_string()).into_galley(
            ui,
            Some(eframe::egui::TextWrapMode::Extend),
            f32::INFINITY,
            font(12.0, Weight::MonoMedium),
        )
    });
    let words = WidgetText::from(Text::Callout.rich(pill.label)).into_galley(
        ui,
        Some(eframe::egui::TextWrapMode::Extend),
        f32::INFINITY,
        Text::Callout.font(),
    );
    let count_width = count.as_ref().map_or(0.0, |galley| galley.size().x + 5.0);
    let width = 12.0 + 8.0 + 8.0 + count_width + words.size().x + 12.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 26.0), Sense::click());
    let said = match pill.count {
        Some(count) => format!("{count} {}", pill.label),
        None => pill.label.to_string(),
    };
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &said));
    let ease = ease(ui, &response);
    let corner = CornerRadius::same(radius::PILL);
    let fill = blend(ease, p.raised, p.raised_hover, p.raised_hover);
    let border = blend(ease, p.hairline, p.border, p.border_strong);
    ui.painter().rect(
        rect,
        corner,
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    focus_ring(ui, &response, rect, corner);
    let mut color = p.tone_dot(pill.tone);
    if let Some(period) = pill.pulse {
        color = color.gamma_multiply(breath(ui.input(|input| input.time), period));
        ui.ctx()
            .request_repaint_after_secs(super::indicator::FRAME_SECS);
    }
    let dot = pos2(rect.left() + 16.0, rect.center().y);
    ui.painter().circle_filled(dot, 3.5, color);
    let mut x = rect.left() + 28.0;
    if let Some(count) = count {
        let size = count.size();
        ui.painter()
            .galley(pos2(x, rect.center().y - size.y / 2.0), count, p.text);
        x += size.x + 5.0;
    }
    let size = words.size();
    ui.painter().galley(
        pos2(x, rect.center().y - size.y / 2.0),
        words,
        p.text_secondary,
    );
    hand(ui, response)
}

/// The points of a line through `counts`, oldest on the left, scaled so the
/// busiest second touches the top of `rect`. Nothing counted is a flat line
/// along the bottom.
pub fn spark_points(counts: &[u32], rect: Rect) -> Vec<Pos2> {
    let most = counts.iter().copied().max().unwrap_or(0).max(1) as f32;
    let steps = counts.len().saturating_sub(1).max(1) as f32;
    counts
        .iter()
        .enumerate()
        .map(|(index, count)| {
            let x = rect.left() + rect.width() * index as f32 / steps;
            let y = rect.bottom() - rect.height() * (*count as f32 / most);
            pos2(x, y)
        })
        .collect()
}

/// A tiny, muted line of `counts` in a `size` box, with a faint fill under
/// it: the last minute of agent actions, a second a point.
pub fn sparkline(ui: &mut Ui, counts: &[u32], size: Vec2) -> Response {
    let p = colors(ui);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let total: u32 = counts.iter().sum();
    let name = format!("{total} actions in the last minute");
    response.widget_info(|| WidgetInfo::labeled(Role::Image, true, &name));
    let points = spark_points(counts, rect);
    let mut under = points.clone();
    under.push(rect.right_bottom());
    under.push(rect.left_bottom());
    let line = p.text_tertiary;
    ui.painter().add(PathShape::convex_polygon(
        under,
        line.gamma_multiply(0.12),
        Stroke::NONE,
    ));
    ui.painter()
        .add(PathShape::line(points, Stroke::new(1.2, line)));
    response
}

/// The outline of a rounded rectangle, `corner` round, as points for a
/// dashed line: each corner a quarter circle, the sides straight.
pub fn rounded_outline(rect: Rect, corner: f32) -> Vec<Pos2> {
    let corner = corner.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let centers = [
        (pos2(rect.right() - corner, rect.top() + corner), -FRAC_PI_2),
        (pos2(rect.right() - corner, rect.bottom() - corner), 0.0),
        (
            pos2(rect.left() + corner, rect.bottom() - corner),
            FRAC_PI_2,
        ),
        (pos2(rect.left() + corner, rect.top() + corner), PI),
    ];
    let mut points = vec![pos2(rect.left() + corner, rect.top())];
    for (center, start) in centers {
        for step in 0..=6 {
            let angle = start + FRAC_PI_2 * step as f32 / 6.0;
            points.push(center + corner * Vec2::angled(angle));
        }
    }
    points.push(pos2(rect.left() + corner, rect.top()));
    points
}

/// A dashed, card-sized tile that adds something, such as a new panel: a
/// plus in a soft circle, `label` and a `caption`, at least `min_height`
/// tall. It fills under the pointer and acts like a button named `label`.
pub fn add_tile(ui: &mut Ui, label: &str, caption: &str, min_height: f32) -> Response {
    let p = colors(ui);
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, min_height), Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    let ease = ease(ui, &response);
    let corner = CornerRadius::same(radius::CARD);
    let fill = blend(
        ease,
        eframe::egui::Color32::TRANSPARENT,
        p.raised_hover.gamma_multiply(0.6),
        p.raised_hover,
    );
    ui.painter().rect_filled(rect, corner, fill);
    let border = blend(ease, p.border, p.border_strong, p.border_strong);
    let outline = rounded_outline(rect.shrink(0.5), f32::from(radius::CARD));
    ui.painter().extend(Shape::dashed_line(
        &outline,
        Stroke::new(1.0, border),
        5.0,
        4.0,
    ));
    focus_ring(ui, &response, rect, corner);
    let text = p.text_secondary.lerp_to_gamma(p.text, ease.hover);
    let middle = rect.center();
    let circle = pos2(middle.x, middle.y - 18.0);
    ui.painter().circle_filled(circle, 14.0, p.raised_hover);
    icons::paint(
        ui.painter(),
        Rect::from_center_size(circle, Vec2::splat(14.0)),
        Icon::Plus,
        text,
    );
    ui.painter().text(
        pos2(middle.x, middle.y + 10.0),
        eframe::egui::Align2::CENTER_CENTER,
        label,
        font(14.0, Weight::Medium),
        text,
    );
    ui.painter().text(
        pos2(middle.x, middle.y + 28.0),
        eframe::egui::Align2::CENTER_CENTER,
        caption,
        Text::Caption.font(),
        p.text_tertiary,
    );
    hand(ui, response)
}

#[cfg(test)]
mod tests;
