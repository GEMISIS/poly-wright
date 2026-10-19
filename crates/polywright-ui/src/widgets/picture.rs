//! A choice made by picture: a card with a painted illustration over a
//! title and a line, outlined in the accent with a check when it is the
//! one chosen. First-run setup asks "Which desk feels most like yours?"
//! with a row of these.
//!
//! ```ignore
//! let picture = Picture { title: "Clean and simple", caption: "Just what I'm working on.", selected, name: "Clean and simple" };
//! if picture_choice(ui, picture, 120.0, &|painter, rect| paint(painter, rect, Scene::Focused)).clicked() { .. }
//! ```

use eframe::egui::{
    self, Align, CornerRadius, Layout, Margin, Painter, Rect, Response, Role, Sense, Stroke,
    StrokeKind, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};

use super::{blend, ease, focus_ring, hand};
use crate::icons::{self, Icon};
use crate::theme::{Text, colors, radius, space};

/// What a picture choice says, and whether it is the one chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Picture<'a> {
    /// The choice's name, under the picture.
    pub title: &'a str,
    /// A line saying what choosing it means.
    pub caption: &'a str,
    /// Whether it is the one chosen.
    pub selected: bool,
    /// What screen readers call it.
    pub name: &'a str,
}

/// A card as wide as it is given: the picture `paint` draws, `art_height`
/// points tall, over the title and caption. Clicking it returns a clicked
/// response; the caller decides what that changes.
pub fn picture_choice(
    ui: &mut Ui,
    picture: Picture<'_>,
    art_height: f32,
    paint: &dyn Fn(&Painter, Rect),
) -> Response {
    let p = colors(ui);
    let fill_slot = ui.painter().add(egui::Shape::Noop);
    let sense = if ui.is_enabled() {
        Sense::click()
    } else {
        Sense::hover()
    };
    let mut art = Rect::NOTHING;
    let response = ui
        .scope_builder(
            UiBuilder::new()
                .sense(sense)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                egui::Frame::NONE
                    .inner_margin(Margin::same(space::S8 as i8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let size = vec2(ui.available_width(), art_height);
                        art = ui.allocate_exact_size(size, Sense::hover()).0;
                        paint(ui.painter(), art);
                        ui.add_space(space::S12);
                        egui::Frame::NONE
                            .inner_margin(Margin {
                                left: space::S4 as i8,
                                right: space::S4 as i8,
                                top: 0,
                                bottom: space::S4 as i8,
                            })
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = space::S2;
                                ui.label(Text::BodyStrong.color(picture.title, p.text));
                                let caption =
                                    Text::Callout.color(picture.caption, p.text_secondary);
                                ui.add(egui::Label::new(caption).wrap());
                            });
                    });
            },
        )
        .response;
    let enabled = ui.is_enabled();
    response.widget_info(|| {
        WidgetInfo::selected(Role::RadioButton, enabled, picture.selected, picture.name)
    });
    let rect = response.rect;
    let ease = ease(ui, &response);
    let corner = CornerRadius::same(radius::CARD);
    let (fill, border, width) = if picture.selected {
        (p.accent_subtle, p.accent, 1.5)
    } else {
        (
            blend(ease, p.raised, p.raised_hover, p.raised_hover),
            blend(ease, p.hairline, p.border, p.border_strong),
            1.0,
        )
    };
    ui.painter().set(
        fill_slot,
        egui::Shape::Rect(egui::epaint::RectShape::new(
            rect,
            corner,
            fill,
            Stroke::new(width, border),
            StrokeKind::Inside,
        )),
    );
    if picture.selected {
        check_badge(ui.painter(), pos2(art.right() - 14.0, art.top() + 14.0));
    }
    focus_ring(ui, &response, rect, corner);
    hand(ui, response)
}

/// The chosen card's mark: a check in an accent disc ringed in white.
fn check_badge(painter: &Painter, center: eframe::egui::Pos2) {
    let p = crate::theme::palette_of(painter.ctx().theme());
    painter.circle_filled(center, 11.0, p.on_accent);
    painter.circle_filled(center, 9.5, p.accent);
    let mark = Rect::from_center_size(center, vec2(12.0, 12.0));
    icons::paint(painter, mark, Icon::Check, p.on_accent);
}
