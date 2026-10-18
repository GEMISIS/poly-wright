//! The Settings dialog's sections: how PolyWright looks and sounds, how much
//! the Project Agent decides by itself, the model and its key, what the
//! project needs, and the advanced corner with the debug window. The
//! dialog's frame is [`crate::screens::settings`].

use eframe::egui::{self, Ui};
use polywright_core::decision::{AutonomyLevel, Door};
use polywright_core::settings::CredentialSource;
use polywright_core::setup::{BackendStatus, KeyOrigin, SetupReport};
use polywright_core::{Command, Secret};

use super::common::{self, door_badge, tone_color};
use super::{ConfigDraft, Confirm, Out, UiState};
use crate::model::setup::{CHECKING_BACKEND, SetupState};
use crate::prefs::Prefs;
use crate::screens::settings::SettingsSection;
use crate::theme::{Appearance, Text, Tone, colors, space};
use crate::widgets::{
    Button, Size, checkbox, chip, disclosure, divider, secret_field, segmented, slider, text_area,
    text_field, toggle,
};
use polywright_core::manifest::ProjectManifest;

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

/// What sharing a key with the task runner does, for the Details.
pub(crate) const SHARE_NOTE: &str = "Also writes the key to Leviath's item in the OS credential \
    store. This changes your Leviath setup: Leviath uses it when its [security] \
    credential_store is \"keychain\".";

/// What Settings says while the setup report is on its way.
pub(crate) const WAITING: &str = "Waiting for the setup report…";

/// The group the project's own autonomy choices are named by.
pub(crate) const PROJECT_GROUP: &str = "This project";

/// The group the user's default autonomy choices are named by.
pub(crate) const DEFAULT_GROUP: &str = "Your default";

/// The project choice that follows the user's default.
pub(crate) const USE_DEFAULT: &str = "Use my default";

/// Why the project's own level cannot be set yet.
pub(crate) const PROJECT_LEVEL_NEEDS_STATE: &str = "Set up this project to give it its own level.";

/// What the user's default is for, while this project's own level hides it.
pub(crate) const DEFAULT_HIDDEN: &str = "Projects without their own level use your default.";

/// The suffix of a model id whose provider may train on what is sent.
pub(crate) const CONTRIBUTOR_SUFFIX: &str = "-contributor";

/// What the data-sharing confirmation says.
pub(crate) const DATA_SHARING_NOTE: &str = "Meta trains on what you send to this model.";

/// The button that confirms sharing data with a contributor model.
pub(crate) const SHARE_DATA: &str = "Use it and share my data";

/// What Version control says about a folder that is not a repository.
pub(crate) const NOT_A_REPO: &str = "This folder isn't a git repository yet; tasks use git to \
    keep every change reversible.";

/// What the sound switch says.
pub(crate) const CHIME: &str = "Play a sound when background work finishes";

/// What the debug window's switch says.
pub(crate) const SHOW_DEBUG: &str = "Show the debug window";

/// Draw a section that is the user's own, offered with or without a
/// project: General or Advanced. `setup` adds the task runner's details to
/// Advanced.
pub(crate) fn user_section(
    ui: &mut Ui,
    section: SettingsSection,
    setup: Option<&SetupState>,
    prefs: &mut Prefs,
) {
    if section == SettingsSection::Advanced {
        advanced(ui, setup, prefs);
    } else {
        general(ui, prefs);
    }
}

/// What a project window's Settings sections read.
pub(crate) struct SettingsState<'a> {
    /// What the project needs, and the settings commands in flight.
    pub(crate) setup: &'a SetupState,
    /// The project's own configuration, once read; `None` when it has none.
    pub(crate) config: Option<&'a ProjectManifest>,
}

