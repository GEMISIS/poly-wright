//! Menus and confirmations.
//!
//! ```ignore
//! more_menu(ui, "Roadmap actions", |ui| {
//!     if menu_item(ui, None, "Rename…", false).clicked() { .. }
//!     if menu_item(ui, None, "Remove panel", true).clicked() { .. }
//! });
//! context_menu(&row, |ui| { menu_item(ui, None, "Move up", false); });
//! let confirm = Confirm { title: "Discard these changes?", body: "…", confirm: "Discard", destructive: true };
//! match confirm_popover(&discard_button, &mut ui_state.confirming, confirm) {
//!     Some(true) => { /* do it */ }
//!     Some(false) | None => {}
//! }
//! ```

use eframe::egui::{Align, Layout, PopupCloseBehavior, Response, Ui};

use super::Size;
use super::button::{Button, IconButton};
use crate::icons::Icon;
use crate::theme::{Text, colors, space};

/// A "…" button that opens a menu of `add`'s items. `name` says whose
/// actions they are, such as `Roadmap actions`.
pub fn more_menu(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) -> Response {
    let response = IconButton::new(Icon::More, name).show(ui);
    eframe::egui::Popup::menu(&response).show(|ui| {
        ui.set_min_width(200.0);
        add(ui);
    });
    response
}

/// The menu a right click on `response` opens, with `add`'s items.
pub fn context_menu(response: &Response, add: impl FnOnce(&mut Ui)) {
    response.context_menu(|ui| {
        ui.set_min_width(200.0);
        add(ui);
    });
}

/// What a [`confirm_popover`] asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Confirm<'a> {
    /// The question, such as "Discard these changes?".
    pub title: &'a str,
    /// What happens, in plain words.
    pub body: &'a str,
    /// The confirming button's label, such as "Discard".
    pub confirm: &'a str,
    /// Whether confirming destroys something, which colors it as danger.
    pub destructive: bool,
}

/// A popover under `anchor`, open while `open` is set, asking the user to
/// confirm a one-way door or a destructive step. Returns `Some(true)` the
/// frame they confirm and `Some(false)` the frame they cancel; either closes
/// it, as does a click outside or Escape.
pub fn confirm_popover(anchor: &Response, open: &mut bool, confirm: Confirm<'_>) -> Option<bool> {
    let mut answer = None;
    eframe::egui::Popup::from_response(anchor)
        .id(anchor.id.with("confirm"))
        .open_bool(open)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .width(320.0)
        .show(|ui| {
            let p = colors(ui);
            ui.add_space(space::S4);
            ui.label(Text::Headline.color(confirm.title, p.text));
            ui.add_space(space::S4);
            ui.add(
                eframe::egui::Label::new(Text::Callout.color(confirm.body, p.text_secondary))
                    .wrap(),
            );
            ui.add_space(space::S12);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let button = if confirm.destructive {
                    Button::destructive(confirm.confirm)
                } else {
                    Button::primary(confirm.confirm)
                };
                if button.size(Size::Small).show(ui).clicked() {
                    answer = Some(true);
                }
                if Button::secondary("Cancel")
                    .size(Size::Small)
                    .show(ui)
                    .clicked()
                {
                    answer = Some(false);
                }
            });
        });
    if answer.is_some() {
        *open = false;
    }
    answer
}
