//! The "New specialist" card: the agent creator's proposal, for the user to
//! accept or decline.
//!
//! ```text
//! ┌ [✦] NEW SPECIALIST                                  [changes files] ┐
//! │     Mesh checker                                                    │
//! │     Checks 3D models for holes and flipped faces.                   │
//! │     Can          Reads files · edits files … only with your approval │
//! │     Works with   Reads 3D models (.obj)                             │
//! │     Model        gpt-4o · OpenAI                                    │
//! │     ⚠ Validation found 1 issue. Read it before you accept.          │
//! │     ▸ Details                                                       │
//! │                                               [Decline] [Accept]    │
//! └─────────────────────────────────────────────────────────────────────┘
//! ```
//!
//! Accepting shows at once and holds until the specialist is saved; then,
//! as after declining, the card folds to one line.

use eframe::egui::{self, Ui};
use polywright_core::Command;

use super::{fact, folded, words};
use crate::icons::{self, Icon};
use crate::model::agents::{Proposal, ProposalState};
use crate::theme::{Text, Tone, colors, space};
use crate::views::common;
use crate::views::messages::{icon_tile, refusal, trailing};
use crate::views::task_card::{TILE, indented};
use crate::views::{Out, Page, UiState};
use crate::widgets::{Button, Size, disclosure, tag};

/// What the card's label says.
pub(crate) const LABEL: &str = "New specialist";

/// Draw the card for `proposal`.
pub(crate) fn show(ui: &mut Ui, proposal: &Proposal, ui_state: &mut UiState, out: &mut Out<'_>) {
    let name = &proposal.specialist.name;
    match proposal.state {
        ProposalState::Accepted => {
            let text = format!("Added {name} to this project’s agents.");
            if folded(ui, Icon::Check, Tone::Success, &text, Some("View agents")) {
                ui_state.page = Page::Agents;
                out.outbox.push(Command::LoadAgents);
            }
        }
        ProposalState::Declined => {
            let text = format!("Declined the {name} specialist.");
            folded(ui, Icon::Close, Tone::Neutral, &text, None);
        }
        ProposalState::Open | ProposalState::Accepting => {
            common::card(ui, &mut |ui| contents(ui, proposal, out));
        }
    }
}

/// The open card's contents.
fn contents(ui: &mut Ui, proposal: &Proposal, out: &mut Out<'_>) {
    let p = colors(ui);
    let specialist = &proposal.specialist;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::S12;
        icon_tile(ui, Icon::Sparkle, TILE, Tone::Accent);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = space::S2;
            ui.horizontal(|ui| {
                ui.label(Text::Label.color(LABEL, p.text_tertiary));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if specialist.read_only {
                        tag(ui, "read-only", Tone::Neutral);
                    } else {
                        tag(ui, "changes files", Tone::Info);
                    }
                });
            });
            ui.label(Text::Headline.color(&specialist.name, p.text));
            if !specialist.description.is_empty() {
                let about = Text::Callout.color(&specialist.description, p.text_secondary);
                ui.add(egui::Label::new(about).wrap());
            }
        });
    });
    indented(ui, &mut |ui| {
        ui.add_space(space::S8);
        ui.spacing_mut().item_spacing.y = space::S4;
        fact(ui, "Can", &words::abilities(&specialist.graph));
        if !specialist.needs.is_empty() {
            let needs: Vec<String> = specialist.needs.iter().map(words::need_phrase).collect();
            fact(ui, "Works with", &needs.join(" · "));
        }
        let model = specialist
            .route
            .as_ref()
            .map_or_else(|| "Your default model".to_string(), words::route_text);
        fact(ui, "Model", &model);
        ui.add_space(space::S4);
        if !proposal.issues.is_empty() {
            issues_line(ui, proposal.issues.len());
        }
        disclosure(ui, "Details", |ui| details(ui, proposal));
    });
    if let Some(refused) = &proposal.refusal {
        ui.add_space(space::S8);
        refusal(ui, refused);
    }
    ui.add_space(space::S12);
    let accepting = proposal.state == ProposalState::Accepting;
    trailing(ui, &mut |ui| {
        let accept = Button::primary("Accept")
            .size(Size::Small)
            .min_width(88.0)
            .loading(accepting)
            .name(format!("Accept {}", specialist.name))
            .show(ui);
        if accept.clicked() {
            out.outbox
                .push(Command::AcceptSpecialist(proposal.id.clone()));
        }
        let decline = Button::secondary("Decline")
            .size(Size::Small)
            .enabled(!accepting)
            .name(format!("Decline {}", specialist.name))
            .show(ui);
        if decline.clicked() {
            out.outbox
                .push(Command::DeclineSpecialist(proposal.id.clone()));
        }
        if accepting {
            ui.label(Text::Caption.color(SAVING, p.text_tertiary));
        }
    });
}

/// What the card says while an accepted specialist is being saved.
pub(crate) const SAVING: &str = "Saving it with the project…";

/// The warning that validation found something.
fn issues_line(ui: &mut Ui, count: usize) {
    let p = colors(ui);
    let text = match count {
        1 => "Validation found 1 issue. Read it in Details before you accept.".to_string(),
        many => format!("Validation found {many} issues. Read them in Details before you accept."),
    };
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 18.0), egui::Sense::hover());
        let mark = egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(14.0));
        icons::paint(ui.painter(), mark, Icon::Warning, p.warning);
        ui.add(egui::Label::new(Text::Callout.color(text, p.tone(Tone::Warning))).wrap());
    });
    ui.add_space(space::S4);
}

/// The technical details: the id, the tools and how each may be used, the
/// content types, and what Leviath's validation said.
fn details(ui: &mut Ui, proposal: &Proposal) {
    let p = colors(ui);
    let specialist = &proposal.specialist;
    let mut lines = vec![format!(
        "Saved as .polywright/agents/{}.toml",
        specialist.id
    )];
    let tools: Vec<String> = words::tools(&specialist.graph)
        .into_iter()
        .map(|(tool, permission)| format!("{tool} ({permission})"))
        .collect();
    if !tools.is_empty() {
        lines.push(format!("Tools: {}", tools.join(", ")));
    }
    for need in &specialist.needs {
        let why = if need.why.is_empty() {
            String::new()
        } else {
            format!(" — {}", need.why)
        };
        lines.push(format!(
            "Content: {} ({:?}){why}",
            need.mime, need.direction
        ));
    }
    if let Some(route) = &specialist.route {
        lines.push(format!("First model: {}/{}", route.provider, route.model));
    }
    for line in lines {
        ui.add(egui::Label::new(Text::Mono.color(line, p.text_secondary)).wrap());
    }
    if !proposal.issues.is_empty() {
        ui.add_space(space::S8);
        let heading = "Leviath’s check of its graph found:";
        ui.label(Text::Caption.color(heading, p.text_tertiary));
        for issue in &proposal.issues {
            let line = Text::Mono.color(format!("• {issue}"), p.tone(Tone::Warning));
            ui.add(egui::Label::new(line).wrap());
        }
    }
}
