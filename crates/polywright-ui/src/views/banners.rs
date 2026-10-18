//! The setup notice at the top of the conversation: what is missing before
//! the Project Agent and its specialists can work, with the technical
//! detail behind a disclosure.
//!
//! The setup checklist replaces it; until then it is one calm card rather
//! than stacked banners. Keeping state in `.polywright/` is asked by the
//! set-up flow, not here.

use eframe::egui::{self, Margin, Ui};

use super::{Out, UiState};
use crate::model::setup::{CHECKING_BACKEND, SetupState, checking_backend, missing};
use crate::screens::settings::SettingsSection;
use crate::theme::{Text, colors, radius, space};
use crate::widgets::{disclosure, link};

/// The notice's title.
pub(crate) const SETUP_TITLE: &str = "Finish setting up";

/// Draw the setup notice, if anything is missing.
pub(crate) fn show(ui: &mut Ui, setup: &SetupState, ui_state: &mut UiState, _out: &mut Out<'_>) {
    let p = colors(ui);
    let Some(report) = &setup.report else {
        if setup.loading {
            ui.label(Text::Caption.color("Checking setup…", p.text_tertiary));
        }
        return;
    };
    if checking_backend(report) {
        ui.label(Text::Caption.color(CHECKING_BACKEND, p.text_tertiary));
    }
    let missing = missing(report);
    if missing.is_empty() {
        return;
    }
    egui::Frame::NONE
        .fill(p.warning_subtle)
        .corner_radius(radius::CARD)
        .inner_margin(Margin::same(space::S12 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(Text::BodyStrong.color(SETUP_TITLE, p.text));
            for item in &missing {
                ui.label(Text::Callout.color(item.what, p.text_secondary));
            }
            disclosure(ui, "Details", |ui| {
                for item in &missing {
                    ui.add(
                        egui::Label::new(Text::Caption.color(&item.detail, p.text_tertiary)).wrap(),
                    );
                }
            });
            if link(ui, "Open Settings").clicked() {
                ui_state.open_settings = Some(SettingsSection::Setup);
            }
        });
    ui.add_space(space::S8);
}
