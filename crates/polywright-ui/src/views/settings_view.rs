//! Settings: how much the Project Agent decides by itself, where the API key
//! comes from, the model, and the state of Leviath, git and `.polywright/`.

use eframe::egui::{self, RichText, Ui};
use polywright_audio::Cue;
use polywright_core::decision::{AutonomyLevel, Door};
use polywright_core::settings::CredentialSource;
use polywright_core::setup::{BackendStatus, KeyOrigin, SetupReport};
use polywright_core::{Command, Secret};

use super::common::{self, door_badge, tone_color};
use super::{Confirm, Out, UiState};
use crate::activity::Tone;
use crate::model::setup::{CHECKING_LEVIATH, SetupState};
use crate::theme;
use crate::widgets;

/// The autonomy levels, each with the sentence that explains it.
pub(crate) const AUTONOMY: [(AutonomyLevel, &str); 3] = [
    (
        AutonomyLevel::GuideMe,
        "Asks before every decision, even ones that are easy to undo, and explains the options.",
    ),
    (
        AutonomyLevel::Balanced,
        "Asks about decisions that matter, and makes small, easily undone choices itself, \
         showing each one as an assumption you can change.",
    ),
    (
        AutonomyLevel::Autonomous,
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

/// The group the project's own autonomy choices are named by.
pub(crate) const PROJECT_GROUP: &str = "This project";

/// The group the user's default autonomy choices are named by.
pub(crate) const DEFAULT_GROUP: &str = "Your default";

/// The project choice that follows the user's default.
pub(crate) const USE_DEFAULT: &str = "Use my default";

/// Why the project's own level cannot be set yet.
pub(crate) const PROJECT_LEVEL_NEEDS_STATE: &str =
    "Keep state in .polywright/ to give this project its own level.";

/// What the user's default is for, while this project's own level hides it.
pub(crate) const DEFAULT_HIDDEN: &str = "Projects without their own level use your default.";

/// The suffix of a model id whose provider may train on what is sent.
pub(crate) const CONTRIBUTOR_SUFFIX: &str = "-contributor";

/// What the data-sharing confirmation says.
pub(crate) const DATA_SHARING_NOTE: &str = "Meta trains on what you send to this model.";

/// The button that confirms sharing data with a contributor model.
pub(crate) const SHARE_DATA: &str = "Use it and share my data";

/// What the Git section says about a folder that is not a repository.
pub(crate) const NOT_A_REPO: &str = "Not a git repository. Specialists make their changes on \
    task branches you review, so they need one.";

/// Draw the Settings view.
pub(crate) fn show(ui: &mut Ui, setup: &SetupState, ui_state: &mut UiState, out: &mut Out<'_>) {
    egui::ScrollArea::vertical()
        .id_salt("polywright-settings")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.heading("Settings");
            if setup.saving {
                ui.label(RichText::new("Saving...").weak());
            }
            if let Some(refusal) = &setup.refusal {
                common::refusal(ui, refusal);
            }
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

fn with_report(
    ui: &mut Ui,
    report: &SetupReport,
    setup: &SetupState,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    autonomy(ui, report, out);
    credentials(ui, report, setup, ui_state, out);
    model(ui, report, ui_state, out);
    leviath(ui, &report.backend, out);
    git(ui, report, setup.initializing_git, ui_state, out);
    project_state(ui, report.project_state, setup.initializing_state, out);
}

/// The name of `level`, as its choice shows it.
pub(crate) fn level_name(level: AutonomyLevel) -> &'static str {
    match level {
        AutonomyLevel::GuideMe => "Guide me",
        AutonomyLevel::Balanced => "Balanced",
        AutonomyLevel::Autonomous => "Autonomous",
    }
}

/// The autonomy level in effect and where it comes from, in words, such as
/// `In effect: Balanced (your default)`.
pub(crate) fn effective_text(report: &SetupReport) -> String {
    let whose = if report.autonomy_from_project {
        "this project's own level"
    } else {
        "your default"
    };
    format!("In effect: {} ({whose})", level_name(report.autonomy))
}

/// Autonomy: the level in effect and where it comes from, this project's own
/// level (or the user's default), and the user's default, each explained.
/// The worker's report is the only source of truth, so a choice shows as
/// made once the report says it is.
fn autonomy(ui: &mut Ui, report: &SetupReport, out: &mut Out<'_>) {
    section(ui, "Autonomy");
    ui.label(effective_text(report));
    let own = report.autonomy_from_project.then_some(report.autonomy);
    ui.label(RichText::new(PROJECT_GROUP).small().weak());
    ui.add_enabled_ui(report.project_state, |ui| {
        ui.horizontal_wrapped(|ui| project_levels(ui, own, out));
    });
    if !report.project_state {
        ui.label(RichText::new(PROJECT_LEVEL_NEEDS_STATE).small().weak());
    }
    let default = (!report.autonomy_from_project).then_some(report.autonomy);
    ui.label(RichText::new(DEFAULT_GROUP).small().weak());
    ui.horizontal_wrapped(|ui| {
        for (level, _) in AUTONOMY {
            let selected = default == Some(level);
            let name = level_name(level);
            let clicked =
                widgets::choice(ui, out.feedback, selected, name, DEFAULT_GROUP).clicked();
            if clicked && !selected {
                out.outbox.push(Command::SetAutonomy(level));
            }
        }
    });
    if default.is_none() {
        ui.label(RichText::new(DEFAULT_HIDDEN).small().weak());
    }
    for (level, explanation) in AUTONOMY {
        let name = level_name(level);
        ui.label(
            RichText::new(format!("{name}: {explanation}"))
                .small()
                .weak(),
        );
    }
}

/// The project's own level: the user's default, or one of the levels.
fn project_levels(ui: &mut Ui, own: Option<AutonomyLevel>, out: &mut Out<'_>) {
    let following = own.is_none();
    let clicked =
        widgets::choice(ui, out.feedback, following, USE_DEFAULT, PROJECT_GROUP).clicked();
    if clicked && !following {
        out.outbox.push(Command::SetProjectAutonomy(None));
    }
    for (level, _) in AUTONOMY {
        let selected = own == Some(level);
        let name = level_name(level);
        let clicked = widgets::choice(ui, out.feedback, selected, name, PROJECT_GROUP).clicked();
        if clicked && !selected {
            out.outbox.push(Command::SetProjectAutonomy(Some(level)));
        }
    }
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

/// Whether `model` lets its provider train on what is sent to it, which
/// takes the user's explicit consent.
pub(crate) fn shares_data(model: &str) -> bool {
    model.ends_with(CONTRIBUTOR_SUFFIX)
}

/// The Project Agent's model. Saving one that lets its provider train on
/// the user's data is a one-way door, confirmed first.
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
    if ui_state.confirm == Some(Confirm::ShareData(name.clone())) {
        confirm_sharing(ui, &name, ui_state, out);
    } else {
        let changed = !name.is_empty() && name != report.model;
        let save = ui
            .add_enabled_ui(changed, |ui| {
                widgets::button(ui, out.feedback, "Save model")
            })
            .inner
            .clicked();
        if save && shares_data(&name) {
            ui_state.confirm = Some(Confirm::ShareData(name));
        } else if save {
            out.outbox.push(Command::SetModel {
                model: name,
                allow_data_sharing: false,
            });
        }
    }
    if draft != report.model {
        ui_state.model_draft = Some(draft);
    }
}

/// The confirmation, a one-way door, before the Project Agent uses `name`, a
/// model that trains on what the user sends.
fn confirm_sharing(ui: &mut Ui, name: &str, ui_state: &mut UiState, out: &mut Out<'_>) {
    ui.horizontal_wrapped(|ui| {
        door_badge(ui, Door::OneWay);
        ui.label(RichText::new(DATA_SHARING_NOTE).small());
    });
    ui.horizontal(|ui| {
        if widgets::primary_button(ui, out.feedback, SHARE_DATA, Cue::Confirm).clicked() {
            out.outbox.push(Command::SetModel {
                model: name.to_string(),
                allow_data_sharing: true,
            });
            ui_state.confirm = None;
        }
        if widgets::button(ui, out.feedback, "Cancel").clicked() {
            ui_state.confirm = None;
        }
    });
}

/// Leviath's state, in words, with its tone and what to do: ready, still
/// being checked, or what is wrong.
pub(crate) fn backend_text(backend: &BackendStatus) -> (String, Option<String>, Tone) {
    match backend {
        BackendStatus::Unknown => (CHECKING_LEVIATH.to_string(), None, Tone::Neutral),
        BackendStatus::Ready { version } => (format!("Ready ({version})"), None, Tone::Good),
        BackendStatus::NotInstalled { hint } => {
            ("Not installed".to_string(), Some(hint.clone()), Tone::Warn)
        }
        BackendStatus::NeedsAttention { problem, remedy } => {
            (problem.clone(), Some(remedy.clone()), Tone::Warn)
        }
    }
}

/// Leviath, which runs specialist tasks.
fn leviath(ui: &mut Ui, backend: &BackendStatus, out: &mut Out<'_>) {
    section(ui, "Leviath");
    let (status, remedy, tone) = backend_text(backend);
    ui.label(RichText::new(status).color(tone_color(ui, tone)));
    if let Some(remedy) = remedy {
        ui.label(remedy);
    }
    if widgets::button(ui, out.feedback, "Check again").clicked() {
        out.outbox.push(Command::LoadSetup);
    }
}

/// Git, which task branches need, with a confirmed "Initialize git".
fn git(
    ui: &mut Ui,
    report: &SetupReport,
    initializing: bool,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    section(ui, "Git");
    if report.git_repo {
        ui.label("This folder is a git repository.");
        return;
    }
    ui.label(NOT_A_REPO);
    if let Some(note) = &report.git_note {
        ui.label(note);
    }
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
