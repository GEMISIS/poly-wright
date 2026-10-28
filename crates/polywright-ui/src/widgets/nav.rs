//! The nav's rows.
//!
//! ```ignore
//! let item = NavItem { label: "Roadmap", badge: Some("3 goals"), selected: true, ..NavItem::default() };
//! if nav_row(ui, item).clicked() { .. }
//! nav_row(ui, NavItem { label: "New panel", icon: Some(Icon::Plus), subtle: true, ..NavItem::default() });
//! ```

use eframe::egui::{
    Color32, CornerRadius, Rect, Response, Role, Sense, Stroke, StrokeKind, TextWrapMode, Ui, Vec2,
    WidgetInfo, WidgetText, pos2, vec2,
};

use super::fit;
use super::indicator::paint_spinning;
use super::{blend, ease, focus_ring, hand};
use crate::icons::{self, Icon};
use crate::theme::{Text, Tone, Weight, colors, control, font, radius};

/// A panel's transition state, as its nav row shows it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum NavState {
    /// Nothing to report.
    #[default]
    Idle,
    /// The agent is making it: a spinner.
    Generating,
    /// The agent proposed it and the user has not kept it yet: a tag.
    Proposed,
    /// Its content changed since the user last looked: an accent dot.
    Updated,
    /// It is new to the workspace, landed by a task or arrived from the
    /// project's files, and the user has not looked at it yet: an accent dot
    /// with "New".
    New,
    /// It could not be made or drawn: a danger dot.
    Failed,
    /// It shows, but its check found problems: a warning tag.
    Problems,
}

/// What a [`nav_row`] shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NavItem<'a> {
    /// The row's text.
    pub label: &'a str,
    /// A count or note on the right in small mono, such as `3 goals`.
    pub badge: Option<&'a str>,
    /// Whether it is the page shown.
    pub selected: bool,
    /// Its transition state.
    pub state: NavState,
    /// An icon before the label.
    pub icon: Option<Icon>,
    /// A quieter row, such as "New panel": tertiary text.
    pub subtle: bool,
}

/// Paint a small state tag in `tone` ending at `right`, centered on `row`'s
/// middle: a failure carries its x icon as well as its word. Returns where
/// the next thing on the left ends.
fn state_tag(ui: &Ui, row: Rect, right: f32, text: &str, tone: Tone) -> f32 {
    let p = colors(ui);
    let color = p.tone(tone);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), Text::MonoSmall.font(), color);
    let icon = if tone == Tone::Danger { 12.0 } else { 0.0 };
    let tag = Rect::from_min_max(
        pos2(right - galley.size().x - 12.0 - icon, row.center().y - 9.0),
        pos2(right, row.center().y + 9.0),
    );
    ui.painter()
        .rect_filled(tag, CornerRadius::same(radius::TAG), p.tone_subtle(tone));
    if tone == Tone::Danger {
        let at = Rect::from_center_size(pos2(tag.left() + 11.0, tag.center().y), Vec2::splat(9.0));
        icons::paint(ui.painter(), at, Icon::Close, color);
    }
    ui.painter().galley(
        pos2(
            tag.left() + 6.0 + icon,
            tag.center().y - galley.size().y / 2.0,
        ),
        galley,
        color,
    );
    tag.left() - 8.0
}

