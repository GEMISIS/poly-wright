//! The chat before its first message: the setup notice when something is
//! missing, the project at a glance, how it starts ([`start`]: what a new
//! project is asked, what a look through an existing one found), what the
//! Project Agent can help with, and starter prompts that send on a click.

use eframe::egui::{self, Align, Layout, Ui};

use super::super::messages::icon_tile;
use super::super::{Out, UiState, banners};
use super::composer::model_connected;
use super::send;
use super::start::{self, Standing};
use crate::icons::Icon;
use crate::model::{Model, SummaryState};
use crate::theme::{Text, Tone, colors, space};
use crate::widgets::indicator::initials;
use crate::widgets::{CardOpts, card, chip, monogram, section_label};

/// What the Project Agent can help with, each with its icon.
pub(crate) const HELP_LINES: [(Icon, &str); 3] = [
    (Icon::Search, "Answer questions about this project’s code."),
    (
        Icon::Tasks,
        "Plan changes and hand bounded work to specialists — you review every change.",
    ),
    (Icon::Panel, "Build panels for what you’re making."),
];

/// The starter prompts, sent as they read.
pub(crate) const STARTERS: [&str; 4] = [
    "Summarize this project",
    "Suggest panels for this project",
    "What should we work on next?",
    "Find something to improve",
];

/// Draw the empty chat. Planning a project says what to write; a blank
/// project is asked what it is, and nothing else yet.
pub(crate) fn show(ui: &mut Ui, model: &Model, ui_state: &mut UiState, out: &mut Out<'_>) {
    banners::show(ui, &model.setup, ui_state);
    if model.conversation.kind.is_creator() {
        return start::planning(ui);
    }
    project(ui, model);
    ui.add_space(space::S24);
    match start::standing(model) {
        Standing::Blank => return start::welcome(ui, model, out),
        Standing::Found => {
            start::found(ui, model, ui_state, out);
            ui.add_space(space::S24);
        }
        Standing::Under => {}
    }
    help(ui);
    if model_connected(model) {
        ui.add_space(space::S24);
        if let Some(text) = starters(ui) {
            send(model, ui_state, out, text.to_string());
        }
    }
}

/// The project at a glance: its monogram, name, kind and tools, and what
/// it is.
fn project(ui: &mut Ui, model: &Model) {
    let config = model.project_config.as_ref();
    let name = match (config, &model.summary) {
        (Some(config), _) => config.name.as_str(),
        (None, SummaryState::Loaded(summary)) => summary.name.as_str(),
        (None, _) => return,
    };
    let kind = config.and_then(|config| config.kind.as_deref());
    let stack = config
        .map(|config| config.tools.join(", "))
        .unwrap_or_default();
    let meta: Vec<&str> = kind
        .into_iter()
        .chain((!stack.is_empty()).then_some(stack.as_str()))
        .collect();
    let description = config.map_or("", |config| config.description.as_str());
    card(ui, CardOpts::default(), |ui| {
        let p = colors(ui);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S12;
            monogram(ui, &initials(name), name, 40.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = space::S2;
                ui.label(Text::Headline.color(name, p.text));
                let line = if meta.is_empty() {
                    "project conversation".to_string()
                } else {
                    meta.join(" · ")
                };
                ui.add(egui::Label::new(Text::Mono.color(line, p.text_tertiary)).truncate());
            });
        });
        if !description.is_empty() {
            ui.add_space(space::S12);
            let text = Text::Callout.color(description, p.text_secondary);
            ui.add(egui::Label::new(text).wrap());
        }
    });
}

/// What the Project Agent can help with, in three short lines.
fn help(ui: &mut Ui) {
    let p = colors(ui);
    section_label(ui, "What I can help with");
    ui.add_space(space::S12);
    for (icon, line) in HELP_LINES {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = space::S12;
            icon_tile(ui, icon, 24.0, Tone::Neutral);
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.add_space(2.0);
                ui.add(egui::Label::new(Text::Callout.color(line, p.text_secondary)).wrap());
            });
        });
        ui.add_space(space::S8);
    }
}

/// The starter prompts as chips. Returns the one clicked.
fn starters(ui: &mut Ui) -> Option<&'static str> {
    section_label(ui, "Try asking");
    ui.add_space(space::S12);
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(space::S8, space::S8);
        for starter in STARTERS {
            if chip(ui, starter, false, starter).clicked() {
                clicked = Some(starter);
            }
        }
    });
    clicked
}
