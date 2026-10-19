//! A split button: one action, and at its side a chevron that opens a menu
//! of the related ones, such as "Allow once" with "Allow for the rest of
//! this step" behind it.
//!
//! ```ignore
//! let split = SplitButton::primary("Allow once", "More ways to allow")
//!     .items(&["Allow for the rest of this step", "Allow for the rest of this task"])
//!     .show(ui);
//! if split.main.clicked() { .. }
//! if let Some(index) = split.chosen { .. }
//! ```
//!
//! Without items it is a plain [`Button`]. The two halves share one shape,
//! split by a hairline; each lights up on its own under the pointer, and
//! each has its own name for screen readers and tests.

use eframe::egui::{
    self, Color32, CornerRadius, Popup, PopupCloseBehavior, Rect, RectAlign, Response, Role, Sense,
    Stroke, StrokeKind, Ui, Vec2, WidgetInfo, WidgetText, pos2, vec2,
};

use super::button::{Button, Variant};
use super::{Size, blend, ease, focus_ring, hand, menu_item};
use crate::icons::{self, Icon};
use crate::theme::{colors, radius};
use crate::widgets::indicator::paint_spinning;

/// How wide the menu is.
const MENU_WIDTH: f32 = 240.0;

/// How wide the chevron half is, by size.
fn chevron_width(size: Size) -> f32 {
    if size == Size::Small { 24.0 } else { 28.0 }
}

/// A button with a menu of related actions at its side.
#[must_use = "a button does nothing until it is shown"]
#[derive(Debug, Clone)]
pub struct SplitButton<'a> {
    label: String,
    menu: String,
    variant: Variant,
    size: Size,
    items: &'a [&'a str],
    loading: bool,
    enabled: bool,
}

/// What the user did with a [`SplitButton`].
#[derive(Debug)]
pub struct SplitOutput {
    /// The main half (the whole button, without items).
    pub main: Response,
    /// The chevron half, when it has one; menus and popovers can hang
    /// from it.
    pub chevron: Option<Response>,
    /// The menu item chosen this frame, by its place.
    pub chosen: Option<usize>,
}

