//! Settings: how much the Project Agent decides by itself, where the API key
//! comes from, the model, and the state of Leviath, git and `.polywright/`.

use eframe::egui::{self, RichText, Ui};
use polywright_audio::Cue;
use polywright_core::decision::{AutonomyLevel, Door};
use polywright_core::settings::CredentialSource;
use polywright_core::setup::{BackendStatus, KeyOrigin, SetupReport};
use polywright_core::{Command, Secret};

use super::common::door_badge;
use super::{Confirm, Out, UiState};
use crate::model::setup::SetupState;
use crate::settings::Settings;
use crate::theme;
use crate::widgets;

/// The autonomy levels, each with the sentence that explains it.
pub(crate) const AUTONOMY: [(AutonomyLevel, &str, &str); 3] = [
    (
        AutonomyLevel::GuideMe,
        "Guide me",
        "Asks before every decision, even ones that are easy to undo, and explains the options.",
    ),
    (
        AutonomyLevel::Balanced,
        "Balanced",
        "Asks about decisions that matter, and makes small, easily undone choices itself, \
         showing each one as an assumption you can change.",
    ),
    (
        AutonomyLevel::Autonomous,
        "Autonomous",
        "Makes every easily undone decision itself and shows each assumption. Decisions that are \
         hard to undo are always yours.",
    ),
];

/// What sharing a key with Leviath does.
pub(crate) const SHARE_NOTE: &str = "Also writes the key to Leviath's item in the OS credential \
    store. This changes your Leviath setup: Leviath uses it when its [security] \
    credential_store is \"keychain\".";

/// What the views list says while the setup report is on its way.
pub(crate) const WAITING: &str = "Waiting for the setup report...";

/// Draw the Settings view.
pub(crate) fn show(
    ui: &mut Ui,
    setup: &SetupState,
    settings: &mut Settings,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    egui::ScrollArea::vertical()
        .id_salt("polywright-settings")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.heading("Settings");
            if setup.saving {
                ui.label(RichText::new("Saving...").weak());
            }
            autonomy(ui, settings, out);
            match &setup.report {
                Some(report) => with_report(ui, report, setup, ui_state, out),
                None => {
                    ui.label(RichText::new(WAITING).weak());
                }
            }
        });
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(12.0);
    ui.label(RichText::new(title).strong());
}

/// The default autonomy level: three choices, each explained.
fn autonomy(ui: &mut Ui, settings: &mut Settings, out: &mut Out<'_>) {
    section(ui, "Default autonomy");
    let note = "How much the Project Agent decides by itself. A project can set its own.";
    ui.label(RichText::new(note).small().weak());
    let current = settings.autonomy.unwrap_or_default();
    for (level, name, explanation) in AUTONOMY {
        ui.horizontal_wrapped(|ui| {
            if widgets::selectable(ui, out.feedback, current == level, name).clicked() {
                settings.autonomy = Some(level);
                out.outbox.push(Command::SetAutonomy(level));
            }
            ui.label(RichText::new(explanation).weak());
        });
    }
}

fn with_report(
    ui: &mut Ui,
    report: &SetupReport,
    setup: &SetupState,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    credentials(ui, report, setup, ui_state, out);
    model(ui, report, ui_state, out);
    leviath(ui, &report.backend, out);
    git(ui, report.git_repo, setup.initializing_git, ui_state, out);
    project_state(ui, report.project_state, setup.initializing_state, out);
}

/// Where a key was found, in words.
pub(crate) fn origin_text(found: Option<&KeyOrigin>) -> String {
    match found {
        Some(KeyOrigin::LeviathKeychain) => "Found in Leviath's credential store item".to_string(),
        Some(KeyOrigin::PolyWrightKeychain) => {
            "Found in PolyWright's credential store item".to_string()
        }
        Some(KeyOrigin::Environment(name)) => format!("Found in the environment variable {name}"),
        None => "No key found".to_string(),
    }
}

/// The API key: where it comes from, whether one was found, and a field to
/// store one.
fn credentials(
    ui: &mut Ui,
    report: &SetupReport,
    setup: &SetupState,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    section(ui, "API key");
    let status = &report.credentials;
    let palette = theme::palette(ui.visuals());
    let color = if status.found.is_some() {
        palette.good
    } else {
        palette.warn
    };
    ui.label(RichText::new(origin_text(status.found.as_ref())).color(color));
    if !status.detail.is_empty() {
        ui.label(RichText::new(&status.detail).small().weak());
    }
    ui.horizontal_wrapped(|ui| {
        let sources = [
            (CredentialSource::Leviath, "Shared with Leviath (default)"),
            (CredentialSource::PolyWright, "Separate PolyWright key"),
        ];
        for (source, name) in sources {
            let selected = status.source == source;
            if widgets::selectable(ui, out.feedback, selected, name).clicked() && !selected {
                out.outbox.push(Command::SetCredentialSource(source));
            }
        }
    });
    if setup.saving_key {
        ui.label(RichText::new("Saving the key...").weak());
        return;
    }
    widgets::secret_input(ui, &mut ui_state.api_key, "API key", "Paste a Meta API key");
    widgets::toggle(
        ui,
        out.feedback,
        &mut ui_state.share_key,
        "Also share with Leviath",
    );
    ui.horizontal_wrapped(|ui| {
        door_badge(ui, Door::OneWay);
        ui.label(RichText::new(SHARE_NOTE).small().weak());
    });
    let ready = !ui_state.api_key.trim().is_empty();
    let save = ui
        .add_enabled_ui(ready, |ui| {
            widgets::cue_button(ui, out.feedback, "Save key", Cue::Confirm)
        })
        .inner
        .clicked();
    if save {
        let key = std::mem::take(&mut ui_state.api_key).trim().to_string();
        out.outbox.push(Command::StoreApiKey {
            key: Secret::new(key),
            share_with_leviath: ui_state.share_key,
        });
        ui_state.share_key = false;
    }
}

