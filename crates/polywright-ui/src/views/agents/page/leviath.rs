//! An installed agent's place in Leviath, for every project, on its page.
//!
//! ```text
//! IN EVERY PROJECT
//! ┌ Installed in Leviath, so every project can use it…        ┐
//! │                                     [Remove from Leviath] │
//! └───────────────────────────────────────────────────────────┘
//! ```
//!
//! The card says where the agent comes from, with Remove, after a
//! confirmation, when the user saved it from PolyWright. Nothing is
//! removed otherwise.

use eframe::egui::{self, Align, Id, Layout, Ui};
use polywright_core::agent_page::AgentPageCommand;
use polywright_core::saved_agents::LeviathCopy;

use crate::theme::{Text, colors, space};
use crate::widgets::{
    Button, CardOpts, Confirm, Size, card, confirm_popover, section_label, spinner,
};

/// The section's label.
pub(crate) const SECTION: &str = "In every project";

/// What an installed agent's card says it is.
pub(crate) const INSTALLED_NOTE: &str = "Installed in Leviath, so every project can use it. You \
    can see how it works here but not change it.";

/// What an installed agent's card says when PolyWright didn't save it.
pub(crate) const NOT_OURS: &str = "It wasn’t saved from PolyWright, so remove it in Leviath.";

/// What Remove's confirmation says happens.
pub(crate) const REMOVE_NOTE: &str = "Every project stops listing it. Runs that used it keep \
    their history.";

/// What the card says while Leviath is asked.
pub(crate) const WORKING: &str = "Asking Leviath…";

/// The section for the installed agent `id`, whose copy in Leviath is
/// `copy`, while `busy` asking Leviath. Returns what was asked.
pub(crate) fn show(
    ui: &mut Ui,
    id: &str,
    copy: &LeviathCopy,
    busy: bool,
) -> Option<AgentPageCommand> {
    section_label(ui, SECTION);
    ui.add_space(space::S8);
    let mut asked = None;
    card(ui, CardOpts::default(), |ui| {
        ui.spacing_mut().item_spacing.y = space::S8;
        if busy {
            return working(ui);
        }
        asked = installed(ui, id, copy);
    });
    asked
}

/// The card while Leviath is asked.
fn working(ui: &mut Ui) {
    let p = colors(ui);
    ui.horizontal(|ui| {
        spinner(ui, 12.0);
        ui.label(Text::Callout.color(WORKING, p.text_secondary));
    });
}

/// An installed agent's card: where it comes from, and Remove for one the
/// user saved.
fn installed(ui: &mut Ui, id: &str, copy: &LeviathCopy) -> Option<AgentPageCommand> {
    let p = colors(ui);
    let note = Text::Callout.color(INSTALLED_NOTE, p.text_secondary);
    ui.add(egui::Label::new(note).wrap());
    if !copy.saved {
        ui.label(Text::Caption.color(NOT_OURS, p.text_tertiary));
        return None;
    }
    remove(ui, id, copy)
}

/// Remove, right-aligned, after a confirmation.
fn remove(ui: &mut Ui, id: &str, copy: &LeviathCopy) -> Option<AgentPageCommand> {
    let mut asked = None;
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        let button = Button::secondary("Remove from Leviath")
            .size(Size::Small)
            .name(format!("Remove {} from Leviath", copy.name))
            .show(ui);
        let title = format!("Remove “{}” from Leviath?", copy.name);
        let confirm = Confirm {
            title: &title,
            body: REMOVE_NOTE,
            confirm: "Remove",
            destructive: true,
        };
        let key = Id::unique(("polywright-leviath-remove", id));
        if confirmed(ui, key, &button, confirm) {
            asked = Some(AgentPageCommand::Uninstall {
                agent: id.to_string(),
                name: copy.name.clone(),
                digest: copy.digest.clone(),
            });
        }
    });
    asked
}

/// Whether `button` opened its confirmation, kept open under `key`, and
/// the user confirmed it.
fn confirmed(ui: &mut Ui, key: Id, button: &egui::Response, confirm: Confirm<'_>) -> bool {
    let mut open = ui.data(|data| data.get_temp::<bool>(key)).unwrap_or(false);
    if button.clicked() {
        open = true;
    }
    let yes = confirm_popover(button, &mut open, confirm) == Some(true);
    ui.data_mut(|data| data.insert_temp(key, open));
    yes
}
