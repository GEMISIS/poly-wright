//! A job the user asked for in the conversation, waiting for their
//! approval ([`crate::model::panels::Panels::chat_approvals`]): a card at
//! the end of the conversation holding the panel's own approval
//! ([`crate::screens::project::panels::approval_stacked`]): the same
//! words, the same three answers, with the panel its output shows on and
//! what "Always allow" keeps. The run is that panel's, which shows the
//! same approval:
//! an answer in either place closes both.

use eframe::egui::Ui;
use polywright_core::Command;
use polywright_core::worker::PanelCommand;

use super::{Out, common};
use crate::model::Model;
use crate::screens::project::panels::approval_stacked;
use crate::theme::{Text, colors, space};

/// Where a job asked for in the conversation runs, over its approval: the
/// panel `panel` (its title).
pub(crate) fn runs_on(panel: &str) -> String {
    format!("Runs on the {panel} panel, where its output shows.")
}

/// Draw a card for each job asked for in the open conversation that waits
/// for the user's approval, oldest first; an answer is sent as the
/// panel's. Another conversation shows none of them; its panel does.
pub(crate) fn cards(ui: &mut Ui, model: &Model, out: &mut Out<'_>) {
    let open = model.conversation.id.as_ref();
    for (panel, ask) in model.panels.chat_approvals(open) {
        let title = ask.panel_title.as_str();
        let answering = model
            .panels
            .answering
            .contains(&(panel.to_owned(), ask.run));
        ui.add_space(space::S12);
        let mut verdict = None;
        common::card(ui, &mut |ui| {
            let p = colors(ui);
            ui.label(Text::Caption.color(runs_on(title), p.text_tertiary));
            ui.add_space(space::S4);
            let remembers = ask.remembers(&format!("the {title} panel"));
            verdict = approval_stacked(ui, ask, answering, remembers.as_deref());
        });
        if let Some(verdict) = verdict {
            out.outbox.push(Command::Panel(PanelCommand::Approve {
                panel: panel.to_owned(),
                run: ask.run,
                verdict,
            }));
        }
    }
}
