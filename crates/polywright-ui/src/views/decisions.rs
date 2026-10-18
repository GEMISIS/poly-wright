//! Decisions: the ledger of every question answered and every assumption
//! made, those that need the user first, then the rest newest first, with
//! how reversible each one is and how to undo it.

use eframe::egui::{self, Ui, vec2};
use polywright_core::decision::{DecisionRecord, DecisionStatus};

use super::common::{self, door_badge};
use crate::icons::Icon;
use crate::model::ledger::Ledger;
use crate::theme::{Text, Tone, colors, space};
use crate::widgets::{CardOpts, card, empty_state, section_label, skeleton, tag};

/// What the page says about itself.
pub(crate) const INTRO: &str = "Every question you answered and every assumption the Project \
    Agent made, newest first. Nothing is decided silently.";

/// What the page says before there are decisions.
pub(crate) const EMPTY: &str = "Choices you make and assumptions the Project Agent records will \
    be listed here.";

/// When a decision was recorded, as the ledger shows it.
pub(crate) fn when(record: &DecisionRecord) -> String {
    record.at.format("%Y-%m-%d %H:%M UTC").to_string()
}

/// Draw the Decisions page.
pub(crate) fn show(ui: &mut Ui, ledger: &Ledger) {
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
    let (pending, recent): (Vec<&DecisionRecord>, Vec<&DecisionRecord>) = ledger
        .records
        .iter()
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
                for record in group {
                    card(ui, CardOpts::default(), |ui| entry(ui, record));
                    ui.add_space(space::S12);
                }
                ui.add_space(space::S8);
            }
        });
}

fn entry(ui: &mut Ui, record: &DecisionRecord) {
    let p = colors(ui);
    ui.add(egui::Label::new(Text::BodyStrong.color(&record.summary, p.text)).wrap());
    ui.add_space(space::S2);
    ui.label(Text::Callout.color(format!("Choice: {}", record.choice), p.text_secondary));
    ui.add_space(space::S8);
    ui.horizontal_wrapped(|ui| {
        tag(
            ui,
            &common::category_label(record.category).to_lowercase(),
            Tone::Neutral,
        );
        door_badge(ui, record.door);
        let (status, tone) = common::decision_status(record.status);
        tag(ui, &status.to_lowercase(), tone);
        ui.label(Text::Caption.color(common::decided_by_label(record.decided_by), p.text_tertiary));
        ui.label(Text::Caption.color(when(record), p.text_tertiary));
    });
    if !record.rationale.is_empty() {
        ui.add_space(space::S4);
        ui.add(egui::Label::new(Text::Callout.color(&record.rationale, p.text_secondary)).wrap());
    }
    if let Some(revert) = &record.revert {
        ui.add(
            egui::Label::new(Text::Caption.color(format!("To undo: {revert}"), p.text_tertiary))
                .wrap(),
        );
    }
}
