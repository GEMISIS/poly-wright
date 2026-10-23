//! Model: whether the Project Agent can talk (its API key), where the key
//! is kept, and which model it uses. A model that trains on what it is sent
//! is a one-way door, confirmed first. Whether open work (investigating,
//! clarifying, planning an open ask) runs on Meta's deeper Muse Wonder is a
//! switch here too, off until the user turns it on.

use eframe::egui::{self, Margin, Ui};
use polywright_core::decision::Door;
use polywright_core::settings::CredentialSource;
use polywright_core::setup::{KeyOrigin, SetupReport};
use polywright_core::{Command, Secret};

use super::{
    Field, ProjectCtx, WAITING, field_status, group, note, refusal, row, row_divider, wide_row,
};
use crate::theme::{Text, Tone, colors, control, space};
use crate::views::Confirm;
use crate::views::common::door_badge;
use crate::widgets::{
    self, Button, Size, checkbox, disclosure, secret_field, segmented, status_dot, switch, tag,
    text_field,
};

/// What the button that opens the key form says, with a key in place.
pub(crate) const REPLACE_KEY: &str = "Replace key…";

/// What it says with no key yet.
pub(crate) const ADD_KEY: &str = "Add key…";

/// What sharing a key with the task runner does, for the Details.
pub(crate) const SHARE_NOTE: &str = "Also gives the key to Leviath through its own settings, \
    so specialists can use it. This changes your Leviath setup.";

/// What the switch for the deeper model says.
pub(crate) const DEEPER_MODEL: &str = "Deeper model for ambiguous work";

/// What its row explains: what moves, what it costs, and the fallback.
pub(crate) const DEEPER_MODEL_NOTE: &str = "Investigating, clarifying and open planning run on \
    Muse Wonder, about 3-5x Muse Spark's price. Muse Spark is used when Wonder isn't available.";

/// The suffix of a model id whose provider may train on what is sent.
pub(crate) const CONTRIBUTOR_SUFFIX: &str = "-contributor";

/// What the data-sharing confirmation says.
pub(crate) const DATA_SHARING_NOTE: &str = "Meta trains on what you send to this model. You can \
    switch back later, but what you sent can’t be taken back.";

/// The button that confirms sharing data with a contributor model.
pub(crate) const SHARE_DATA: &str = "Use it and share my data";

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

/// Whether `model` lets its provider train on what is sent to it, which
/// takes the user's explicit consent.
pub(crate) fn shares_data(model: &str) -> bool {
    model.ends_with(CONTRIBUTOR_SUFFIX)
}

/// Draw Model.
pub(crate) fn show(ui: &mut Ui, project: &mut ProjectCtx<'_, '_>, now: f64) {
    if let Some(why) = &project.setup.refusal {
        refusal(ui, why);
    }
    let Some(report) = &project.setup.report else {
        note(ui, WAITING);
        return;
    };
    group(ui, Some("Connection"), |ui| {
        key(ui, report, project, now);
        row_divider(ui);
        source(ui, report, project, now);
    });
    group(ui, Some("Model"), |ui| {
        model(ui, report, project, now);
        row_divider(ui);
        deeper(ui, report, project, now);
    });
}

/// The switch for running open work on the deeper model, `on` as the
/// report says; flipping it sends the change.
fn deeper(ui: &mut Ui, report: &SetupReport, project: &mut ProjectCtx<'_, '_>, now: f64) {
    let status = project.ui_state.settings.status(Field::DeeperModel, now);
    let on = report.deeper_model;
    let mut flipped = on;
    row(ui, DEEPER_MODEL, Some(DEEPER_MODEL_NOTE), |ui| {
        switch(ui, &mut flipped, DEEPER_MODEL);
        field_status(ui, status);
    });
    if flipped != on {
        project.out.outbox.push(Command::SetDeeperModel(flipped));
        project.ui_state.settings.sent(Field::DeeperModel);
    }
}

/// The API key: whether one is connected, where it was found, and the form
/// for a new one.
fn key(ui: &mut Ui, report: &SetupReport, project: &mut ProjectCtx<'_, '_>, now: f64) {
    let p = colors(ui);
    let status = &report.credentials;
    let connected = status.found.is_some();
    let saving = project.setup.saving_key;
    let form = saving || project.ui_state.settings.replacing_key || !connected;
    let field = project.ui_state.settings.status(Field::Key, now);
    let note = "The Project Agent uses it to talk with you.";
    let mut open = false;
    row(ui, "API key", Some(note), |ui| {
        if !form {
            open = Button::secondary(REPLACE_KEY)
                .size(Size::Small)
                .show(ui)
                .clicked();
        }
        field_status(ui, field);
        let (word, tone) = if connected {
            ("Connected", Tone::Success)
        } else {
            ("Not connected", Tone::Warning)
        };
        ui.label(Text::BodyStrong.color(word, p.tone(tone)));
        status_dot(ui, tone, false);
    });
    if open {
        project.ui_state.settings.replacing_key = true;
    }
    inset(ui, |ui| {
        disclosure(ui, "Details", |ui| {
            let origin = origin_text(status.found.as_ref());
            ui.label(Text::Caption.color(origin, p.text_tertiary));
            if !status.detail.is_empty() {
                let detail = Text::Caption.color(&status.detail, p.text_tertiary);
                ui.add(egui::Label::new(detail).wrap());
            }
        });
    });
    if form {
        row_divider(ui);
        key_form(ui, connected, saving, project);
    }
}

