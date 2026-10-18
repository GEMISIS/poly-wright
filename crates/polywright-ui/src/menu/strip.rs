//! The menu strip above the toolbar, where menus live in the window
//! (Windows and Linux): the same menus a native menu bar shows, minus the
//! items only the platform can handle.

use eframe::egui::{self, Margin, Ui};

use super::{Menu, MenuAction, MenuItem};
use crate::theme::{colors, control, space};
use crate::widgets::{MenuEntry, menu_bar, menu_entry, menu_title, submenu};

/// Draw the strip across the top of the window, showing `menus`, and return
/// the command chosen this frame, if any.
pub(crate) fn show(ui: &mut Ui, menus: &[Menu]) -> Option<MenuAction> {
    let p = colors(ui);
    let mut chosen = None;
    let frame = egui::Frame::NONE
        .fill(p.toolbar)
        .inner_margin(Margin::symmetric(space::S8 as i8, 0));
    egui::Panel::top("polywright-menu-strip")
        .frame(frame)
        .exact_size(control::SMALL)
        .show(ui, |ui| {
            menu_bar(ui, |ui| {
                for menu in menus {
                    menu_title(ui, &menu.label, |ui| items(ui, &menu.items, &mut chosen));
                }
            });
        });
    chosen
}

/// `shortcut` in words, such as `Ctrl+Shift+N` or `Ctrl+,`.
fn keys(ui: &Ui, shortcut: &eframe::egui::KeyboardShortcut) -> String {
    ui.ctx().format_shortcut(shortcut).replace("Comma", ",")
}

/// A menu's entries, top to bottom.
fn items(ui: &mut Ui, entries: &[MenuItem], chosen: &mut Option<MenuAction>) {
    for item in entries {
        match item {
            MenuItem::Action {
                label,
                action,
                shortcut,
                enabled,
                checked,
            } => {
                let keys = shortcut.map(|shortcut| keys(ui, &shortcut));
                let entry = MenuEntry {
                    label,
                    shortcut: keys.as_deref(),
                    checked: *checked,
                    enabled: *enabled,
                };
                if menu_entry(ui, entry).clicked() {
                    *chosen = Some(action.clone());
                }
            }
            MenuItem::Submenu(menu) => {
                submenu(ui, &menu.label, true, |ui| items(ui, &menu.items, chosen));
            }
            MenuItem::Separator => {
                ui.separator();
            }
            MenuItem::Standard(_) => {}
        }
    }
}