/// Draw `section` in a project window.
pub(crate) fn project_section(
    ui: &mut Ui,
    section: SettingsSection,
    state: &SettingsState<'_>,
    ui_state: &mut UiState,
    prefs: &mut Prefs,
    out: &mut Out<'_>,
) {
    let p = colors(ui);
    let setup = state.setup;
    if matches!(
        section,
        SettingsSection::General | SettingsSection::Advanced
    ) {
        user_section(ui, section, Some(setup), prefs);
        return;
    }
    if section == SettingsSection::Project {
        project_config(ui, state, ui_state, out);
        return;
    }
    if setup.saving {
        ui.label(Text::Caption.color("Saving…", p.text_tertiary));
    }
    if let Some(refusal) = &setup.refusal {
        common::refusal(ui, refusal);
    }
    let Some(report) = &setup.report else {
        ui.label(Text::Callout.color(WAITING, p.text_secondary));
        return;
    };
    match section {
        SettingsSection::Model => {
            credentials(ui, report, setup, ui_state, out);
            gap(ui);
            model(ui, report, ui_state, out);
        }
        SettingsSection::Decisions => autonomy(ui, report, out),
        _ => {
            task_runner(ui, &report.backend, out);
            gap(ui);
            git(ui, report, setup.initializing_git, ui_state, out);
            gap(ui);
            project_state(ui, report.project_state, setup.initializing_state, out);
        }
    }
}

/// What This project says before the project is set up.
pub(crate) const NO_CONFIG: &str =
    "Set up this project to give it its own name, description and stack.";

/// This project's own configuration, saved with its code: name,
/// description, kind and stack, with Save.
fn project_config(
    ui: &mut Ui,
    state: &SettingsState<'_>,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let p = colors(ui);
    let Some(config) = state.config else {
        ui.add(egui::Label::new(Text::Callout.color(NO_CONFIG, p.text_secondary)).wrap());
        return;
    };
    // A configuration that changed under the draft (saved, or edited
    // elsewhere) starts a fresh draft.
    let stale = ui_state
        .config_draft
        .as_ref()
        .is_some_and(|draft| draft.base != *config);
    if stale {
        ui_state.config_draft = None;
    }
    let draft = ui_state
        .config_draft
        .get_or_insert_with(|| ConfigDraft::of(config));
    row_label(ui, "Name");
    text_field(ui, &mut draft.name, "Project name", "Northstar");
    ui.add_space(space::S12);
    row_label(ui, "Description");
    text_area(
        ui,
        &mut draft.description,
        "Project description",
        "What it is, in a sentence or two",
        2,
        6,
    );
    ui.add_space(space::S12);
    row_label(ui, "Kind");
    text_field(ui, &mut draft.kind, "Project kind", "web app");
    ui.add_space(space::S12);
    row_label(ui, "Stack");
    text_field(ui, &mut draft.stack, "Project stack", "Tauri, TypeScript");
    ui.label(Text::Caption.color("Separate with commas.", p.text_tertiary));
    ui.add_space(space::S12);
    let changed = draft.manifest() != *config;
    let valid = !draft.name.trim().is_empty();
    if let Some(refusal) = &state.setup.refusal {
        common::refusal(ui, refusal);
    }
    ui.horizontal(|ui| {
        let save = Button::primary("Save")
            .size(Size::Small)
            .loading(state.setup.saving)
            .enabled(changed && valid);
        if save.show(ui).clicked() {
            out.outbox
                .push(Command::SaveProjectConfig(draft.manifest()));
        }
        let note = if changed {
            "Saved with the project’s code, so it travels with it."
        } else {
            "Saved with the project"
        };
        ui.label(Text::Caption.color(note, p.text_tertiary));
    });
}

/// A hairline between groups of a section.
fn gap(ui: &mut Ui) {
    ui.add_space(space::S16);
    divider(ui);
    ui.add_space(space::S16);
}

/// A row's label in the secondary color.
fn row_label(ui: &mut Ui, text: &str) {
    ui.label(Text::Callout.color(text, colors(ui).text_secondary));
}