impl<'a> SplitButton<'a> {
    fn new(variant: Variant, label: impl Into<String>, menu: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            menu: menu.into(),
            variant,
            size: Size::Regular,
            items: &[],
            loading: false,
            enabled: true,
        }
    }

    /// The main action of its group. `menu` names the chevron, such as
    /// "More ways to allow".
    pub fn primary(label: impl Into<String>, menu: impl Into<String>) -> Self {
        Self::new(Variant::Primary, label, menu)
    }

    /// Another action.
    pub fn secondary(label: impl Into<String>, menu: impl Into<String>) -> Self {
        Self::new(Variant::Secondary, label, menu)
    }

    /// The menu's items, in order.
    pub fn items(mut self, items: &'a [&'a str]) -> Self {
        self.items = items;
        self
    }

    /// How big it is.
    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    /// While `loading`, show a spinner in place of the label and ignore
    /// clicks on either half.
    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    /// Whether it can be pressed.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Draw it, and its menu while open.
    pub fn show(self, ui: &mut Ui) -> SplitOutput {
        if self.items.is_empty() {
            let main = Button::new(self.variant, self.label)
                .size(self.size)
                .loading(self.loading)
                .enabled(self.enabled)
                .show(ui);
            return SplitOutput {
                main,
                chevron: None,
                chosen: None,
            };
        }
        let label_font = Button::new(self.variant, "").size(self.size).font();
        let galley = WidgetText::from(self.label.as_str()).into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            label_font,
        );
        let main_width = galley.size().x + 2.0 * self.size.padding();
        let side = chevron_width(self.size);
        let height = self.size.height();
        let (rect, _) = ui.allocate_exact_size(vec2(main_width + side, height), Sense::hover());
        let main_rect = Rect::from_min_size(rect.min, vec2(main_width, height));
        let side_rect = Rect::from_min_max(pos2(main_rect.right(), rect.top()), rect.max);
        let enabled = self.enabled && !self.loading && ui.is_enabled();
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let id = ui.next_auto_id().with(&self.label);
        let main = ui.interact(main_rect, id.with("main"), sense);
        let chevron = ui.interact(side_rect, id.with("menu"), sense);
        let label = self.label.clone();
        main.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &label));
        let menu = self.menu.clone();
        chevron.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &menu));
        if ui.is_rect_visible(rect) {
            let looks_enabled = self.enabled && ui.is_enabled();
            self.paint(ui, &main, &chevron, &galley, looks_enabled);
        }
        let main = hand(ui, main);
        let chevron = hand(ui, chevron);
        let mut chosen = None;
        Popup::menu(&chevron)
            .align(RectAlign::BOTTOM_END)
            .close_behavior(PopupCloseBehavior::CloseOnClick)
            .width(MENU_WIDTH)
            .show(|ui| {
                for (index, item) in self.items.iter().enumerate() {
                    if menu_item(ui, None, item, false).clicked() {
                        chosen = Some(index);
                    }
                }
            });
        SplitOutput {
            main,
            chevron: Some(chevron),
            chosen,
        }
    }

    /// Paint both halves, the hairline between them, and their contents.
    fn paint(
        &self,
        ui: &Ui,
        main: &Response,
        chevron: &Response,
        galley: &std::sync::Arc<egui::Galley>,
        enabled: bool,
    ) {
        let p = colors(ui);
        let look = super::button::look(p, self.variant, enabled);
        let r = radius::CONTROL;
        let halves = [
            (
                main,
                CornerRadius {
                    nw: r,
                    sw: r,
                    ne: 0,
                    se: 0,
                },
            ),
            (
                chevron,
                CornerRadius {
                    nw: 0,
                    sw: 0,
                    ne: r,
                    se: r,
                },
            ),
        ];
        for (half, corner) in halves {
            let ease = ease(ui, half);
            let fill = blend(ease, look.fill, look.hover, look.press);
            let stroke = blend(ease, look.border, look.border_hover, look.border_hover);
            ui.painter().rect(
                half.rect,
                corner,
                fill,
                Stroke::new(1.0, stroke),
                StrokeKind::Inside,
            );
            focus_ring(ui, half, half.rect, corner);
        }
        let split = chevron.rect.left();
        let seam = if self.variant == Variant::Primary {
            look.text.gamma_multiply(0.35)
        } else {
            look.border
        };
        ui.painter().vline(
            split,
            chevron.rect.y_range().shrink(6.0),
            Stroke::new(1.0, seam),
        );
        let icon_side = self.size.icon() - 2.0;
        let at = Rect::from_center_size(chevron.rect.center(), Vec2::splat(icon_side));
        icons::paint(ui.painter(), at, Icon::ChevronDown, look.text);
        if self.loading {
            let spin = Rect::from_center_size(main.rect.center(), Vec2::splat(self.size.icon()));
            paint_spinning(ui, spin, look.text);
            return;
        }
        let text_pos = main.rect.center() - galley.size() / 2.0;
        ui.painter().galley(text_pos, galley.clone(), look.text);
    }
}

/// A small, quiet link to something risky, such as "Allow everything from
/// now on": tertiary text at rest, the warning tone and an underline under
/// the pointer.
pub fn warning_link(ui: &mut Ui, text: &str) -> Response {
    let p = colors(ui);
    let style = crate::theme::Text::Caption;
    let galley = WidgetText::from(style.rich(text)).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        style.font(),
    );
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(Role::Link, enabled, text));
    // Quiet at rest; its warning shows under the pointer.
    let color: Color32 = match (enabled, response.hovered()) {
        (false, _) => p.text_disabled,
        (true, false) => p.text_tertiary,
        (true, true) => p.tone(crate::theme::Tone::Warning),
    };
    ui.painter().galley(rect.min, galley, color);
    if response.hovered() {
        ui.painter()
            .hline(rect.x_range(), rect.bottom() - 1.0, Stroke::new(1.0, color));
    }
    focus_ring(ui, &response, rect, CornerRadius::same(2));
    hand(ui, response)
}
