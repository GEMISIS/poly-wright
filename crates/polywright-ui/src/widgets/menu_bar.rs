//! An in-window menu bar, for the platforms whose menus live in the window
//! (Windows and Linux): titles along a strip, each opening a menu of
//! commands with their shortcuts, check marks and submenus.
//!
//! ```ignore
//! menu_bar(ui, |ui| {
//!     menu_title(ui, "File", |ui| {
//!         let entry = MenuEntry { label: "New Project…", shortcut: Some("Ctrl+N"), ..MenuEntry::default() };
//!         if menu_entry(ui, entry).clicked() { .. }
//!         submenu(ui, "Open Recent", true, |ui| { .. });
//!     });
//! });
//! ```

use eframe::egui::containers::menu::{MenuBar, MenuButton, SubMenu};
use eframe::egui::{
    self, CornerRadius, Rect, Response, Sense, Ui, Vec2, WidgetInfo, WidgetText, pos2, vec2,
};

use crate::icons::{self, Icon};
use crate::theme::{Text, colors, control};
use crate::widgets::{ease, hand};
use eframe::egui::accesskit::Role;

/// One command in a menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuEntry<'a> {
    /// What it says.
    pub label: &'a str,
    /// Its shortcut, in words, shown on the right.
    pub shortcut: Option<&'a str>,
    /// Whether it shows a check mark, or `None` when it never does.
    pub checked: Option<bool>,
    /// Whether it can be chosen.
    pub enabled: bool,
}

impl Default for MenuEntry<'_> {
    fn default() -> Self {
        Self {
            label: "",
            shortcut: None,
            checked: None,
            enabled: true,
        }
    }
}

/// The height of a menu's row.
const ROW: f32 = 28.0;

/// The space on a row's left kept for check marks, so labels line up.
const GUTTER: f32 = 22.0;

/// The strip itself: the titles side by side, filling the width.
pub fn menu_bar(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let add: Box<dyn FnOnce(&mut Ui) + '_> = Box::new(add);
    MenuBar::new().ui(ui, add);
}

/// A menu's title in the strip, opening its menu of `add`'s entries. While
/// one menu is open, moving to another title opens that one instead.
pub fn menu_title(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) -> Response {
    let add: Box<dyn FnOnce(&mut Ui) + '_> = Box::new(add);
    let p = colors(ui);
    let text = egui::RichText::new(label)
        .font(Text::Callout.font())
        .color(p.text);
    let button = egui::Button::new(text)
        .min_size(vec2(0.0, control::SMALL - 6.0))
        .corner_radius(CornerRadius::same(6));
    let (response, _) = MenuButton::from_button(button).ui(ui, |ui| {
        ui.set_min_width(240.0);
        add(ui);
    });
    hand(ui, response)
}

/// One command in a menu: the label, a check mark when it is checked, and
/// its shortcut on the right; highlighted under the pointer.
pub fn menu_entry(ui: &mut Ui, entry: MenuEntry<'_>) -> Response {
    ui.add_enabled_ui(entry.enabled, |ui| row(ui, entry, false))
        .inner
}

/// A submenu in a menu, opening `add`'s entries beside it when hovered or
/// clicked.
pub fn submenu(ui: &mut Ui, label: &str, enabled: bool, add: impl FnOnce(&mut Ui)) -> Response {
    let add: Box<dyn FnOnce(&mut Ui) + '_> = Box::new(add);
    let entry = MenuEntry {
        label,
        enabled,
        ..MenuEntry::default()
    };
    let response = ui.add_enabled_ui(enabled, |ui| row(ui, entry, true)).inner;
    SubMenu::new().show(ui, &response, |ui| {
        ui.set_min_width(220.0);
        add(ui);
    });
    response
}

/// Draw one row of a menu.
fn row(ui: &mut Ui, entry: MenuEntry<'_>, opens_submenu: bool) -> Response {
    let p = colors(ui);
    let label = galley(ui, entry.label, Text::Body);
    let shortcut = entry.shortcut.map(|keys| galley(ui, keys, Text::Callout));
    let pad = 8.0;
    let trailing = shortcut.as_ref().map_or(0.0, |g| g.size().x + 24.0) + 16.0;
    let width = GUTTER + label.size().x + trailing + pad;
    // At least as wide as its words; as wide as the menu in a menu.
    let (rect, response) = ui.allocate_at_least(vec2(width, ROW), Sense::click());
    let enabled = ui.is_enabled();
    let checked = entry.checked == Some(true);
    response.widget_info(|| match entry.checked {
        Some(checked) => {
            WidgetInfo::selected(Role::MenuItemCheckBox, enabled, checked, entry.label)
        }
        None => WidgetInfo::labeled(Role::MenuItem, enabled, entry.label),
    });
    let highlight = enabled && (response.hovered() || response.has_focus());
    let ease = ease(ui, &response);
    if highlight {
        let fill = p.raised_hover.gamma_multiply(ease.hover.max(0.6));
        ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    }
    let color = if enabled { p.text } else { p.text_disabled };
    let painter = ui.painter();
    if checked {
        let mark =
            Rect::from_center_size(pos2(rect.left() + 12.0, rect.center().y), Vec2::splat(13.0));
        icons::paint(painter, mark, Icon::Check, color);
    }
    painter.galley(
        pos2(rect.left() + GUTTER, rect.center().y - label.size().y / 2.0),
        label,
        color,
    );
    if let Some(keys) = shortcut {
        let at = pos2(
            rect.right() - pad - keys.size().x,
            rect.center().y - keys.size().y / 2.0,
        );
        let tone = if enabled {
            p.text_tertiary
        } else {
            p.text_disabled
        };
        painter.galley(at, keys, tone);
    }
    if opens_submenu {
        let chevron = Rect::from_center_size(
            pos2(rect.right() - pad - 6.0, rect.center().y),
            Vec2::splat(12.0),
        );
        icons::paint(painter, chevron, Icon::ChevronRight, p.text_tertiary);
    }
    hand(ui, response)
}

/// `text` laid out on one line in `style`.
fn galley(ui: &Ui, text: &str, style: Text) -> std::sync::Arc<egui::Galley> {
    WidgetText::from(style.rich(text)).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        style.font(),
    )
}
