//! The banners at the top of the conversation: consent to keep state in
//! `.polywright/`, and what setup is missing.

use eframe::egui::{self, Margin, RichText, Stroke, Ui};
use polywright_audio::Cue;
use polywright_core::Command;

use super::{Out, UiState, ViewId, common};
use crate::model::setup::{CHECKING_LEVIATH, SetupState, checking_backend, missing};
use crate::theme;
use crate::widgets;

/// What the consent banner asks.
pub(crate) const CONSENT_TEXT: &str = "Keep this project's PolyWright state in .polywright/ \
    (conversations and task records are git-ignored)";

/// What the consent banner says happens without consent.
pub(crate) const CONSENT_NOTE: &str =
    "Until you do, this conversation is kept in memory only and specialists cannot run.";

/// Draw the banners that apply.
pub(crate) fn show(ui: &mut Ui, setup: &SetupState, ui_state: &mut UiState, out: &mut Out<'_>) {
    let Some(report) = &setup.report else {
        if setup.loading {
            ui.label(RichText::new("Checking setup...").small().weak());
        }
        return;
    };
    if !report.project_state && !ui_state.consent_dismissed {
        consent(ui, setup, ui_state, out);
    }
    if checking_backend(report) {
        ui.label(RichText::new(CHECKING_LEVIATH).small().weak());
    }
    let missing = missing(report);
    if !missing.is_empty() {
        let warn = theme::palette(ui.visuals()).warn;
        banner(ui, warn, &mut |ui| {
            ui.label(RichText::new("Setup needed").strong().color(warn));
            for item in &missing {
                ui.label(format!("- {}: {}", item.what, item.detail));
            }
            if widgets::button(ui, out.feedback, "Open Settings").clicked() {
                ui_state.view = ViewId::Settings;
            }
        });
    }
}

/// Ask to keep state in `.polywright/`.
fn consent(ui: &mut Ui, setup: &SetupState, ui_state: &mut UiState, out: &mut Out<'_>) {
    let accent = theme::palette(ui.visuals()).accent;
    banner(ui, accent, &mut |ui| {
        ui.label(CONSENT_TEXT);
        ui.label(RichText::new(CONSENT_NOTE).small().weak());
        if let Some(refusal) = setup.refusal.as_ref().filter(|_| setup.state_refused) {
            common::refusal(ui, refusal);
        }
        if setup.initializing_state {
            ui.label(RichText::new("Setting up .polywright/...").weak());
            return;
        }
        ui.horizontal(|ui| {
            if widgets::primary_button(ui, out.feedback, "Keep state here", Cue::Click).clicked() {
                out.outbox.push(Command::InitProjectState);
            }
            if widgets::button(ui, out.feedback, "Not now").clicked() {
                ui_state.consent_dismissed = true;
            }
        });
    });
}

/// A full-width banner outlined in `color`.
fn banner(ui: &mut Ui, color: egui::Color32, add: &mut dyn FnMut(&mut Ui)) {
    egui::Frame::new()
        .stroke(Stroke::new(1.0, color))
        .corner_radius(theme::CORNER_RADIUS)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
    ui.add_space(6.0);
}
