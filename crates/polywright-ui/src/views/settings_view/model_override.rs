//! The model override, under the providers: one model for every job, or,
//! left empty, PolyWright's own pick for each. The service reports the
//! override it keeps (`SetupReport::model_override`); the field shows it,
//! and saving an empty field clears it. A model that trains on what it is
//! sent is a one-way door, confirmed first.

use eframe::egui::{self, Ui};
use polywright_core::Command;
use polywright_core::decision::Door;
use polywright_core::settings::override_of;
use polywright_core::setup::SetupReport;

use super::{Field, FieldStatus, ProjectCtx, field_status, wide_row};
use crate::theme::{Text, Tone, colors, control};
use crate::views::Confirm;
use crate::views::common::door_badge;
use crate::widgets::{self, Button, tag, text_field};

/// What the model override says when it names no model.
pub(crate) const PICKS_MODEL: &str = "PolyWright picks the best model for each job.";

/// What it says when it names one.
pub(crate) const USES_MODEL: &str = "The Project Agent uses this model for every job.";

/// The suffix of a model id whose provider may train on what is sent.
pub(crate) const CONTRIBUTOR_SUFFIX: &str = "-contributor";

/// What the data-sharing confirmation says.
pub(crate) const DATA_SHARING_NOTE: &str = "This model’s provider trains on what you send it. \
    You can switch back later, but what you sent can’t be taken back.";

/// The button that confirms sharing data with a contributor model.
pub(crate) const SHARE_DATA: &str = "Use it and share my data";

/// Whether `model` lets its provider train on what is sent to it, which
/// takes the user's explicit consent.
pub(crate) fn shares_data(model: &str) -> bool {
    model.ends_with(CONTRIBUTOR_SUFFIX)
}

/// The model override. The field shows the reported override, or the
/// user's edit until the report matches it; Save is offered while the edit
/// names a different override (an empty field, or the legacy default,
/// names none).
pub(crate) fn show(ui: &mut Ui, report: &SetupReport, project: &mut ProjectCtx<'_, '_>, now: f64) {
    let ui_state = &mut *project.ui_state;
    let field = ui_state.settings.status(Field::Model, now);
    let current = report.model_override.as_deref();
    let mut draft = ui_state
        .model_draft
        .take()
        .unwrap_or_else(|| current.unwrap_or_default().to_string());
    let mut save = false;
    let mut answer = None;
    let mut closed = false;
    wide_row(ui, "Model override (advanced)", |ui| {
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 180.0).max(160.0);
            ui.allocate_ui(egui::vec2(width, control::REGULAR), |ui| {
                text_field(
                    ui,
                    &mut draft,
                    "Model override",
                    "Leave empty to let PolyWright choose",
                );
            });
            let name = draft.trim();
            let button = Button::secondary("Save model")
                .enabled(override_of(name) != current)
                .show(ui);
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
        let p = colors(ui);
        let says = match override_of(&draft) {
            None => PICKS_MODEL,
            Some(_) => USES_MODEL,
        };
        ui.label(Text::Caption.color(says, p.text_tertiary));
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
    // The edit stays while it differs from what is shown, until a save of
    // it was reported: then the report matches it, even when it reads
    // differently (the legacy default reads as no override).
    let settled = field == FieldStatus::Saved && override_of(&draft) == current;
    if draft != current.unwrap_or_default() && !settled {
        ui_state.model_draft = Some(draft);
    }
}
