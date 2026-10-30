//! The Inbox: agents' outputs whose place needs a judgment, waiting for
//! the user. Each says what it changes and where it would go, with Accept
//! (apply it there), Change target (point it at another item, then accept
//! it) and Reject (drop it). An output with a specific target never waits
//! here: it lands on its own, and History shows it.

use eframe::egui::Ui;
use polywright_core::Command;
use polywright_core::inbox::InboxEntry;
use polywright_core::timeline::summary;

use super::{Out, UiState};
use crate::icons::Icon;
use crate::theme::{Text, colors, space};
use crate::widgets::{Button, CardOpts, Size, card, empty_state, skeleton, text_field};

/// What the Inbox says about itself.
pub(crate) const INTRO: &str = "Agents' work waiting for you to say where it goes.";

/// What the Inbox says with nothing waiting.
pub(crate) const EMPTY: &str = "When an agent makes something whose place needs your say, it \
    waits here. Work with a clear place lands on its own; History shows it.";

/// The button that applies an entry where it suggests.
pub(crate) const ACCEPT: &str = "Accept";

/// The button that points an entry at the item typed.
pub(crate) const RETARGET: &str = "Change target";

/// The button that drops an entry.
pub(crate) const REJECT: &str = "Reject";

/// Draw the Inbox: `entries` once read.
pub(crate) fn show(
    ui: &mut Ui,
    entries: Option<&[InboxEntry]>,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let Some(entries) = entries else {
        skeleton(
            ui,
            eframe::egui::vec2(ui.available_width().min(420.0), 64.0),
        );
        return;
    };
    if entries.is_empty() {
        ui.add_space(space::S32);
        empty_state(ui, Icon::Bell, "Nothing is waiting", EMPTY, None);
        return;
    }
    for entry in entries {
        row(ui, entry, ui_state, out);
        ui.add_space(space::S8);
    }
}

/// One entry: what it changes, from which run, where it goes, and its
/// actions.
fn row(ui: &mut Ui, entry: &InboxEntry, ui_state: &mut UiState, out: &mut Out<'_>) {
    let said = summary(&entry.proposal.mutation, 1);
    card(ui, CardOpts::default(), |ui| {
        let p = colors(ui);
        ui.label(Text::BodyStrong.color(&said, p.text));
        let from = format!("From run {}", entry.run);
        ui.label(Text::Caption.color(from, p.text_tertiary));
        if !entry.diff.is_empty() {
            ui.label(Text::Mono.color(&entry.diff, p.text_secondary));
        }
        let target = match &entry.target {
            Some(target) => format!("Goes to {target}"),
            None => "No place suggested yet".to_owned(),
        };
        ui.label(Text::Caption.color(target, p.text_secondary));
        ui.add_space(space::S8);
        let typed = ui_state.inbox_targets.entry(entry.id.clone()).or_default();
        let name = |label: &str| format!("{label} {}", entry.id);
        // Accept and Reject together; the other place, with its field, on
        // a line of its own (the field takes what is left of it).
        ui.horizontal_wrapped(|ui| {
            if Button::primary(ACCEPT)
                .size(Size::Small)
                .name(name(ACCEPT))
                .show(ui)
                .clicked()
            {
                out.outbox.push(Command::InboxAccept(entry.id.clone()));
            }
            if Button::ghost(REJECT)
                .size(Size::Small)
                .name(name(REJECT))
                .show(ui)
                .clicked()
            {
                out.outbox.push(Command::InboxReject(entry.id.clone()));
            }
        });
        ui.add_space(space::S8);
        ui.horizontal(|ui| {
            let ready = !typed.trim().is_empty();
            if Button::secondary(RETARGET)
                .size(Size::Small)
                .enabled(ready)
                .name(name(RETARGET))
                .show(ui)
                .clicked()
            {
                out.outbox.push(Command::InboxRetarget {
                    id: entry.id.clone(),
                    target: typed.trim().to_owned(),
                });
            }
            text_field(ui, typed, &name("Target"), "Another item, as kind/id");
        });
    });
}

#[cfg(test)]
mod tests;
