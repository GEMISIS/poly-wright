//! Decisions: the ledger of every question answered and every assumption
//! made, newest first, with how reversible each one is and how to undo it.

use eframe::egui::{self, RichText, Ui};
use polywright_core::decision::DecisionRecord;

use super::common::{self, badge, door_badge, tone_color};
use crate::model::ledger::Ledger;
use crate::theme;

/// What the view says about itself.
pub(crate) const INTRO: &str = "Every question you answered and every assumption the Project \
    Agent made, newest first. Nothing is decided silently.";

/// What the view says before there are decisions.
pub(crate) const EMPTY: &str = "No decisions yet.";

/// When a decision was recorded, as the ledger shows it.
pub(crate) fn when(record: &DecisionRecord) -> String {
    record.at.format("%Y-%m-%d %H:%M UTC").to_string()
}

/// Draw the Decisions view.
pub(crate) fn show(ui: &mut Ui, ledger: &Ledger) {
    ui.heading("Decisions");
    ui.label(RichText::new(INTRO).weak());
    ui.add_space(6.0);
    if ledger.records.is_empty() {
        let text = if ledger.loading {
            "Loading the ledger..."
        } else {
            EMPTY
        };
        ui.label(RichText::new(text).weak());
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt("polywright-decisions")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for record in &ledger.records {
                common::card(ui, &mut |ui| entry(ui, record));
                ui.add_space(6.0);
            }
        });
}

fn entry(ui: &mut Ui, record: &DecisionRecord) {
    ui.set_width(ui.available_width());
    ui.horizontal_wrapped(|ui| {
        door_badge(ui, record.door);
        let weak = theme::palette(ui.visuals()).text_weak;
        badge(ui, common::category_label(record.category), weak);
        let (status, tone) = common::decision_status(record.status);
        ui.label(RichText::new(status).color(tone_color(ui, tone)));
        ui.label(RichText::new(common::decided_by_label(record.decided_by)).weak());
        ui.label(RichText::new(when(record)).small().weak());
    });
    ui.label(RichText::new(&record.summary).strong());
    ui.label(format!("Choice: {}", record.choice));
    if !record.rationale.is_empty() {
        ui.label(RichText::new(&record.rationale).weak());
    }
    if let Some(revert) = &record.revert {
        ui.label(RichText::new(format!("To undo: {revert}")).small());
    }
}
