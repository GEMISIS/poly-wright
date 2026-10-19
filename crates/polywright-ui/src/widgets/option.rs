//! A choice among a few explained options: each option is a row with a
//! radio mark, a title and a sentence, and the chosen one is outlined in
//! the accent.
//!
//! ```ignore
//! if option_row(ui, "Balanced", "Asks about decisions that matter…", chosen, "Your default: Balanced").clicked() { .. }
//! let risky = "Agents also run commands without asking.";
//! if warned_option_row(ui, "Autonomous", "Works on its own…", risky, chosen, "Autonomous").clicked() { .. }
//! ```

use eframe::egui::{
    self, CornerRadius, Margin, Response, Role, Sense, Stroke, StrokeKind, Ui, UiBuilder,
    WidgetInfo, pos2,
};

use super::{blend, ease, focus_ring, hand};
use crate::icons::{self, Icon};
use crate::theme::{Text, Tone, colors, radius, space};

/// One option: a radio mark, `title` and `body`, outlined in the accent
/// when `selected`. `name` is what screen readers call it. Clicking it
/// returns a clicked response; the caller decides what that changes.
pub fn option_row(ui: &mut Ui, title: &str, body: &str, selected: bool, name: &str) -> Response {
    row(ui, title, body, None, selected, name)
}

/// [`option_row`] with a line under `body` that warns of a risk the option
/// takes, beside a small warning mark, in the warning tone.
pub fn warned_option_row(
    ui: &mut Ui,
    title: &str,
    body: &str,
    warning: &str,
    selected: bool,
    name: &str,
) -> Response {
    row(ui, title, body, Some(warning), selected, name)
}

/// An option row, with its warning when it has one.
fn row(
    ui: &mut Ui,
    title: &str,
    body: &str,
    warning: Option<&str>,
    selected: bool,
    name: &str,
) -> Response {
    let p = colors(ui);
    let fill_slot = ui.painter().add(egui::Shape::Noop);
    let mark = 18.0;
    let sense = if ui.is_enabled() {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui
        .scope_builder(UiBuilder::new().sense(sense), |ui| {
            egui::Frame::NONE
                .inner_margin(Margin {
                    left: (space::S16 + mark + space::S12) as i8,
                    right: space::S16 as i8,
                    top: space::S12 as i8,
                    bottom: space::S12 as i8,
                })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = space::S2;
                    ui.label(Text::BodyStrong.color(title, p.text));
                    ui.add(egui::Label::new(Text::Callout.color(body, p.text_secondary)).wrap());
                    if let Some(warning) = warning {
                        ui.add_space(space::S4);
                        warning_line(ui, warning);
                    }
                });
        })
        .response;
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, enabled, selected, name));
    let rect = response.rect;
    let ease = ease(ui, &response);
    let corner = CornerRadius::same(radius::CARD);
    let (fill, border) = if selected {
        (p.accent_subtle, p.accent_subtle_border)
    } else {
        (
            blend(ease, p.raised, p.raised_hover, p.raised_hover),
            blend(ease, p.hairline, p.border, p.border_strong),
        )
    };
    ui.painter().set(
        fill_slot,
        egui::Shape::Rect(egui::epaint::RectShape::new(
            rect,
            corner,
            fill,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        )),
    );
    let center = pos2(
        rect.left() + space::S16 + mark / 2.0,
        rect.top() + space::S12 + 10.0,
    );
    let ring = if selected { p.accent } else { p.border_strong };
    ui.painter()
        .circle_stroke(center, mark / 2.0 - 1.0, Stroke::new(1.5, ring));
    if selected {
        ui.painter().circle_filled(center, 4.5, p.accent);
    }
    focus_ring(ui, &response, rect, corner);
    hand(ui, response)
}

/// A warning mark and `text`, wrapping beside it, in the warning tone.
fn warning_line(ui: &mut Ui, text: &str) {
    let tone = colors(ui).tone(Tone::Warning);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::S4;
        icons::show(ui, Icon::Warning, 14.0, tone);
        ui.add(egui::Label::new(Text::Callout.color(text, tone)).wrap());
    });
}
