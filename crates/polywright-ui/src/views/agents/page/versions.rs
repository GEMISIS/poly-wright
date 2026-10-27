//! An agent's kept versions, newest first: who changed it, what changed
//! and when, with Undo for the last change and a way back to any earlier
//! version. Going back is itself a change: it is checked, and kept as a
//! version, so it can be undone too.

use std::time::SystemTime;

use eframe::egui::{Align, Layout, Ui};
use polywright_core::agent_versions::AgentVersion;

use crate::theme::{Text, Tone, colors, space};
use crate::views::history::when;
use crate::widgets::{Button, CardOpts, Size, card, section_label, tag};

/// What Versions says before anything was kept.
pub(crate) const NONE_KEPT: &str =
    "Each change you save here is kept as a version, so you can undo it.";

/// How many versions the page lists.
pub(crate) const SHOWN: usize = 8;

/// What Undo says.
pub(crate) const UNDO: &str = "Undo last change";

/// What a version's way back says, for screen readers and tests.
pub(crate) fn back_name(seq: u64) -> String {
    format!("Go back to version {seq}")
}

/// The version the last change can be undone to: the one before the
/// newest, when there is one.
pub(crate) fn undo_to(versions: &[AgentVersion]) -> Option<u64> {
    versions.get(1).map(|version| version.seq)
}

/// Draw `versions`, enabled unless a change is on its way. Returns the
/// version the user asked to go back to.
pub(crate) fn show(
    ui: &mut Ui,
    versions: &[AgentVersion],
    enabled: bool,
    wall: SystemTime,
) -> Option<u64> {
    let p = colors(ui);
    let mut back = None;
    ui.horizontal(|ui| {
        section_label(ui, "Versions");
        if let Some(seq) = undo_to(versions) {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let undo = Button::secondary(UNDO).size(Size::Small).enabled(enabled);
                if undo.show(ui).clicked() {
                    back = Some(seq);
                }
            });
        }
    });
    ui.add_space(space::S8);
    card(ui, CardOpts::default(), |ui| {
        if versions.is_empty() {
            ui.label(Text::Callout.color(NONE_KEPT, p.text_secondary));
            return;
        }
        for (at, version) in versions.iter().take(SHOWN).enumerate() {
            if at > 0 {
                ui.add_space(space::S8);
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.horizontal(|ui| {
                        let title = format!("Version {}", version.seq);
                        ui.label(Text::BodyStrong.color(title, p.text));
                        if at == 0 {
                            tag(ui, "now", Tone::Success);
                        }
                    });
                    let mut said = vec![version.by.words().to_string()];
                    if !version.summary.is_empty() {
                        said.push(version.summary.clone());
                    }
                    said.push(when(version.at, wall));
                    let line = Text::Caption.color(said.join(" · "), p.text_tertiary);
                    ui.add(eframe::egui::Label::new(line).wrap());
                });
                if at > 0 {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let go = Button::ghost("Go back")
                            .size(Size::Small)
                            .enabled(enabled)
                            .name(back_name(version.seq));
                        if go.show(ui).clicked() {
                            back = Some(version.seq);
                        }
                    });
                }
            });
        }
    });
    back
}