/// The form for a new key: the masked field, sharing it with specialists,
/// and Save.
fn key_form(ui: &mut Ui, connected: bool, saving: bool, project: &mut ProjectCtx<'_, '_>) {
    let p = colors(ui);
    let ui_state = &mut *project.ui_state;
    let label = if connected { "New API key" } else { ADD_KEY };
    let mut save = false;
    let mut cancel = false;
    wide_row(ui, label.trim_end_matches('…'), |ui| {
        secret_field(
            ui,
            &mut ui_state.api_key,
            "API key",
            "Paste your Meta API key",
        );
        checkbox(
            ui,
            &mut ui_state.share_key,
            "Also use this key for specialists",
        );
        ui.horizontal_wrapped(|ui| {
            door_badge(ui, Door::OneWay);
            disclosure(ui, "Details", |ui| {
                ui.add(egui::Label::new(Text::Caption.color(SHARE_NOTE, p.text_tertiary)).wrap());
            });
        });
        ui.horizontal(|ui| {
            let ready = !ui_state.api_key.trim().is_empty();
            save = Button::primary("Save key")
                .size(Size::Small)
                .loading(saving)
                .enabled(ready && !saving)
                .show(ui)
                .clicked();
            if connected && !saving {
                cancel = Button::ghost("Cancel").size(Size::Small).show(ui).clicked();
            }
        });
    });
    if save {
        let key = std::mem::take(&mut ui_state.api_key).trim().to_string();
        project.out.outbox.push(Command::StoreApiKey {
            key: Secret::new(key),
            share_with_leviath: ui_state.share_key,
        });
        ui_state.share_key = false;
        ui_state.settings.replacing_key = false;
        ui_state.settings.sent(Field::Key);
    }
    if cancel {
        ui_state.api_key.clear();
        ui_state.share_key = false;
        ui_state.settings.replacing_key = false;
    }
}

/// The labels of the key's two homes, in order.
const SOURCES: [(CredentialSource, &str); 2] = [
    (CredentialSource::Leviath, "Shared with specialists"),
    (CredentialSource::PolyWright, "PolyWright only"),
];

/// Where the key is kept: shared with specialists, or PolyWright's own.
fn source(ui: &mut Ui, report: &SetupReport, project: &mut ProjectCtx<'_, '_>, now: f64) {
    let field = project.ui_state.settings.status(Field::KeySource, now);
    let current = report.credentials.source;
    let mut chosen = SOURCES
        .iter()
        .position(|(source, _)| *source == current)
        .unwrap_or(0);
    let note = "Shared lets specialists use it too.";
    let mut changed = false;
    row(ui, "Key source", Some(note), |ui| {
        let labels = SOURCES.map(|(_, label)| label);
        changed = segmented(ui, &mut chosen, &labels, "Key source").changed();
        field_status(ui, field);
    });
    if changed {
        project
            .out
            .outbox
            .push(Command::SetCredentialSource(SOURCES[chosen].0));
        project.ui_state.settings.sent(Field::KeySource);
    }
}

/// The Project Agent's model. Saving one that trains on the user's data is
/// a one-way door, confirmed first in a popover.
fn model(ui: &mut Ui, report: &SetupReport, project: &mut ProjectCtx<'_, '_>, now: f64) {
    let ui_state = &mut *project.ui_state;
    let field = ui_state.settings.status(Field::Model, now);
    // The field shows the reported model until the user edits it, and the
    // edit until the report catches up with it.
    let mut draft = ui_state
        .model_draft
        .take()
        .unwrap_or_else(|| report.model.clone());
    let mut save = false;
    let mut answer = None;
    let mut closed = false;
    wide_row(ui, "Model", |ui| {
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 180.0).max(160.0);
            ui.allocate_ui(egui::vec2(width, control::REGULAR), |ui| {
                text_field(ui, &mut draft, "Model", "Model name");
            });
            let name = draft.trim();
            let changed = !name.is_empty() && name != report.model;
            let button = Button::secondary("Save model").enabled(changed).show(ui);
            save = button.clicked();
            field_status(ui, field);
            let was_open = ui_state.confirm == Some(Confirm::ShareData(name.to_string()));
            let mut open = was_open;
            let ask = widgets::Confirm {
                title: "Use a model that trains on your data?",
                body: DATA_SHARING_NOTE,
                confirm: SHARE_DATA,
                destructive: false,
            };
            answer = widgets::confirm_popover(&button, &mut open, ask);
            closed = was_open && !open;
        });
        if shares_data(draft.trim()) {
            ui.horizontal(|ui| {
                tag(ui, "trains on your data", Tone::Warning);
                door_badge(ui, Door::OneWay);
            });
        }
    });
    let name = draft.trim().to_string();
    if closed {
        ui_state.confirm = None;
    }
    if save && shares_data(&name) {
        ui_state.confirm = Some(Confirm::ShareData(name));
    } else if save || answer == Some(true) {
        project.out.outbox.push(Command::SetModel {
            allow_data_sharing: answer == Some(true),
            model: name,
        });
        ui_state.settings.sent(Field::Model);
    }
    if draft != report.model {
        ui_state.model_draft = Some(draft);
    }
}

/// Contents indented to line up with a row's label.
fn inset(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    inset_boxed(ui, Box::new(add));
}

/// [`inset`], drawn once for every kind of contents.
fn inset_boxed(ui: &mut Ui, add: Box<dyn FnOnce(&mut Ui) + '_>) {
    egui::Frame::NONE
        .inner_margin(Margin {
            left: space::S12 as i8,
            right: space::S16 as i8,
            top: 0,
            bottom: space::S8 as i8,
        })
        .show(ui, add);
}