/// Appearance and sound.
fn general(ui: &mut Ui, prefs: &mut Prefs) {
    row_label(ui, "Appearance");
    let mut chosen = Appearance::ALL
        .iter()
        .position(|appearance| *appearance == prefs.appearance)
        .unwrap_or(0);
    let labels = Appearance::ALL.map(Appearance::label);
    if segmented(ui, &mut chosen, &labels, "Appearance").changed() {
        prefs.appearance = Appearance::ALL[chosen];
    }
    ui.add_space(space::S12);
    toggle(ui, &mut prefs.background_chime, CHIME);
    if prefs.background_chime {
        ui.horizontal(|ui| {
            row_label(ui, "Volume");
            slider(ui, &mut prefs.volume, 0.0..=1.0, "Volume");
        });
    }
    ui.label(Text::Caption.color(
        "Only when PolyWright is in the background. Everything else is silent.",
        colors(ui).text_tertiary,
    ));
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
    let p = colors(ui);
    ui.label(Text::BodyStrong.color(effective_text(report), p.text));
    ui.add_space(space::S8);
    let own = report.autonomy_from_project.then_some(report.autonomy);
    row_label(ui, PROJECT_GROUP);
    ui.add_enabled_ui(report.project_state, |ui| {
        ui.horizontal_wrapped(|ui| project_levels(ui, own, out));
    });
    if !report.project_state {
        ui.label(Text::Caption.color(PROJECT_LEVEL_NEEDS_STATE, p.text_tertiary));
    }
    ui.add_space(space::S8);
    let default = (!report.autonomy_from_project).then_some(report.autonomy);
    row_label(ui, DEFAULT_GROUP);
    ui.horizontal_wrapped(|ui| {
        for (level, _) in AUTONOMY {
            let selected = default == Some(level);
            let name = level_name(level);
            let full = format!("{DEFAULT_GROUP}: {name}");
            if chip(ui, name, selected, &full).clicked() && !selected {
                out.outbox.push(Command::SetAutonomy(level));
            }
        }
    });
    if default.is_none() {
        ui.label(Text::Caption.color(DEFAULT_HIDDEN, p.text_tertiary));
    }
    ui.add_space(space::S8);
    for (level, explanation) in AUTONOMY {
        let name = level_name(level);
        ui.add(
            egui::Label::new(
                Text::Caption.color(format!("{name}: {explanation}"), p.text_tertiary),
            )
            .wrap(),
        );
    }
}

/// The project's own level: the user's default, or one of the levels.
fn project_levels(ui: &mut Ui, own: Option<AutonomyLevel>, out: &mut Out<'_>) {
    let following = own.is_none();
    let name = format!("{PROJECT_GROUP}: {USE_DEFAULT}");
    if chip(ui, USE_DEFAULT, following, &name).clicked() && !following {
        out.outbox.push(Command::SetProjectAutonomy(None));
    }
    for (level, _) in AUTONOMY {
        let selected = own == Some(level);
        let label = level_name(level);
        let name = format!("{PROJECT_GROUP}: {label}");
        if chip(ui, label, selected, &name).clicked() && !selected {
            out.outbox.push(Command::SetProjectAutonomy(Some(level)));
        }
    }
}

/// Where a key was found, in words, for the Details.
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

