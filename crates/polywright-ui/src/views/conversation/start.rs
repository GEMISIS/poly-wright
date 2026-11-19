//! How a project starts, in the Project Agent's chat: there is no setup
//! to get through before the workspace, so the chat says what comes first.
//!
//! | The project | The chat shows | A model runs |
//! |---|---|---|
//! | made a moment ago, nothing in it | [`welcome`]: "What are you making?" | when the user writes, or asks to plan it |
//! | a folder with files and no panels | [`found`]: what a look through it found, a panel worth adding on each row | on Add, or Look deeper |
//! | planned or set up | nothing of this | |
//!
//! Everything here is drawn from what the shell already knows: the look
//! through the folder is a scan, which no model reads. Each thing that
//! does start work starts it from the user's own click: adding a
//! suggestion opens that panel's proposal, Look deeper has the explorer
//! read the project, and Plan it with me starts the Project Creator's
//! interview in this same chat, while the rest of the window stays usable.
//! Once the user has written something and the project is still blank,
//! the offer to plan it follows the conversation ([`plan_offer`]) until it
//! is taken or declined.
//!
//! A folder PolyWright never saw has no `.polywright/` when it opens, and
//! gets none for being looked at: [`keep_state`] has it made with the
//! first thing the user sends or adds.

use std::collections::BTreeSet;

use eframe::egui::{self, Align, Layout, Ui};
use polywright_core::Command;
use polywright_core::conversation::{ConversationKind, CreatorMode};
use polywright_core::suggestion::{Found, Reading, Suggestion};
use polywright_core::worker::ProposalCommand;

use super::super::messages::icon_tile;
use super::super::{Out, UiState};
use super::composer::model_connected;
use crate::icons::Icon;
use crate::model::Model;
use crate::theme::{Text, Tone, colors, space};
use crate::widgets::{Button, CardOpts, Size, card, divider, section_label, spinner};

/// What the welcome card asks.
pub(crate) const WELCOME_TITLE: &str = "What are you making?";

/// What it says under that.
pub(crate) const WELCOME_BODY: &str = "Tell me in a sentence or two, in the box below. I’ll \
    suggest panels and agents as we go, and you can start using the project right away.";

/// What starts the interview that plans the whole project.
pub(crate) const PLAN: &str = "Plan it with me";

/// What planning it means.
pub(crate) const PLAN_NOTE: &str = "A few questions, then a full workspace: its structure, \
    agents and panels. You approve the plan before anything is made.";

/// What the offer to plan says once the conversation has begun.
pub(crate) const OFFER_TITLE: &str = "Want the whole project planned?";

/// What declines the offer.
pub(crate) const SUGGEST_AS_I_GO: &str = "Just suggest as I go";

/// What adds a suggestion.
pub(crate) const ADD: &str = "Add";

/// What sets a suggestion aside.
pub(crate) const NOT_NOW: &str = "Not now";

/// What has the project read with a model.
pub(crate) const LOOK_DEEPER: &str = "Look deeper";

/// What looking deeper does.
pub(crate) const LOOK_DEEPER_NOTE: &str =
    "Reads the project with a model, for suggestions that fit it better.";

/// What the card says while the explorer reads.
pub(crate) const READING: &str = "Reading the project…";

/// What heads the suggestions.
pub(crate) const SUGGESTIONS: &str = "Worth adding";

/// What the planning chat says before the user has written anything.
pub(crate) const PLANNING_TITLE: &str = "Let’s plan it";

/// What it asks for.
pub(crate) const PLANNING_BODY: &str = "Describe the project below: what it is, who it’s for, \
    and anything you already know. I’ll ask only what I can’t tell, then show you the plan.";

/// What the start of a project keeps between frames, and between runs.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct StartUi {
    /// The suggestions the user added or set aside, by id.
    pub(crate) settled: BTreeSet<String>,
    /// Whether the user declined the offer to plan the project.
    pub(crate) plan_declined: bool,
}

/// How the project stands at its start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing {
    /// Nothing in it, nothing planned: the chat asks what it is.
    Blank,
    /// It has files and no panels: the chat says what it found.
    Found,
    /// Past its start, or not known yet.
    Under,
}

/// How `model`'s project stands.
pub(crate) fn standing(model: &Model) -> Standing {
    let creation = &model.creation;
    let begun = !creation.steps.is_empty() || creation.finished;
    match &model.found {
        Some(_) if begun || !model.workspace.views.is_empty() => Standing::Under,
        Some(found) if found.is_empty() => Standing::Blank,
        Some(_) => Standing::Found,
        None => Standing::Under,
    }
}

/// The suggestions of `found` the user has not settled.
pub(crate) fn open<'a>(found: &'a Found, start: &StartUi) -> Vec<&'a Suggestion> {
    let unsettled = |suggestion: &&Suggestion| !start.settled.contains(&suggestion.id);
    found.suggestions.iter().filter(unsettled).collect()
}

