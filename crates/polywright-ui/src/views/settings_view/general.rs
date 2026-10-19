//! General: how PolyWright looks, how much it shows, whether it chimes,
//! where new projects go, and first-run setup to run again.

use eframe::egui::Ui;
use polywright_core::launcher::{LauncherCommand, PickPurpose};

use super::{FieldStatus, SAVED_FOR, UserCtx, field_status, group, refusal, row, row_divider};
use crate::detail::{AgentView, DetailLevel};
use crate::format::truncate_middle;
use crate::theme::{Appearance, Text, colors, space};
use crate::widgets::{Button, Size, segmented, slider, switch};

/// What the sound switch says.
pub(crate) const CHIME: &str = "Play a sound when background work finishes";

/// What the projects folder's button says.
pub(crate) const CHANGE_FOLDER: &str = "Change…";

/// What the button that runs first-run setup again says.
pub(crate) const SETUP_AGAIN: &str = "Run setup again";

/// The detail levels, as General offers them.
const DETAIL: [(DetailLevel, &str); 3] = [
    (DetailLevel::Focused, "Focused"),
    (DetailLevel::Balanced, "Balanced"),
    (DetailLevel::Everything, "Everything"),
];

/// What to see while agents work, as General offers it.
const AGENTS: [(AgentView, &str); 3] = [
    (AgentView::Results, "Results"),
    (AgentView::Progress, "Progress"),
    (AgentView::Everything, "Everything"),
];

/// The longest path the projects folder row shows; the middle gives way.
const PATH_CHARS: usize = 44;

/// Draw General.
pub(crate) fn show(ui: &mut Ui, user: &mut UserCtx<'_>) {
    appearance(ui, user);
    detail(ui, user);
    sound(ui, user);
    projects_folder(ui, user);
    setup(ui, user);
}

/// How much the window shows, and what shows while agents work: the
/// answers to two of first-run setup's questions.
fn detail(ui: &mut Ui, user: &mut UserCtx<'_>) {
    let prefs = &mut *user.prefs;
    group(ui, Some("Workspace"), |ui| {
        let note = "Focused keeps the window calm; Everything shows every signal.";
        row(ui, "How much to show", Some(note), |ui| {
            let mut chosen = DETAIL
                .iter()
                .position(|(level, _)| *level == prefs.detail)
                .unwrap_or(1);
            let labels = DETAIL.map(|(_, label)| label);
            if segmented(ui, &mut chosen, &labels, "How much to show").changed() {
                prefs.detail = DETAIL[chosen].0;
            }
        });
        row_divider(ui);
        let note = "Everything opens the Project Agent’s reasoning as it thinks.";
        row(ui, "While agents work", Some(note), |ui| {
            let mut chosen = AGENTS
                .iter()
                .position(|(view, _)| *view == prefs.agents)
                .unwrap_or(1);
            let labels = AGENTS.map(|(_, label)| label);
            if segmented(ui, &mut chosen, &labels, "While agents work").changed() {
                prefs.agents = AGENTS[chosen].0;
            }
        });
    });
}

/// First-run setup, to run again.
fn setup(ui: &mut Ui, user: &mut UserCtx<'_>) {
    let again = &mut *user.setup_again;
    group(ui, Some("Setup"), |ui| {
        let note = "Answer the first-run questions again, and check your connections.";
        row(ui, SETUP_AGAIN, Some(note), |ui| {
            if Button::secondary(SETUP_AGAIN)
                .size(Size::Small)
                .show(ui)
                .clicked()
            {
                *again = true;
            }
        });
    });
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
