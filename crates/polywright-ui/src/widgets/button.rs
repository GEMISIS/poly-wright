//! Buttons: text buttons in four variants, square icon buttons, links and
//! menu items.
//!
//! ```ignore
//! if Button::primary("Open Northstar").icon(Icon::ArrowRight).size(Size::Large).show(ui).clicked() { .. }
//! Button::secondary("Change something").show(ui);
//! Button::ghost("Skip the interview").show(ui);
//! Button::destructive("Discard").loading(discarding).show(ui);
//! icon_button(ui, Icon::Close, "Close the drawer");
//! ```

use eframe::egui::{
    Color32, CornerRadius, Galley, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, Vec2,
    WidgetInfo, WidgetText, pos2, vec2,
};
use std::sync::Arc;

use super::{Size, blend, ease, focus_ring, hand};
use crate::icons::{self, Icon};
use crate::theme::{Palette, Text, Weight, colors, font, radius};
use crate::widgets::indicator::paint_spinning;

/// A button's look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Variant {
    /// The one main action: solid accent, white SemiBold label.
    Primary,
    /// Other actions: raised fill and a border.
    Secondary,
    /// Quiet actions: no fill until hovered.
    Ghost,
    /// Actions that destroy something: danger text, a danger tint on hover.
    Destructive,
}

/// A text button. Build it with [`Button::primary`], [`Button::secondary`],
/// [`Button::ghost`] or [`Button::destructive`], adjust it, then
/// [`Button::show`] it.
#[must_use = "a button does nothing until it is shown"]
#[derive(Debug, Clone)]
pub struct Button {
    label: String,
    variant: Variant,
    size: Size,
    icon: Option<Icon>,
    trailing: bool,
    loading: bool,
    enabled: bool,
    name: Option<String>,
    value: Option<String>,
    min_width: f32,
    fill_width: bool,
    fit: bool,
}