/// Have `.polywright/` made before the first thing the user sends or adds
/// in a folder that has none: a message to the Project Agent, or a panel's
/// proposal. Looking at a folder writes nothing.
pub(crate) fn keep_state(model: &Model, outbox: &mut Vec<Command>) {
    let stateless = model
        .setup
        .report
        .as_ref()
        .is_some_and(|report| !report.project_state);
    if !stateless || model.setup.initializing_state {
        return;
    }
    let agent = model.conversation.kind == ConversationKind::ProjectAgent;
    let needs = |command: &Command| match command {
        Command::SendMessage { .. } | Command::AskAboutFile { .. } => agent,
        Command::Proposal(ProposalCommand::Start { .. }) => true,
        _ => false,
    };
    if let Some(at) = outbox.iter().position(needs)
        && !outbox.contains(&Command::InitProjectState)
    {
        outbox.insert(at, Command::InitProjectState);
    }
}

/// What the model shows once `command` is on its way: reading starts at
/// once, before the service says so.
pub(crate) fn sent(found: &mut Option<Found>, command: &Command) {
    if let (Some(found), Command::LookDeeper) = (found, command) {
        found.reading = Reading::Reading;
    }
}

/// The welcome card of a blank project, with the offer to plan it while a
/// model is connected. Returns nothing: its one action starts planning.
pub(crate) fn welcome(ui: &mut Ui, model: &Model, out: &mut Out<'_>) {
    let p = colors(ui);
    let opts = CardOpts {
        name: WELCOME_TITLE,
        ..CardOpts::default()
    };
    card(ui, opts, |ui| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = space::S12;
            icon_tile(ui, Icon::Sparkle, 28.0, Tone::Accent);
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.label(Text::Headline.color(WELCOME_TITLE, p.text));
                ui.add_space(space::S4);
                ui.add(
                    egui::Label::new(Text::Callout.color(WELCOME_BODY, p.text_secondary)).wrap(),
                );
            });
        });
        if model_connected(model) {
            ui.add_space(space::S12);
            divider(ui);
            ui.add_space(space::S12);
            plan_row(ui, out, false);
        }
    });
}

/// The offer to plan the project, after the conversation, while the
/// project is still blank and the user has not declined it.
pub(crate) fn plan_offer(ui: &mut Ui, model: &Model, ui_state: &mut UiState, out: &mut Out<'_>) {
    let offered = standing(model) == Standing::Blank
        && model.conversation.kind == ConversationKind::ProjectAgent
        && model.conversation.turn.is_none()
        && !ui_state.start.plan_declined
        && model_connected(model);
    if !offered {
        return;
    }
    ui.add_space(space::S20);
    let opts = CardOpts {
        name: OFFER_TITLE,
        ..CardOpts::default()
    };
    let p = colors(ui);
    let mut declined = false;
    card(ui, opts, |ui| {
        ui.label(Text::BodyStrong.color(OFFER_TITLE, p.text));
        ui.add_space(space::S8);
        declined = plan_row(ui, out, true);
    });
    if declined {
        ui_state.start.plan_declined = true;
    }
}

/// Plan it with me, what it means, and, when `declinable`, the way to
/// decline. Returns whether it was declined.
fn plan_row(ui: &mut Ui, out: &mut Out<'_>, declinable: bool) -> bool {
    let p = colors(ui);
    ui.add(egui::Label::new(Text::Callout.color(PLAN_NOTE, p.text_secondary)).wrap());
    ui.add_space(space::S12);
    let mut declined = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        let plan = Button::secondary(PLAN)
            .size(Size::Small)
            .trailing_icon(Icon::ArrowRight);
        if plan.show(ui).clicked() {
            out.outbox
                .push(Command::StartCreator(CreatorMode::NewProject));
        }
        if declinable {
            let decline = Button::ghost(SUGGEST_AS_I_GO).size(Size::Small);
            declined = decline.show(ui).clicked();
        }
    });
    declined
}

/// What the planning chat says before anything was written in it.
pub(crate) fn planning(ui: &mut Ui) {
    let p = colors(ui);
    let opts = CardOpts {
        name: PLANNING_TITLE,
        ..CardOpts::default()
    };
    card(ui, opts, |ui| {
        ui.label(Text::Headline.color(PLANNING_TITLE, p.text));
        ui.add_space(space::S4);
        ui.add(egui::Label::new(Text::Callout.color(PLANNING_BODY, p.text_secondary)).wrap());
    });
}

