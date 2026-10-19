//! This project: its own configuration, saved with its code (name,
//! description, kind, tools, and its own autonomy level or the user's
//! default), with Save.

use eframe::egui::{self, Ui};
use polywright_core::Command;
use polywright_core::decision::AutonomyLevel;

use super::autonomy::{AUTONOMY, layer_hint, level_name};
use super::{Field, ProjectCtx, field_status, group, note, refusal, row, row_divider, wide_row};
use crate::theme::{Text, Tone, colors, space};
use crate::views::ConfigDraft;
use crate::widgets::{Button, segmented, tag, text_area, text_field};

/// What This project says before the project is set up.
pub(crate) const NO_CONFIG: &str =
    "Set up this project to give it its own name, description and tools.";

/// What the project's own level choice calls following the user's default.
pub(crate) const FOLLOW_DEFAULT: &str = "My default";

/// The project's level choices, in order: the user's default, then each
/// level.
const LEVELS: [Option<AutonomyLevel>; 4] = [
    None,
    Some(AUTONOMY[0].0),
    Some(AUTONOMY[1].0),
    Some(AUTONOMY[2].0),
];

/// Draw This project.
pub(crate) fn show(ui: &mut Ui, project: &mut ProjectCtx<'_, '_>, now: f64) {
    let p = colors(ui);
    let Some(config) = project.config else {
        note(ui, NO_CONFIG);
        return;
    };
    if let Some(why) = &project.setup.refusal {
        refusal(ui, why);
    }
    let status = project.ui_state.settings.status(Field::ProjectConfig, now);
    let saving = project.setup.saving;
    let ui_state = &mut *project.ui_state;
    // A configuration that changed under the draft (saved, or edited
    // elsewhere) starts a fresh draft.
    if ui_state
        .config_draft
        .as_ref()
        .is_some_and(|draft| draft.base != *config)
    {
        ui_state.config_draft = None;
    }
    let draft = ui_state
        .config_draft
        .get_or_insert_with(|| ConfigDraft::of(config));
    group(ui, None, |ui| {
        wide_row(ui, "Name", |ui| {
            text_field(ui, &mut draft.name, "Project name", "Northstar");
        });
        row_divider(ui);
        wide_row(ui, "Description", |ui| {
            text_area(
                ui,
                &mut draft.description,
                "Project description",
                "What it is, in a sentence or two",
                2,
                6,
            );
        });
        row_divider(ui);
        wide_row(ui, "Kind", |ui| {
            text_field(
                ui,
                &mut draft.kind,
                "Project kind",
                "a weekly video channel",
            );
        });
        row_divider(ui);
        wide_row(ui, "Tools", |ui| tools(ui, draft));
    });
    let report = project.setup.report.as_ref();
    let default = report.map(|report| report.default_autonomy);
    group(ui, Some("Autonomy"), |ui| {
        let hint = layer_hint(draft.autonomy, default);
        row(ui, "Level", Some(&hint), |ui| {
            let mut chosen = LEVELS
                .iter()
                .position(|level| *level == draft.autonomy)
                .unwrap_or(0);
            let labels = LEVELS.map(|level| level.map_or(FOLLOW_DEFAULT, level_name));
            if segmented(ui, &mut chosen, &labels, "This project's autonomy").changed() {
                draft.autonomy = LEVELS[chosen];
            }
        });
    });
    let changed = draft.manifest() != *config;
    let valid = !draft.name.trim().is_empty();
    let mut save = false;
    ui.horizontal(|ui| {
        save = Button::primary("Save")
            .loading(saving)
            .enabled(changed && valid)
            .show(ui)
            .clicked();
        field_status(ui, status);
        let words = if changed {
            "Saved with the project’s code, so it travels with it."
        } else {
            "Saved with the project"
        };
        ui.label(Text::Caption.color(words, p.text_tertiary));
    });
    let manifest = draft.manifest();
    if save {
        project
            .out
            .outbox
            .push(Command::SaveProjectConfig(manifest));
        project.ui_state.settings.sent(Field::ProjectConfig);
    }
}

/// The tools field, with each part shown as a tag under it.
fn tools(ui: &mut Ui, draft: &mut ConfigDraft) {
    let p = colors(ui);
    text_field(
        ui,
        &mut draft.tools,
        "Project tools",
        "DaVinci Resolve, YouTube Studio",
    );
    let parts = draft.manifest().tools;
    if parts.is_empty() {
        ui.label(Text::Caption.color("Separate with commas.", p.text_tertiary));
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(space::S4, space::S4);
        for part in &parts {
            tag(ui, part, Tone::Secondary);
        }
    });
}