/// The Project Agent's model.
fn model(ui: &mut Ui, report: &SetupReport, ui_state: &mut UiState, out: &mut Out<'_>) {
    section(ui, "Model");
    // The field shows the reported model until the user edits it, and the
    // edit until the report catches up with it.
    let mut draft = ui_state
        .model_draft
        .take()
        .unwrap_or_else(|| report.model.clone());
    widgets::text_input(ui, &mut draft, "Model", "Model name");
    let name = draft.trim().to_string();
    let changed = !name.is_empty() && name != report.model;
    let save = ui
        .add_enabled_ui(changed, |ui| {
            widgets::button(ui, out.feedback, "Save model")
        })
        .inner
        .clicked();
    if save {
        out.outbox.push(Command::SetModel {
            model: name,
            allow_data_sharing: false,
        });
    }
    if draft != report.model {
        ui_state.model_draft = Some(draft);
    }
}

/// Leviath's state, in words, with its tone: ready or not, and what to do.
pub(crate) fn backend_text(backend: &BackendStatus) -> (String, Option<String>, bool) {
    match backend {
        BackendStatus::Unknown => ("Not checked yet".to_string(), None, false),
        BackendStatus::Ready { version } => (format!("Ready ({version})"), None, true),
        BackendStatus::NotInstalled { hint } => {
            ("Not installed".to_string(), Some(hint.clone()), false)
        }
        BackendStatus::NeedsAttention { problem, remedy } => {
            (problem.clone(), Some(remedy.clone()), false)
        }
    }
}

/// Leviath, which runs specialist tasks.
fn leviath(ui: &mut Ui, backend: &BackendStatus, out: &mut Out<'_>) {
    section(ui, "Leviath");
    let (status, remedy, ready) = backend_text(backend);
    let palette = theme::palette(ui.visuals());
    let color = if ready { palette.good } else { palette.warn };
    ui.label(RichText::new(status).color(color));
    if let Some(remedy) = remedy {
        ui.label(remedy);
    }
    if widgets::button(ui, out.feedback, "Check again").clicked() {
        out.outbox.push(Command::LoadSetup);
    }
}

/// Git, which task branches need, with a confirmed "Initialize git".
fn git(ui: &mut Ui, repo: bool, initializing: bool, ui_state: &mut UiState, out: &mut Out<'_>) {
    section(ui, "Git");
    if repo {
        ui.label("This folder is a git repository.");
        return;
    }
    let note = "Not a git repository. Specialists make their changes on task branches you \
        review, so they need one.";
    ui.label(note);
    if initializing {
        ui.label(RichText::new("Initializing git...").weak());
        return;
    }
    if ui_state.confirm != Some(Confirm::InitGit) {
        if widgets::button(ui, out.feedback, "Initialize git...").clicked() {
            ui_state.confirm = Some(Confirm::InitGit);
        }
        return;
    }
    ui.horizontal_wrapped(|ui| {
        door_badge(ui, Door::OneWay);
        let what = "Runs git init here and commits everything in the folder.";
        ui.label(RichText::new(what).small());
    });
    ui.horizontal(|ui| {
        if widgets::primary_button(ui, out.feedback, "Confirm", Cue::Click).clicked() {
            out.outbox.push(Command::InitGit);
            ui_state.confirm = None;
        }
        if widgets::button(ui, out.feedback, "Cancel").clicked() {
            ui_state.confirm = None;
        }
    });
}

/// Whether `.polywright/` exists, with a way to create it.
fn project_state(ui: &mut Ui, present: bool, initializing: bool, out: &mut Out<'_>) {
    section(ui, "Project state");
    if present {
        ui.label("PolyWright keeps this project's state in .polywright/.");
    } else if initializing {
        ui.label(RichText::new("Setting up .polywright/...").weak());
    } else {
        ui.label("No .polywright/ yet: conversations are kept in memory only.");
        if widgets::button(ui, out.feedback, "Keep state here").clicked() {
            out.outbox.push(Command::InitProjectState);
        }
    }
}