/// The API key: whether one is connected, where it comes from, and a field
/// to store one.
fn credentials(
    ui: &mut Ui,
    report: &SetupReport,
    setup: &SetupState,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let p = colors(ui);
    let status = &report.credentials;
    let (word, tone) = if status.found.is_some() {
        ("Connected", Tone::Success)
    } else {
        ("Not connected", Tone::Warning)
    };
    ui.horizontal(|ui| {
        row_label(ui, "API key");
        ui.label(Text::BodyStrong.color(word, tone_color(ui, tone)));
    });
    disclosure(ui, "Details", |ui| {
        ui.label(Text::Caption.color(origin_text(status.found.as_ref()), p.text_tertiary));
        if !status.detail.is_empty() {
            ui.add(egui::Label::new(Text::Caption.color(&status.detail, p.text_tertiary)).wrap());
        }
    });
    ui.add_space(space::S8);
    ui.horizontal_wrapped(|ui| {
        let sources = [
            (
                CredentialSource::Leviath,
                "Shared with specialists (default)",
            ),
            (CredentialSource::PolyWright, "Separate PolyWright key"),
        ];
        for (source, name) in sources {
            let selected = status.source == source;
            if chip(ui, name, selected, name).clicked() && !selected {
                out.outbox.push(Command::SetCredentialSource(source));
            }
        }
    });
    ui.add_space(space::S8);
    if setup.saving_key {
        ui.label(Text::Callout.color("Saving the key…", p.text_secondary));
        return;
    }
    secret_field(ui, &mut ui_state.api_key, "API key", "Paste a Meta API key");
    ui.add_space(space::S4);
    checkbox(
        ui,
        &mut ui_state.share_key,
        "Also use this key for specialists",
    );
    ui.horizontal_wrapped(|ui| {
        door_badge(ui, Door::OneWay);
        disclosure(ui, "What this changes", |ui| {
            ui.add(egui::Label::new(Text::Caption.color(SHARE_NOTE, p.text_tertiary)).wrap());
        });
    });
    let ready = !ui_state.api_key.trim().is_empty();
    let save = Button::primary("Save key")
        .size(Size::Small)
        .enabled(ready)
        .show(ui)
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
    row_label(ui, "Model");
    // The field shows the reported model until the user edits it, and the
    // edit until the report catches up with it.
    let mut draft = ui_state
        .model_draft
        .take()
        .unwrap_or_else(|| report.model.clone());
    text_field(ui, &mut draft, "Model", "Model name");
    ui.add_space(space::S4);
    let name = draft.trim().to_string();
    if ui_state.confirm == Some(Confirm::ShareData(name.clone())) {
        confirm_sharing(ui, &name, ui_state, out);
    } else {
        let changed = !name.is_empty() && name != report.model;
        let save = Button::secondary("Save model")
            .size(Size::Small)
            .enabled(changed)
            .show(ui)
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
    let p = colors(ui);
    ui.horizontal_wrapped(|ui| {
        door_badge(ui, Door::OneWay);
        ui.label(Text::Callout.color(DATA_SHARING_NOTE, p.text));
    });
    ui.horizontal(|ui| {
        if Button::primary(SHARE_DATA)
            .size(Size::Small)
            .show(ui)
            .clicked()
        {
            out.outbox.push(Command::SetModel {
                model: name.to_string(),
                allow_data_sharing: true,
            });
            ui_state.confirm = None;
        }
        if Button::ghost("Cancel").size(Size::Small).show(ui).clicked() {
            ui_state.confirm = None;
        }
    });
}

/// The task runner's state, in words, with its tone and what to do: ready,
/// still being checked, or what is wrong.
pub(crate) fn backend_text(backend: &BackendStatus) -> (String, Option<String>, Tone) {
    match backend {
        BackendStatus::Unknown => (CHECKING_BACKEND.to_string(), None, Tone::Neutral),
        BackendStatus::Ready { .. } => ("Ready".to_string(), None, Tone::Success),
        BackendStatus::NotInstalled { hint } => (
            "Not installed".to_string(),
            Some(hint.clone()),
            Tone::Warning,
        ),
        BackendStatus::NeedsAttention { problem, remedy } => (
            "Needs attention".to_string(),
            Some(format!("{problem} {remedy}")),
            Tone::Warning,
        ),
    }
}

/// The task runner, which runs specialist tasks.
fn task_runner(ui: &mut Ui, backend: &BackendStatus, out: &mut Out<'_>) {
    let p = colors(ui);
    let (status, remedy, tone) = backend_text(backend);
    ui.horizontal(|ui| {
        row_label(ui, "Task runner");
        ui.label(Text::BodyStrong.color(status, tone_color(ui, tone)));
    });
    if let Some(remedy) = remedy {
        disclosure(ui, "Details", |ui| {
            ui.add(egui::Label::new(Text::Caption.color(remedy, p.text_tertiary)).wrap());
        });
    }
    if Button::secondary("Check again")
        .size(Size::Small)
        .show(ui)
        .clicked()
    {
        out.outbox.push(Command::LoadSetup);
    }
}

/// Version control, which task branches need, with a confirmed "Make it a
/// repository".
fn git(
    ui: &mut Ui,
    report: &SetupReport,
    initializing: bool,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let p = colors(ui);
    let (word, tone) = if report.git_repo {
        ("Ready", Tone::Success)
    } else {
        ("Not a repository", Tone::Warning)
    };
    ui.horizontal(|ui| {
        row_label(ui, "Version control");
        ui.label(Text::BodyStrong.color(word, tone_color(ui, tone)));
    });
    if report.git_repo {
        return;
    }
    ui.add(egui::Label::new(Text::Callout.color(NOT_A_REPO, p.text_secondary)).wrap());
    if let Some(note) = &report.git_note {
        ui.add(egui::Label::new(Text::Caption.color(note, p.text_tertiary)).wrap());
    }
    if initializing {
        ui.label(Text::Callout.color("Making it a repository…", p.text_secondary));
        return;
    }
    if ui_state.confirm != Some(Confirm::InitGit) {
        if Button::secondary("Make it a repository…")
            .size(Size::Small)
            .show(ui)
            .clicked()
        {
            ui_state.confirm = Some(Confirm::InitGit);
        }
        return;
    }
    ui.horizontal_wrapped(|ui| {
        door_badge(ui, Door::OneWay);
        let what = "Runs git init here and commits everything in the folder.";
        ui.label(Text::Callout.color(what, p.text));
    });
    ui.horizontal(|ui| {
        if Button::primary("Confirm")
            .size(Size::Small)
            .show(ui)
            .clicked()
        {
            out.outbox.push(Command::InitGit);
            ui_state.confirm = None;
        }
        if Button::ghost("Cancel").size(Size::Small).show(ui).clicked() {
            ui_state.confirm = None;
        }
    });
}

/// Whether the project's configuration is saved with it, with a way to set
/// it up.
fn project_state(ui: &mut Ui, present: bool, initializing: bool, out: &mut Out<'_>) {
    let p = colors(ui);
    let (word, tone) = if present {
        ("Saved with the project", Tone::Success)
    } else {
        ("Not set up", Tone::Warning)
    };
    ui.horizontal(|ui| {
        row_label(ui, "Project configuration");
        ui.label(Text::BodyStrong.color(word, tone_color(ui, tone)));
    });
    if present {
        return;
    }
    if initializing {
        ui.label(Text::Callout.color("Setting up the project…", p.text_secondary));
    } else if Button::secondary("Set up project")
        .size(Size::Small)
        .show(ui)
        .clicked()
    {
        out.outbox.push(Command::InitProjectState);
    }
}

/// The advanced corner: the debug window, and the task runner's details.
fn advanced(ui: &mut Ui, setup: Option<&SetupState>, prefs: &mut Prefs) {
    let p = colors(ui);
    toggle(ui, &mut prefs.debug_window, SHOW_DEBUG);
    ui.label(Text::Caption.color("Also F12, or Cmd+Option+I.", p.text_tertiary));
    let backend = setup
        .and_then(|setup| setup.report.as_ref())
        .map(|r| &r.backend);
    if let Some(BackendStatus::Ready { version }) = backend {
        ui.add_space(space::S8);
        ui.label(Text::Caption.color(format!("Task runner: Leviath, {version}"), p.text_tertiary));
    }
}
