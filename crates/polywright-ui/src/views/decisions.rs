//! Decisions: the ledger of every question answered and every assumption
//! made, grouped as those that need the user first and then the rest,
//! newest first, each with its category, how reversible it is, who made it
//! and when, and a way to change it.

use std::cmp::Reverse;
use std::time::{Duration, SystemTime};

use eframe::egui::{self, Align, Layout, Ui, vec2};
use polywright_core::decision::{DecisionRecord, DecisionStatus};

use super::UiState;
use super::common::{self, door_badge};
use crate::icons::Icon;
use crate::model::ledger::Ledger;
use crate::theme::{Text, Tone, colors, space};
use crate::widgets::{CardOpts, card, divider, empty_state, link, section_label, skeleton, tag};

/// What the page says about itself.
pub(crate) const INTRO: &str = "Every question you answered and every assumption the Project \
    Agent made, newest first. Nothing is decided silently.";

/// What the page says before there are decisions.
pub(crate) const EMPTY: &str = "Choices you make and assumptions the Project Agent records will \
    be listed here.";

/// `then` relative to `now` in a few words: `just now`, `5 min ago`,
/// `today`, `yesterday`, `3 days ago`; or `None` past a week, when a date
/// says more.
pub(crate) fn relative(then: SystemTime, now: SystemTime) -> Option<String> {
    let age = now.duration_since(then).unwrap_or(Duration::ZERO).as_secs();
    let minutes = age / 60;
    let days = age / 86_400;
    match (minutes, days) {
        (0, _) => Some("just now".to_string()),
        (1..=59, _) => Some(format!("{minutes} min ago")),
        (_, 0) => Some("today".to_string()),
        (_, 1) => Some("yesterday".to_string()),
        (_, 2..=6) => Some(format!("{days} days ago")),
        _ => None,
    }
}

/// When a decision was recorded, as the ledger shows it: relative to `wall`
/// for the last week, then a short date such as `Oct 3`.
pub(crate) fn when(record: &DecisionRecord, wall: SystemTime) -> String {
    relative(record.at.into(), wall)
        .unwrap_or_else(|| polywright_core::clock::month_day(record.at.utc()))
}

/// What "Change" puts in the composer for a decision summed up as
/// `summary`.
pub(crate) fn change_prompt(summary: &str) -> String {
    format!("Let’s revisit “{summary}”: ")
}

/// Draw the Decisions page.
pub(crate) fn show(ui: &mut Ui, ledger: &Ledger, ui_state: &mut UiState, wall: SystemTime) {
    if ledger.records.is_empty() {
        if ledger.loading {
            for _ in 0..3 {
                skeleton(ui, vec2(ui.available_width(), 72.0));
                ui.add_space(space::S12);
            }
        } else {
            ui.add_space(space::S32);
            empty_state(ui, Icon::Book, "No decisions yet", EMPTY, None);
        }
        return;
    }
    let mut records: Vec<&DecisionRecord> = ledger.records.iter().collect();
    records.sort_by_key(|record| Reverse(record.at));
    let (pending, recent): (Vec<&DecisionRecord>, Vec<&DecisionRecord>) = records
        .into_iter()
        .partition(|record| record.status == DecisionStatus::Pending);
    egui::ScrollArea::vertical()
        .id_salt("polywright-decisions")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (label, group) in [("Needs you", pending), ("Recent", recent)] {
                if group.is_empty() {
                    continue;
                }
                section_label(ui, label);
                ui.add_space(space::S8);
                card(ui, CardOpts::default(), |ui| {
                    for (index, record) in group.into_iter().enumerate() {
                        if index > 0 {
                            ui.add_space(space::S12);
                            divider(ui);
                            ui.add_space(space::S12);
                        }
                        let shown = ui.scope(|ui| entry(ui, record, ui_state, wall));
                        if ui_state.reveal_decision.as_ref() == Some(&record.id) {
                            ui_state.reveal_decision = None;
                            shown.response.scroll_to_me(Some(Align::Center));
                        }
                    }
                });
                ui.add_space(space::S24);
            }
        });
}

fn entry(ui: &mut Ui, record: &DecisionRecord, ui_state: &mut UiState, wall: SystemTime) {
    let p = colors(ui);
    ui.horizontal_top(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            if record.status == DecisionStatus::Accepted {
                let name = format!("Change: {}", record.summary);
                let change = ui.scope(|ui| link(ui, "Change")).inner;
                if change.on_hover_text(&name).clicked() {
                    ui_state.ask_agent(Some(&change_prompt(&record.summary)));
                }
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.add(egui::Label::new(Text::BodyStrong.color(&record.summary, p.text)).wrap());
                ui.add_space(space::S2);
                let choice = format!("Choice: {}", record.choice);
                ui.add(egui::Label::new(Text::Callout.color(choice, p.text_secondary)).wrap());
            });
        });
    });
    ui.add_space(space::S8);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = space::S4;
        tag(
            ui,
            &common::category_label(record.category).to_lowercase(),
            Tone::Neutral,
        );
        door_badge(ui, record.door);
        let (status, tone) = common::decision_status(record.status);
        if record.status != DecisionStatus::Accepted {
            tag(ui, &status.to_lowercase(), tone);
        }
        ui.add_space(space::S4);
        let by = common::decided_by_label(record.decided_by);
        let line = format!("{by} · {}", when(record, wall));
        ui.label(Text::Caption.color(line, p.text_tertiary));
    });
    if !record.rationale.is_empty() {
        ui.add_space(space::S8);
        ui.add(egui::Label::new(Text::Callout.color(&record.rationale, p.text_secondary)).wrap());
    }
    if let Some(revert) = &record.revert {
        ui.add_space(space::S4);
        ui.add(
            egui::Label::new(Text::Caption.color(format!("To undo: {revert}"), p.text_tertiary))
                .wrap(),
        );
    }
}
