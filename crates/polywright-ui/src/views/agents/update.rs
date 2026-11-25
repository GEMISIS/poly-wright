//! Bringing an agent saved with a whole graph of its own to the new kind
//! of agent, a hookup of a block PolyWright ships
//! ([`polywright_core::specialist::AgentUpdate`]).
//!
//! An agent saved in the old format no longer runs. Nothing changes until
//! the user clicks. The Agents page shows one card for every agent
//! PolyWright can convert by itself ([`all`]); an agent's own page says it
//! can't run until it is updated and what it can become, or that it was
//! updated and can go back ([`note`]). One that can't be converted by
//! itself is offered Recreate, which asks the Project Agent, in the
//! composer, to set it up again from what it is for.

use eframe::egui::{self, Align, Layout, Ui};
use polywright_core::specialist::{AgentSummary, AgentUpdate};

use super::super::messages::icon_tile;
use crate::icons::Icon;
use crate::theme::{Text, Tone, colors, space};
use crate::widgets::{Button, CardOpts, Size, card, spinner};

/// What the Agents page's card says about updating, under its title.
pub(crate) const ALL_NOTE: &str = "They were saved in the old format, so they can't run until \
    they're updated. PolyWright turns each into a hookup of a block it ships, from what the \
    agent makes and reads, with what it is for as its instructions. Each one's old file is kept, \
    so you can undo it on its page. An agent that makes nothing becomes one that works on the \
    whole project, reading it or changing its files.";

/// What an old agent's card says where its status would be.
pub(crate) const CANT_RUN: &str = "Can't run until it's updated: saved in the old format";

/// What an agent's page says once it was updated.
pub(crate) const UPDATED: &str = "This agent was updated to the new kind of agent, a hookup of a \
    block. Its old file is kept, so you can go back.";

/// What was asked of an agent's note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Asked {
    /// Convert it.
    Update,
    /// Put its old file back.
    Undo,
    /// Ask the Project Agent to set it up again, in these words.
    Recreate(String),
}

/// The Agents page's card title for `n` agents that can be updated.
pub(crate) fn all_title(n: usize) -> String {
    match n {
        1 => "1 agent needs updating to run".to_owned(),
        n => format!("{n} agents need updating to run"),
    }
}

/// Whether `agent` was saved in the old format, so it doesn't run until
/// it is updated or recreated.
pub(crate) fn is_old(agent: &AgentSummary) -> bool {
    matches!(
        agent.update,
        Some(AgentUpdate::Convert { .. } | AgentUpdate::Recreate { .. })
    )
}

/// What the composer is given to recreate `agent`.
pub(crate) fn recreate_ask(agent: &AgentSummary) -> String {
    format!(
        "Set the {} agent ({}) up again as the new kind of agent, one agent for each piece it \
         makes, from what it is for: {}",
        agent.name,
        agent.id,
        agent.description.trim()
    )
}

/// The card's frame: an icon, a title, a note, and on the right `act`.
fn framed(ui: &mut Ui, title: &str, note: &str, act: impl FnOnce(&mut Ui)) {
    card(ui, CardOpts::default(), |ui| {
        let p = colors(ui);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = space::S12;
            icon_tile(ui, Icon::Sparkle, 32.0, Tone::Info);
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                act(ui);
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = space::S2;
                    ui.add(egui::Label::new(Text::BodyStrong.color(title, p.text)).wrap());
                    ui.add(egui::Label::new(Text::Callout.color(note, p.text_secondary)).wrap());
                });
            });
        });
    });
}

/// "Updating…" while the worker converts or puts back.
fn busy(ui: &mut Ui) {
    let p = colors(ui);
    spinner(ui, 12.0);
    ui.label(Text::Caption.color("Updating…", p.text_tertiary));
}

/// The Agents page's card for every agent in `made` PolyWright can convert
/// by itself, when there is one; `updating` while the worker is at it.
/// Returns the ids to update when its button was clicked.
pub(crate) fn all(ui: &mut Ui, made: &[&AgentSummary], updating: bool) -> Option<Vec<String>> {
    let convertible: Vec<String> = made
        .iter()
        .filter(|agent| matches!(agent.update, Some(AgentUpdate::Convert { .. })))
        .map(|agent| agent.id.clone())
        .collect();
    if convertible.is_empty() {
        return None;
    }
    let mut clicked = false;
    let label = match convertible.len() {
        1 => "Update it".to_owned(),
        n => format!("Update all {n}"),
    };
    framed(ui, &all_title(convertible.len()), ALL_NOTE, |ui| {
        if updating {
            return busy(ui);
        }
        clicked = Button::primary(label).size(Size::Small).show(ui).clicked();
    });
    ui.add_space(space::S12);
    clicked.then_some(convertible)
}

/// What an agent's page says of `update`: a title and a note.
fn said(update: &AgentUpdate) -> (String, String) {
    match update {
        AgentUpdate::Convert { block, makes } => (
            "This agent can't run until it's updated".to_owned(),
            format!(
                "It was saved in the old format, which no longer runs. Updating it makes it a \
                 hookup of {block} that makes {makes}, with what it is for as its instructions. \
                 Its old file is kept, so you can go back here."
            ),
        ),
        AgentUpdate::Recreate { why } => (
            "This agent can't run until it's recreated".to_owned(),
            format!(
                "It was saved in the old format, which no longer runs, and PolyWright can't \
                 update it by itself, because {why}. Recreate asks the Project Agent to set it up \
                 again as the new kind of agent from what it is for; this one stays until you \
                 remove it."
            ),
        ),
        AgentUpdate::Undo => ("Updated".to_owned(), UPDATED.to_owned()),
    }
}

/// An agent's own note about `agent`'s update, when it has one;
/// `updating` while the worker is at it. Returns what was asked.
pub(crate) fn note(ui: &mut Ui, agent: &AgentSummary, updating: bool) -> Option<Asked> {
    let update = agent.update.as_ref()?;
    let (title, text) = said(update);
    let mut asked = None;
    framed(ui, &title, &text, |ui| {
        if updating {
            return busy(ui);
        }
        let (label, then) = match update {
            AgentUpdate::Convert { .. } => ("Update it", Asked::Update),
            AgentUpdate::Recreate { .. } => ("Recreate", Asked::Recreate(recreate_ask(agent))),
            AgentUpdate::Undo => ("Go back", Asked::Undo),
        };
        let button = Button::secondary(label)
            .size(Size::Small)
            .name(format!("{label}: {}", agent.name));
        if button.show(ui).clicked() {
            asked = Some(then);
        }
    });
    ui.add_space(space::S16);
    asked
}
