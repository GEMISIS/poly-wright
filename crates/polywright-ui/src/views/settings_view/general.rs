//! General: how PolyWright looks, whether it chimes, and where new projects
//! go.

use eframe::egui::Ui;
use polywright_core::launcher::{LauncherCommand, PickPurpose};

use super::{FieldStatus, SAVED_FOR, UserCtx, field_status, group, refusal, row, row_divider};
use crate::format::truncate_middle;
use crate::theme::{Appearance, Text, colors, space};
use crate::widgets::{Button, Size, segmented, slider, switch};

/// What the sound switch says.
pub(crate) const CHIME: &str = "Play a sound when background work finishes";

/// What the projects folder's button says.
pub(crate) const CHANGE_FOLDER: &str = "Change…";

/// The longest path the projects folder row shows; the middle gives way.
const PATH_CHARS: usize = 44;

/// Draw General.
pub(crate) fn show(ui: &mut Ui, user: &mut UserCtx<'_>) {
    appearance(ui, user);
    sound(ui, user);
    projects_folder(ui, user);
}

/// Appearance: System, Light or Dark.
fn appearance(ui: &mut Ui, user: &mut UserCtx<'_>) {
    let prefs = &mut *user.prefs;
    let note = match prefs.appearance {
        Appearance::System => "Follows your system’s light or dark setting.",
        Appearance::Light | Appearance::Dark => "Stays this way whatever the system does.",
    };
    group(ui, None, |ui| {
        row(ui, "Appearance", Some(note), |ui| {
            let mut chosen = Appearance::ALL
                .iter()
                .position(|appearance| *appearance == prefs.appearance)
                .unwrap_or(0);
            let labels = Appearance::ALL.map(Appearance::label);
            if segmented(ui, &mut chosen, &labels, "Appearance").changed() {
                prefs.appearance = Appearance::ALL[chosen];
            }
        });
    });
}

/// Sound: the background chime, off by default, and its volume when on.
fn sound(ui: &mut Ui, user: &mut UserCtx<'_>) {
    let prefs = &mut *user.prefs;
    group(ui, Some("Sound"), |ui| {
        let note = "Only while PolyWright is in the background. Everything else is silent.";
        row(ui, CHIME, Some(note), |ui| {
            switch(ui, &mut prefs.background_chime, CHIME);
        });
        if prefs.background_chime {
            row_divider(ui);
            row(ui, "Volume", None, |ui| {
                ui.set_max_width(220.0);
                slider(ui, &mut prefs.volume, 0.0..=1.0, "Volume");
            });
        }
    });
}

/// Where new projects are created, with Change… to pick another folder.
fn projects_folder(ui: &mut Ui, user: &mut UserCtx<'_>) {
    let p = colors(ui);
    let folder = &mut *user.folder;
    if let Some(why) = &folder.refusal {
        refusal(ui, why);
    }
    let shown = folder.path.as_ref().map_or_else(
        || "Finding your projects folder…".to_string(),
        |path| truncate_middle(&path.display().to_string(), PATH_CHARS),
    );
    let status = match folder.saved_at {
        _ if folder.saving => FieldStatus::Saving,
        Some(at) if user.now - at < SAVED_FOR => FieldStatus::Saved,
        _ => FieldStatus::Idle,
    };
    let mut change = false;
    group(ui, Some("Projects"), |ui| {
        let note = "New projects are created here.";
        row(ui, "Projects folder", Some(note), |ui| {
            let busy = folder.picking || folder.saving;
            let button = Button::secondary(CHANGE_FOLDER)
                .size(Size::Small)
                .loading(busy)
                .name("Change the projects folder");
            change = button.show(ui).clicked();
            field_status(ui, status);
        });
        ui.horizontal(|ui| {
            ui.add_space(space::S16);
            let full = folder
                .path
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_default();
            ui.label(Text::Mono.color(shown, p.text_secondary))
                .on_hover_text(full);
        });
        ui.add_space(space::S12);
    });
    if change {
        folder.picking = true;
        folder.refusal = None;
        user.launcher
            .push(LauncherCommand::PickFolder(PickPurpose::ProjectsFolder));
    }
}