impl Button {
    /// A button of `variant`.
    pub(crate) fn new(variant: Variant, label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            variant,
            size: Size::Regular,
            icon: None,
            trailing: false,
            loading: false,
            enabled: true,
            name: None,
            value: None,
            min_width: 0.0,
            fill_width: false,
            fit: false,
        }
    }

    /// The one main action of its group.
    pub fn primary(label: impl Into<String>) -> Self {
        Self::new(Variant::Primary, label)
    }

    /// Another action.
    pub fn secondary(label: impl Into<String>) -> Self {
        Self::new(Variant::Secondary, label)
    }

    /// A quiet action.
    pub fn ghost(label: impl Into<String>) -> Self {
        Self::new(Variant::Ghost, label)
    }

    /// An action that destroys something.
    pub fn destructive(label: impl Into<String>) -> Self {
        Self::new(Variant::Destructive, label)
    }

    /// Show `icon` before the label.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self.trailing = false;
        self
    }

    /// Show `icon` after the label, such as an arrow on "Continue".
    pub fn trailing_icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self.trailing = true;
        self
    }

    /// How big it is.
    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    /// While `loading`, show a spinner in place of the label, keep the
    /// width, and ignore clicks.
    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    /// Whether it can be pressed.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// The name screen readers and tests know it by, when the label alone
    /// is ambiguous, such as `Remove Roadmap` for a `Remove` button.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// What screen readers read after the name, such as the summary a
    /// "Project activity" button shows.
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.value = Some(value.into());
        self
    }

    /// At least this wide.
    pub fn min_width(mut self, width: f32) -> Self {
        self.min_width = width;
        self
    }

    /// As wide as the space it is in.
    pub fn fill_width(mut self) -> Self {
        self.fill_width = true;
        self
    }

    /// No wider than the space it is in: a label too long for it is cut
    /// short with an ellipsis, and shows whole on hover.
    pub fn fit(mut self) -> Self {
        self.fit = true;
        self
    }

    /// The label's font: SemiBold on a primary, Medium otherwise.
    pub(crate) fn font(&self) -> eframe::egui::FontId {
        let weight = if self.variant == Variant::Primary {
            Weight::SemiBold
        } else {
            Weight::Medium
        };
        let size = if self.size == Size::Small { 13.0 } else { 14.0 };
        font(size, weight)
    }

    /// Draw the button and return what the user did with it.
    pub fn show(self, ui: &mut Ui) -> Response {
        let icon_side = self.size.icon();
        let gap = 6.0;
        let icon_width = self.icon.map_or(0.0, |_| icon_side + gap);
        let room = match self.fit {
            true => ui.available_width() - icon_width - 2.0 * self.size.padding(),
            false => f32::INFINITY,
        };
        let galley = WidgetText::from(self.label.as_str()).into_galley(
            ui,
            Some(eframe::egui::TextWrapMode::Truncate),
            room.max(0.0),
            self.font(),
        );
        let cut = galley.elided;
        let content = galley.size().x + icon_width;
        let mut width = (content + 2.0 * self.size.padding()).max(self.min_width);
        if self.fill_width {
            width = width.max(ui.available_width());
        }
        let size = vec2(width, self.size.height());
        let enabled = self.enabled && !self.loading && ui.is_enabled();
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(size, sense);
        let name = self.name.clone().unwrap_or_else(|| self.label.clone());
        let value = self.value.clone();
        response.widget_info(|| WidgetInfo {
            current_text_value: value.clone(),
            ..WidgetInfo::labeled(Role::Button, enabled, &name)
        });
        if ui.is_rect_visible(rect) {
            let looks_enabled = self.enabled && ui.is_enabled();
            self.paint(ui, &response, rect, &galley, looks_enabled);
        }
        let response = match cut {
            true => response.on_hover_text(self.label.as_str()),
            false => response,
        };
        hand(ui, response)
    }

    fn paint(&self, ui: &Ui, response: &Response, rect: Rect, galley: &Arc<Galley>, enabled: bool) {
        let p = colors(ui);
        let ease = ease(ui, response);
        let corner = CornerRadius::same(radius::CONTROL);
        let look = look(p, self.variant, enabled);
        let fill = blend(ease, look.fill, look.hover, look.press);
        let stroke = blend(ease, look.border, look.border_hover, look.border_hover);
        ui.painter().rect(
            rect,
            corner,
            fill,
            Stroke::new(1.0, stroke),
            StrokeKind::Inside,
        );
        focus_ring(ui, response, rect, corner);
        if self.loading {
            let side = self.size.icon();
            let spin = Rect::from_center_size(rect.center(), Vec2::splat(side));
            paint_spinning(ui, spin, look.text);
            return;
        }
        let icon_side = self.size.icon();
        let gap = 6.0;
        let icon_width = self.icon.map_or(0.0, |_| icon_side + gap);
        let content = galley.size().x + icon_width;
        let mut x = rect.center().x - content / 2.0;
        let y = rect.center().y;
        let text_color = look.text;
        if let (Some(icon), false) = (self.icon, self.trailing) {
            let at = Rect::from_center_size(pos2(x + icon_side / 2.0, y), Vec2::splat(icon_side));
            icons::paint(ui.painter(), at, icon, text_color);
            x += icon_side + gap;
        }
        let text_pos = pos2(x, y - galley.size().y / 2.0);
        ui.painter().galley(text_pos, galley.clone(), text_color);
        if let (Some(icon), true) = (self.icon, self.trailing) {
            let at = Rect::from_center_size(
                pos2(x + galley.size().x + gap + icon_side / 2.0, y),
                Vec2::splat(icon_side),
            );
            icons::paint(ui.painter(), at, icon, text_color);
        }
    }
}

/// The colors of one variant, at rest, hovered and pressed.
pub(crate) struct Look {
    /// The fill at rest.
    pub(crate) fill: Color32,
    /// The fill under the pointer.
    pub(crate) hover: Color32,
    /// The fill while pressed.
    pub(crate) press: Color32,
    /// The border at rest.
    pub(crate) border: Color32,
    /// The border under the pointer.
    pub(crate) border_hover: Color32,
    /// The label.
    pub(crate) text: Color32,
}