/// What a look through the project found: what it is, a few facts, a row
/// for each panel worth adding, and the way to have it read with a model.
pub(crate) fn found(ui: &mut Ui, model: &Model, ui_state: &mut UiState, out: &mut Out<'_>) {
    let Some(found) = &model.found else {
        return;
    };
    let p = colors(ui);
    let rows = open(found, &ui_state.start);
    let mut settled = None;
    let opts = CardOpts {
        name: "What PolyWright found",
        ..CardOpts::default()
    };
    card(ui, opts, |ui| {
        ui.add(egui::Label::new(Text::BodyStrong.color(&found.headline, p.text)).wrap());
        ui.add_space(space::S4);
        let facts = found.facts.join(" · ");
        ui.add(egui::Label::new(Text::Caption.color(facts, p.text_tertiary)).wrap());
        if !rows.is_empty() {
            ui.add_space(space::S12);
            section_label(ui, SUGGESTIONS);
            ui.add_space(space::S4);
        }
        settled = rows_of(ui, &rows, out);
        deeper(ui, model, found.reading, out);
    });
    ui_state.start.settled.extend(settled);
}

/// A row for each of `rows`, adding the one the user asks for. Returns the
/// id of the suggestion settled this frame, added or set aside.
fn rows_of(ui: &mut Ui, rows: &[&Suggestion], out: &mut Out<'_>) -> Option<String> {
    let mut settled = None;
    for suggestion in rows {
        ui.add_space(space::S8);
        match row(ui, suggestion) {
            Some(Did::Add) => {
                out.outbox.push(Command::Proposal(ProposalCommand::Start {
                    words: suggestion.request.clone(),
                    reworks: None,
                }));
                settled = Some(suggestion.id.clone());
            }
            Some(Did::Dismiss) => settled = Some(suggestion.id.clone()),
            None => {}
        }
    }
    settled
}

/// The panels worth adding, as a card of their own: after a conversation
/// that has begun (where the Project Agent's own suggestions arrive), and
/// on Project start while the chat is closed. Nothing once the project
/// has panels, or with no suggestion left open.
pub(crate) fn suggested(ui: &mut Ui, model: &Model, ui_state: &mut UiState, out: &mut Out<'_>) {
    let Some(found) = &model.found else {
        return;
    };
    let rows = open(found, &ui_state.start);
    if rows.is_empty() || standing(model) == Standing::Under {
        return;
    }
    ui.add_space(space::S20);
    let opts = CardOpts {
        name: SUGGESTIONS,
        ..CardOpts::default()
    };
    let mut settled = None;
    card(ui, opts, |ui| {
        section_label(ui, SUGGESTIONS);
        settled = rows_of(ui, &rows, out);
    });
    ui_state.start.settled.extend(settled);
}

/// What the user did with a suggestion's row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Did {
    /// Asked for it.
    Add,
    /// Set it aside.
    Dismiss,
}

/// One suggestion: what it is, what it shows, Add and Not now.
fn row(ui: &mut Ui, suggestion: &Suggestion) -> Option<Did> {
    let p = colors(ui);
    let mut did = None;
    // The actions first, from the right, so the title gives way to them
    // in a narrow drawer; what it shows reads whole beneath.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S4;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let dismiss = Button::ghost(NOT_NOW)
                .size(Size::Small)
                .name(format!("{NOT_NOW}: {}", suggestion.title));
            if dismiss.show(ui).clicked() {
                did = Some(Did::Dismiss);
            }
            let add = Button::secondary(ADD)
                .size(Size::Small)
                .name(format!("{ADD} {}", suggestion.title));
            if add.show(ui).clicked() {
                did = Some(Did::Add);
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let title = Text::BodyStrong.color(&suggestion.title, p.text);
                ui.add(egui::Label::new(title).truncate());
            });
        });
    });
    ui.add(egui::Label::new(Text::Callout.color(&suggestion.why, p.text_secondary)).wrap());
    did
}

/// The way to have the project read with a model, while nobody asked and
/// one is connected; that it is being read, while it is.
fn deeper(ui: &mut Ui, model: &Model, reading: Reading, out: &mut Out<'_>) {
    let p = colors(ui);
    match reading {
        Reading::NotAsked if model_connected(model) => {
            ui.add_space(space::S12);
            divider(ui);
            ui.add_space(space::S12);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                if Button::secondary(LOOK_DEEPER)
                    .size(Size::Small)
                    .show(ui)
                    .clicked()
                {
                    out.outbox.push(Command::LookDeeper);
                }
                ui.add(
                    egui::Label::new(Text::Caption.color(LOOK_DEEPER_NOTE, p.text_tertiary)).wrap(),
                );
            });
        }
        Reading::Reading => {
            ui.add_space(space::S12);
            divider(ui);
            ui.add_space(space::S12);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                spinner(ui, 14.0);
                ui.label(Text::Callout.color(READING, p.text_secondary));
            });
        }
        Reading::NotAsked | Reading::Read => {}
    }
}

#[cfg(test)]
mod tests;
