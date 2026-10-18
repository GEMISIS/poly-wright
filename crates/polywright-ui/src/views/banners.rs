//! The setup notice at the top of an empty conversation: what is missing
//! before the Project Agent and its specialists can work, with the
//! technical detail behind a disclosure.
//!
//! It is one calm card, never stacked banners, and it shows only before
//! the conversation starts. Keeping state in `.polywright/` is asked by the
//! set-up flow, not here.

use eframe::egui::{self, Margin, Stroke, Ui};

use super::UiState;
use super::messages::icon_tile;
use crate::icons::Icon;
use crate::model::setup::{CHECKING_BACKEND, SetupState, checking_backend, missing};
use crate::screens::settings::SettingsSection;
use crate::theme::{Text, Tone, colors, radius, space};
use crate::widgets::{Button, Size, disclosure};

/// The notice's title.
pub(crate) const SETUP_TITLE: &str = "Finish setting up";

/// Draw the setup notice, if anything is missing.
pub(crate) fn show(ui: &mut Ui, setup: &SetupState, ui_state: &mut UiState) {
    let p = colors(ui);
    let Some(report) = &setup.report else {
        if setup.loading {
            ui.label(Text::Caption.color("Checking setup…", p.text_tertiary));
            ui.add_space(space::S8);
        }
        return;
    };
    if checking_backend(report) {
        ui.label(Text::Caption.color(CHECKING_BACKEND, p.text_tertiary));
        ui.add_space(space::S8);
    }
    let missing = missing(report);
    if missing.is_empty() {
        return;
    }
    egui::Frame::NONE
        .fill(p.raised)
        .stroke(Stroke::new(1.0, p.hairline))
        .corner_radius(radius::CARD)
        .inner_margin(Margin::same(space::S16 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S12;
                icon_tile(ui, Icon::Warning, 28.0, Tone::Warning);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(Text::BodyStrong.color(SETUP_TITLE, p.text));
                    let count = summary(missing.len());
                    ui.label(Text::Caption.color(count, p.text_tertiary));
                });
            });
            ui.add_space(space::S12);
            for item in &missing {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S8;
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(12.0, 18.0), egui::Sense::hover());
                    ui.painter()
                        .circle_stroke(rect.center(), 3.5, Stroke::new(1.5, p.warning));
                    let what = Text::Callout.color(item.what, p.text_secondary);
                    ui.add(egui::Label::new(what).wrap());
                });
                ui.add_space(space::S4);
            }
            disclosure(ui, "Details", |ui| {
                for item in &missing {
                    let detail = Text::Caption.color(&item.detail, p.text_tertiary);
                    ui.add(egui::Label::new(detail).wrap());
                }
            });
            ui.add_space(space::S8);
            let open = Button::secondary("Open Settings")
                .size(Size::Small)
                .show(ui);
            if open.clicked() {
                ui_state.open_settings = Some(SettingsSection::Setup);
            }
        });
    ui.add_space(space::S12);
}

/// How many things are left to set up, in words.
pub(crate) fn summary(missing: usize) -> String {
    match missing {
        1 => "One thing to do before everything works".to_string(),
        many => format!("{many} things to do before everything works"),
    }
}

#[cfg(test)]
mod tests {
    use super::summary;

    #[test]
    fn the_summary_counts_what_is_left() {
        assert_eq!(summary(1), "One thing to do before everything works");
        assert_eq!(summary(3), "3 things to do before everything works");
    }
}