/// The colors of `variant`, enabled or not.
pub(crate) fn look(p: &Palette, variant: Variant, enabled: bool) -> Look {
    let clear = Color32::TRANSPARENT;
    match (variant, enabled) {
        (Variant::Primary, true) => Look {
            fill: p.accent,
            hover: p.accent_hover,
            press: p.accent_pressed,
            border: clear,
            border_hover: clear,
            text: p.on_accent,
        },
        (Variant::Primary, false) => Look {
            fill: p.accent.gamma_multiply(0.35),
            hover: p.accent.gamma_multiply(0.35),
            press: p.accent.gamma_multiply(0.35),
            border: clear,
            border_hover: clear,
            text: p.on_accent.gamma_multiply(0.75),
        },
        (Variant::Secondary, true) => Look {
            fill: p.raised,
            hover: p.raised_hover,
            press: p.hairline,
            border: p.border,
            border_hover: p.border_strong,
            text: p.text,
        },
        (Variant::Ghost, true) => Look {
            fill: clear,
            hover: p.raised_hover,
            press: p.hairline,
            border: clear,
            border_hover: clear,
            text: p.text,
        },
        (Variant::Destructive, true) => Look {
            fill: clear,
            hover: p.danger_subtle,
            press: p.danger_subtle,
            border: clear,
            border_hover: clear,
            text: p.danger,
        },
        (Variant::Secondary, false) => Look {
            fill: p.raised,
            hover: p.raised,
            press: p.raised,
            border: p.hairline,
            border_hover: p.hairline,
            text: p.text_disabled,
        },
        (Variant::Ghost | Variant::Destructive, false) => Look {
            fill: clear,
            hover: clear,
            press: clear,
            border: clear,
            border_hover: clear,
            text: p.text_disabled,
        },
    }
}

/// A square button showing only an icon, ghost-styled, its `name` the
/// tooltip and what screen readers call it.
#[must_use = "a button does nothing until it is shown"]
#[derive(Debug, Clone)]
pub struct IconButton {
    icon: Icon,
    name: String,
    size: Size,
    selected: bool,
    enabled: bool,
    color: Option<Color32>,
    filled: bool,
    round: bool,
}

impl IconButton {
    /// A small icon button.
    pub fn new(icon: Icon, name: impl Into<String>) -> Self {
        Self {
            icon,
            name: name.into(),
            size: Size::Small,
            selected: false,
            enabled: true,
            color: None,
            filled: false,
            round: false,
        }
    }

    /// A round accent button with a white icon, such as the composer's
    /// Send.
    pub fn filled(mut self) -> Self {
        self.filled = true;
        self
    }

    /// How big it is.
    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    /// A circle outlined with a hairline rather than a square, such as
    /// Stop beside the composer's round Send.
    pub fn round(mut self) -> Self {
        self.round = true;
        self
    }

    /// Show it pressed in, such as a toggled tool.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Whether it can be pressed.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Paint the icon in `color` instead of the secondary text color.
    pub fn color(mut self, color: Color32) -> Self {
        self.color = Some(color);
        self
    }

    /// Draw it.
    pub fn show(self, ui: &mut Ui) -> Response {
        let side = self.size.height();
        let enabled = self.enabled && ui.is_enabled();
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), sense);
        let name = self.name.clone();
        let selected = self.selected;
        response.widget_info(|| WidgetInfo::selected(Role::Button, enabled, selected, &name));
        let p = colors(ui);
        let ease = ease(ui, &response);
        if self.filled {
            let fill = if enabled {
                blend(ease, p.accent, p.accent_hover, p.accent_pressed)
            } else {
                p.accent.gamma_multiply(0.35)
            };
            ui.painter().circle_filled(rect.center(), side / 2.0, fill);
            focus_ring(ui, &response, rect, CornerRadius::same(radius::PILL));
            let icon = Rect::from_center_size(rect.center(), Vec2::splat(self.size.icon()));
            icons::paint(ui.painter(), icon, self.icon, p.on_accent);
            return hand(ui, response).on_hover_text(self.name);
        }
        let corner = CornerRadius::same(if self.round {
            radius::PILL
        } else {
            radius::CONTROL
        });
        let rest = match (self.selected, self.round) {
            (true, _) => p.raised_hover,
            (false, true) => p.raised,
            (false, false) => Color32::TRANSPARENT,
        };
        let fill = blend(ease, rest, p.raised_hover, p.hairline);
        ui.painter().rect_filled(rect, corner, fill);
        if self.round {
            let ring = Stroke::new(1.0, p.border);
            ui.painter()
                .rect_stroke(rect, corner, ring, StrokeKind::Inside);
        }
        focus_ring(ui, &response, rect, corner);
        let emphasis = if self.selected { 1.0 } else { ease.hover };
        let color = match (enabled, self.color) {
            (false, _) => p.text_disabled,
            (true, Some(color)) => color,
            (true, None) => p.text_secondary.lerp_to_gamma(p.text, emphasis),
        };
        let icon = Rect::from_center_size(rect.center(), Vec2::splat(self.size.icon()));
        icons::paint(ui.painter(), icon, self.icon, color);
        hand(ui, response).on_hover_text(self.name)
    }
}