/// One row of the nav, 34 points tall. The selected row is raised and
/// outlined; others take a faint fill under the pointer. The label and the
/// badge share one line: either is cut with "…" when they don't both fit,
/// and the tooltip says what was cut.
pub fn nav_row(ui: &mut Ui, item: NavItem<'_>) -> Response {
    let p = colors(ui);
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, control::NAV_ROW), Sense::click());
    let enabled = ui.is_enabled();
    let state = match item.state {
        NavState::Idle => None,
        NavState::Generating => Some("generating"),
        NavState::Proposed => Some("proposed"),
        NavState::Updated => Some("updated"),
        NavState::New => Some("new"),
        NavState::Failed => Some("failed"),
        NavState::Problems => Some("problems"),
    };
    let value: Vec<&str> = item.badge.into_iter().chain(state).collect();
    response.widget_info(|| WidgetInfo {
        current_text_value: (!value.is_empty()).then(|| value.join(" · ")),
        ..WidgetInfo::selected(Role::Tab, enabled, item.selected, item.label)
    });
    let ease = ease(ui, &response);
    let corner = CornerRadius::same(radius::CONTROL);
    if item.selected {
        ui.painter().rect(
            rect,
            corner,
            p.raised,
            Stroke::new(1.0, p.hairline),
            StrokeKind::Inside,
        );
    } else {
        let fill = blend(
            ease,
            Color32::TRANSPARENT,
            p.raised_hover.gamma_multiply(0.7),
            p.raised_hover,
        );
        ui.painter().rect_filled(rect, corner, fill);
    }
    focus_ring(ui, &response, rect, corner);
    let text_color = match (item.selected, item.subtle) {
        (true, _) => p.text,
        (false, true) => p.text_tertiary.lerp_to_gamma(p.text_secondary, ease.hover),
        (false, false) => p.text_secondary.lerp_to_gamma(p.text, ease.hover),
    };
    let mut x = rect.left() + 10.0;
    if let Some(icon) = item.icon {
        let at = Rect::from_center_size(pos2(x + 8.0, rect.center().y), Vec2::splat(16.0));
        icons::paint(ui.painter(), at, icon, text_color);
        x += 16.0 + 8.0;
    }
    let weight = if item.selected {
        Weight::Medium
    } else {
        Weight::Regular
    };
    let mut right = rect.right() - 10.0;
    match item.state {
        NavState::Idle => {}
        NavState::Generating => {
            let at = Rect::from_center_size(pos2(right - 6.0, rect.center().y), Vec2::splat(12.0));
            paint_spinning(ui, at, p.accent);
            right -= 12.0 + 8.0;
        }
        NavState::Proposed => {
            right = state_tag(ui, rect, right, "proposed", Tone::Warning);
        }
        NavState::Failed => {
            right = state_tag(ui, rect, right, "failed", Tone::Danger);
        }
        NavState::Problems => {
            right = state_tag(ui, rect, right, "problems", Tone::Warning);
        }
        NavState::Updated => {
            ui.painter()
                .circle_filled(pos2(right - 3.5, rect.center().y), 3.5, p.secondary);
            right -= 7.0 + 8.0;
        }
        NavState::New => {
            let galley =
                ui.painter()
                    .layout_no_wrap("New".to_string(), Text::Caption.font(), p.accent);
            let at = pos2(
                right - galley.size().x,
                rect.center().y - galley.size().y / 2.0,
            );
            right = at.x - 5.0;
            ui.painter().galley(at, galley, p.accent);
            ui.painter()
                .circle_filled(pos2(right - 3.5, rect.center().y), 3.5, p.accent);
            right -= 7.0 + 8.0;
        }
    }
    let mut badge_cut = false;
    if let Some(badge) = item.badge {
        let lead = fit::natural(ui, item.label, font(14.0, weight));
        let trail = fit::natural(ui, badge, Text::MonoSmall.font());
        let (_, room) = fit::share(right - x, lead, trail, 8.0);
        let (galley, cut) = fit::line(ui, badge, Text::MonoSmall.font(), room);
        badge_cut = cut;
        let at = pos2(
            right - galley.size().x,
            rect.center().y - galley.size().y / 2.0,
        );
        right = at.x - 8.0;
        ui.painter().galley(at, galley, p.text_tertiary);
    }
    let room = (right - x).max(0.0);
    let label = WidgetText::from(item.label).into_galley(
        ui,
        Some(TextWrapMode::Truncate),
        room,
        font(14.0, weight),
    );
    // Elided, or (with no room at all) laid out whole and too wide.
    let elided = label.elided || label.size().x > room + 0.5;
    ui.painter().galley(
        pos2(x, rect.center().y - label.size().y / 2.0),
        label,
        text_color,
    );
    let response = hand(ui, response);
    match (item.badge, elided || badge_cut) {
        (Some(badge), true) if badge_cut => {
            response.on_hover_text(format!("{} · {badge}", item.label))
        }
        (_, true) => response.on_hover_text(item.label),
        (_, false) => response,
    }
}
