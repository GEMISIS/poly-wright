//! Workspace: where generated panels' files are kept, and, in a project
//! that uses git, whether each landed task is committed. Each panel is a
//! file of its own, so it diffs, is reviewed and travels with the project;
//! the user's default keeps new ones in the project, committed with it, or
//! on this Mac only. A project that chooses for itself says so. Committing
//! is off unless the user turns it on: PolyWright otherwise never touches a
//! project's repository.

use eframe::egui::{Align, Layout, Ui};
use polywright_core::Command;
use polywright_core::panel::PanelStorage;

use super::{Field, FieldStatus, ProjectCtx, WAITING, field_status, group, note, refusal, row};
use crate::theme::space;
use crate::widgets::{option_row, section_label, switch};

/// What the switch for committing landed tasks says.
pub(crate) const COMMIT_LANDED: &str = "Commit each landed task to git";

/// What the switch's row explains.
pub(crate) const COMMIT_LANDED_NOTE: &str = "PolyWright commits the files each task lands on \
    your current branch, as “PolyWright: <task>”. When it's off, PolyWright never touches your \
    repository.";

/// What the section says first.
pub(crate) const INTRO: &str = "Each panel is a file in .polywright/panels/, so it diffs, is \
    reviewed and travels with the project like the rest of your code.";

/// The choices for where new panels' files go, each with what it means.
pub(crate) const PLACES: [(PanelStorage, &str, &str); 2] = [
    (
        PanelStorage::Committed,
        "In the project",
        "Committed with it, so everyone working on the project has the same panels.",
    ),
    (
        PanelStorage::Local,
        "On this Mac only",
        "Kept in .polywright/local/, which git leaves out.",
    ),
];

/// The name of where `storage` keeps a panel, as the choices say it.
pub(crate) fn place_name(storage: PanelStorage) -> &'static str {
    match storage {
        PanelStorage::Committed => PLACES[0].1,
        PanelStorage::Local => PLACES[1].1,
    }
}

/// What the section says of a project that keeps its panels `storage`.
pub(crate) fn project_note(storage: PanelStorage) -> String {
    format!(
        "This project chooses for itself, in its project.toml: {}. Your choice applies to \
         projects that do not choose.",
        place_name(storage)
    )
}

/// Draw Workspace in a project window.
pub(crate) fn show(ui: &mut Ui, project: &mut ProjectCtx<'_, '_>, now: f64) {
    if let Some(why) = &project.setup.refusal {
        refusal(ui, why);
    }
    let Some(report) = &project.setup.report else {
        note(ui, WAITING);
        return;
    };
    let status = project.ui_state.settings.status(Field::PanelStorage, now);
    note(ui, INTRO);
    ui.add_space(space::S16);
    if let Some(storage) = places(ui, report.panel_storage, status) {
        project.out.outbox.push(Command::SetPanelStorage(storage));
        project.ui_state.settings.sent(Field::PanelStorage);
    }
    if let Some(own) = project.config.and_then(|config| config.panel_storage) {
        note(ui, &project_note(own));
    }
    if report.git_repo {
        ui.add_space(space::S20);
        let status = project.ui_state.settings.status(Field::CommitLanded, now);
        if let Some(on) = commits(ui, report.commit_landed, status) {
            project.out.outbox.push(Command::SetCommitLanded(on));
            project.ui_state.settings.sent(Field::CommitLanded);
        }
    }
}

/// The switch for committing landed tasks, `on` or not. Returns the new
/// value once the user flips it.
fn commits(ui: &mut Ui, on: bool, status: FieldStatus) -> Option<bool> {
    let mut change = None;
    group(ui, Some("Git"), |ui| {
        row(ui, COMMIT_LANDED, Some(COMMIT_LANDED_NOTE), |ui| {
            let mut flipped = on;
            switch(ui, &mut flipped, COMMIT_LANDED);
            if flipped != on {
                change = Some(flipped);
            }
            field_status(ui, status);
        });
    });
    change
}

/// "Panel files" and a row per place, `chosen` selected. Returns the place
/// the user picked, when it is a new one.
fn places(ui: &mut Ui, chosen: PanelStorage, status: FieldStatus) -> Option<PanelStorage> {
    ui.horizontal(|ui| {
        ui.add_space(space::S4);
        section_label(ui, "Panel files");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            field_status(ui, status);
        });
    });
    ui.add_space(space::S8);
    let mut picked = None;
    for (storage, name, explanation) in PLACES {
        let selected = chosen == storage;
        let full = format!("Panel files: {name}");
        if option_row(ui, name, explanation, selected, &full).clicked() && !selected {
            picked = Some(storage);
        }
        ui.add_space(space::S8);
    }
    picked
}