/// A small ghost button showing `icon`, named `name`.
pub fn icon_button(ui: &mut Ui, icon: Icon, name: &str) -> Response {
    IconButton::new(icon, name).show(ui)
}

/// Text that acts like a link, such as "View all" or "Fix": accent text,
/// underlined under the pointer.
pub fn link(ui: &mut Ui, text: &str) -> Response {
    text_link(ui, text, Text::Callout)
}

/// A [`link`] in the `style` of the text around it, such as a link inside a
/// paragraph of body text.
pub fn text_link(ui: &mut Ui, text: &str, style: Text) -> Response {
    let p = colors(ui);
    let galley = WidgetText::from(style.rich(text)).into_galley(
        ui,
        Some(eframe::egui::TextWrapMode::Extend),
        f32::INFINITY,
        style.font(),
    );
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(Role::Link, enabled, text));
    let color = if enabled {
        p.accent_text
    } else {
        p.text_disabled
    };
    let underline = response.hovered();
    ui.painter().galley(rect.min, galley, color);
    if underline {
        ui.painter()
            .hline(rect.x_range(), rect.bottom() - 1.0, Stroke::new(1.0, color));
    }
    focus_ring(ui, &response, rect, CornerRadius::same(2));
    hand(ui, response)
}

/// One action in a menu: as wide as the menu, highlighted under the
/// pointer, optionally with an icon and in the danger color.
pub fn menu_item(ui: &mut Ui, icon: Option<Icon>, text: &str, danger: bool) -> Response {
    menu_row(ui, icon, text, danger, None)
}

/// A [`menu_item`] with its keyboard shortcut at the right, such as `⌘C`,
/// in a quieter color.
pub fn menu_item_keys(ui: &mut Ui, icon: Option<Icon>, text: &str, keys: &str) -> Response {
    menu_row(ui, icon, text, false, Some(keys))
}

/// A menu item, with its shortcut when it has one.
fn menu_row(
    ui: &mut Ui,
    icon: Option<Icon>,
    text: &str,
    danger: bool,
    keys: Option<&str>,
) -> Response {
    let p = colors(ui);
    let galley = WidgetText::from(Text::Body.rich(text)).into_galley(
        ui,
        Some(eframe::egui::TextWrapMode::Extend),
        f32::INFINITY,
        Text::Body.font(),
    );
    let pad = 10.0;
    let icon_space = 16.0 + 8.0;
    let shortcut = keys.map(|keys| {
        WidgetText::from(Text::Body.rich(keys)).into_galley(
            ui,
            Some(eframe::egui::TextWrapMode::Extend),
            f32::INFINITY,
            Text::Body.font(),
        )
    });
    let keys_width = shortcut.as_ref().map_or(0.0, |keys| keys.size().x + 24.0);
    let width = (galley.size().x + 2.0 * pad + icon_space + keys_width).max(ui.available_width());
    let (rect, response) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(Role::MenuItem, enabled, text));
    let hovered = response.hovered() || response.has_focus();
    let corner = CornerRadius::same(6);
    if hovered && enabled {
        let fill = if danger {
            p.danger_subtle
        } else {
            p.raised_hover
        };
        ui.painter().rect_filled(rect, corner, fill);
    }
    let color = match (enabled, danger) {
        (false, _) => p.text_disabled,
        (true, true) => p.danger,
        (true, false) => p.text,
    };
    if let Some(icon) = icon {
        let at = Rect::from_center_size(
            pos2(rect.left() + pad + 8.0, rect.center().y),
            Vec2::splat(15.0),
        );
        icons::paint(ui.painter(), at, icon, color);
    }
    let text_x = rect.left() + pad + icon.map_or(0.0, |_| icon_space);
    ui.painter().galley(
        pos2(text_x, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    if let Some(keys) = shortcut {
        let quiet = if enabled {
            p.text_tertiary
        } else {
            p.text_disabled
        };
        let at = pos2(
            rect.right() - pad - keys.size().x,
            rect.center().y - keys.size().y / 2.0,
        );
        ui.painter().galley(at, keys, quiet);
    }
    hand(ui, response)
}
