//! Providers & model: one row for each provider PolyWright offers, each
//! connected with an API key or a browser sign-in; which connected one the
//! Project Agent runs on; and, under them, a model override for people who
//! want one model for every job. A model that trains on what it is sent is
//! a one-way door, confirmed first.
//!
//! Every button shows its state at once: a key being saved, a sign-in
//! waiting on the browser, a key being removed. Nothing here connects on
//! its own; each change starts from a click.

use eframe::egui::{self, Margin, OpenUrl, Ui};
use polywright_core::capability::ProviderAuth;
use polywright_core::decision::Door;
use polywright_core::providers;
use polywright_core::settings::DEFAULT_MODEL;
use polywright_core::setup::{ProviderCredential, ProviderReport, SetupReport};
use polywright_core::{Command, Secret};

use super::{
    Field, ProjectCtx, WAITING, field_status, group, note, refusal, row_divider, wide_row,
};
use crate::icons::{self, Icon};
use crate::model::setup::ProviderPending;
use crate::theme::{Text, Tone, colors, control, space};
use crate::views::Confirm;
use crate::views::common::door_badge;
use crate::views::provider_words::{is_connected, status_text};
use crate::widgets::{
    self, Button, Size, link, radio, secret_field, spinner, status_dot, tag, text_field,
};

/// The width the default choice keeps at the right of every row.
const DEFAULT_SLOT: f32 = 92.0;

/// What the button that opens the key form says, with no key yet.
pub(crate) const ADD_KEY: &str = "Add key…";

/// What it says with a key in place.
pub(crate) const REPLACE_KEY: &str = "Replace";

/// The button that forgets a stored key.
pub(crate) const REMOVE_KEY: &str = "Remove";

/// The button that starts a browser sign-in.
pub(crate) const SIGN_IN: &str = "Sign in";

/// The button that ends a sign-in.
pub(crate) const SIGN_OUT: &str = "Sign out";

/// What a row says while the user finishes signing in, in the browser.
pub(crate) const WAITING_FOR_SIGN_IN: &str = "Waiting for you to finish signing in…";

/// What the model override says when it is empty.
pub(crate) const PICKS_MODEL: &str = "PolyWright picks the best model for each job.";

/// What it says when it names a model.
pub(crate) const USES_MODEL: &str = "The Project Agent uses this model for every job.";

/// What Providers says when the only connection is one it does not list.
pub(crate) const CONNECTED_ELSEWHERE: &str =
    "The Project Agent is connected through a provider you set up earlier.";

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

/// The model the user chose to override PolyWright's pick, or empty when
/// there is none: the reported model, unless it is empty or the legacy
/// default every older install carries.
pub(crate) fn model_override(report: &SetupReport) -> &str {
    let model = report.model.trim();
    match model == DEFAULT_MODEL {
        true => "",
        false => model,
    }
}

/// Draw Providers & model.
pub(crate) fn show(ui: &mut Ui, project: &mut ProjectCtx<'_, '_>, now: f64) {
    if let Some(why) = &project.setup.refusal {
        refusal(ui, why);
    }
    let Some(report) = &project.setup.report else {
        note(ui, WAITING);
        return;
    };
    let any_connected = report.providers.iter().any(|row| is_connected(&row.state));
    group(ui, Some("Providers"), |ui| {
        for (index, row) in report.providers.iter().enumerate() {
            if index > 0 {
                row_divider(ui);
            }
            provider(ui, row, any_connected, project);
        }
    });
    if report.connected && !any_connected {
        note(ui, CONNECTED_ELSEWHERE);
        ui.add_space(space::S20);
    }
    group(ui, Some("Model"), |ui| {
        model(ui, report, project, now);
    });
}

/// One provider's row: its name and status, what can be done with it, and
/// the key form under it while that is open.
fn provider(
    ui: &mut Ui,
    row: &ProviderReport,
    any_connected: bool,
    project: &mut ProjectCtx<'_, '_>,
) {
    let pending = project.setup.pending(&row.id);
    let form = project.ui_state.settings.key_form.as_deref() == Some(row.id.as_str())
        || pending == Some(ProviderPending::SavingKey);
    let mut act = None;
    egui::Frame::NONE
        .inner_margin(Margin::symmetric(space::S16 as i8, space::S12 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::containers::Sides::new()
                .shrink_left()
                .wrap()
                .height(28.0)
                .spacing(space::S16)
                .show(
                    ui,
                    |ui| identity(ui, row, pending),
                    |ui| act = actions(ui, row, (pending, form, any_connected), project),
                );
        });
    if let Some(command) = act {
        project.out.outbox.push(command);
    }
    if form {
        key_form(
            ui,
            row,
            pending == Some(ProviderPending::SavingKey),
            project,
        );
    }
}

/// A row's name and, under it, its status: a dot and a short sentence, or
/// a spinner while something is under way.
fn identity(ui: &mut Ui, row: &ProviderReport, pending: Option<ProviderPending>) {
    let p = colors(ui);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = space::S2;
        ui.label(Text::Body.color(&row.name, p.text));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let busy = match (pending, row.auth) {
                (Some(ProviderPending::SigningIn), _) => Some(WAITING_FOR_SIGN_IN),
                (Some(ProviderPending::SavingKey), _) => Some("Saving your key…"),
                (Some(ProviderPending::Forgetting), ProviderAuth::SignIn) => Some("Signing out…"),
                (Some(ProviderPending::Forgetting), _) => Some("Removing your key…"),
                _ => None,
            };
            if let Some(words) = busy {
                // The row's button spins for the others; a sign-in has no
                // button busy, since it waits on the browser.
                if pending == Some(ProviderPending::SigningIn) {
                    spinner(ui, 10.0);
                }
                ui.label(Text::Caption.color(words, p.text_secondary));
                return;
            }
            let tone = match row.state {
                ProviderCredential::Key { .. } | ProviderCredential::Grant { .. } => Tone::Success,
                ProviderCredential::StoreUnavailable { .. } => Tone::Warning,
                ProviderCredential::Missing { .. } => Tone::Neutral,
            };
            status_dot(ui, tone, false);
            let text = Text::Caption.color(status_text(row), p.text_secondary);
            ui.add(egui::Label::new(text).wrap());
        });
    });
}

/// A row's buttons, right to left: connect or disconnect, then the
/// default choice for a connected row. Returns the command a click sends.
fn actions(
    ui: &mut Ui,
    row: &ProviderReport,
    (pending, form, any_connected): (Option<ProviderPending>, bool, bool),
    project: &mut ProjectCtx<'_, '_>,
) -> Option<Command> {
    let connected = is_connected(&row.state);
    let id = row.id.clone();
    // Once any row is connected, the default choice keeps the same place in
    // every row, so the rows' buttons line up.
    let slot = egui::vec2(DEFAULT_SLOT, control::SMALL);
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    let default = match any_connected {
        true => {
            ui.allocate_ui_with_layout(slot, layout, |ui| {
                ui.set_min_size(slot);
                connected
                    .then(|| default_choice(ui, row, pending))
                    .flatten()
            })
            .inner
        }
        false => None,
    };
    let mut command = None;
    match (row.auth, connected) {
        (ProviderAuth::SignIn, false) => {
            let signing_in = pending == Some(ProviderPending::SigningIn);
            let button = Button::secondary(SIGN_IN)
                .size(Size::Small)
                .enabled(!signing_in)
                .name(format!("Sign in to {}", row.name));
            if button.show(ui).clicked() && !signing_in {
                command = Some(Command::SignIn(id.clone()));
            }
        }
        (ProviderAuth::SignIn, true) => {
            let button = Button::ghost(SIGN_OUT)
                .size(Size::Small)
                .loading(pending == Some(ProviderPending::Forgetting))
                .name(format!("Sign out of {}", row.name));
            if button.show(ui).clicked() && pending.is_none() {
                command = Some(Command::SignOut(id.clone()));
            }
        }
        (_, _) if form => {}
        (_, false) => {
            let button = Button::secondary(ADD_KEY)
                .size(Size::Small)
                .name(format!("Add a key for {}", row.name));
            if button.show(ui).clicked() {
                project.ui_state.settings.key_form = Some(id.clone());
            }
        }
        (_, true) => {
            let replace = Button::secondary(REPLACE_KEY)
                .size(Size::Small)
                .name(format!("Replace the {} key", row.name));
            if replace.show(ui).clicked() {
                project.ui_state.settings.key_form = Some(id.clone());
            }
            command = remove(ui, row, pending, project);
        }
    }
    command.or(default)
}

/// Remove, which forgets a stored key once the user confirms it.
fn remove(
    ui: &mut Ui,
    row: &ProviderReport,
    pending: Option<ProviderPending>,
    project: &mut ProjectCtx<'_, '_>,
) -> Option<Command> {
    let ui_state = &mut *project.ui_state;
    let step = Confirm::Forget(row.id.clone());
    let button = Button::ghost(REMOVE_KEY)
        .size(Size::Small)
        .loading(pending == Some(ProviderPending::Forgetting))
        .name(format!("Remove the {} key", row.name))
        .show(ui);
    if button.clicked() && pending.is_none() {
        ui_state.confirm = Some(step.clone());
    }
    let was_open = ui_state.confirm.as_ref() == Some(&step);
    let mut open = was_open;
    let title = format!("Remove your {} key?", row.name);
    let ask = widgets::Confirm {
        title: &title,
        body: "PolyWright and Leviath forget it. You can add it again any time.",
        confirm: REMOVE_KEY,
        destructive: true,
    };
    let answer = widgets::confirm_popover(&button, &mut open, ask);
    if was_open && !open {
        ui_state.confirm = None;
    }
    (answer == Some(true)).then(|| Command::ForgetKey(row.id.clone()))
}

/// The radio that makes a connected provider the one the Project Agent
/// runs on, with a spinner while that is saved.
fn default_choice(
    ui: &mut Ui,
    row: &ProviderReport,
    pending: Option<ProviderPending>,
) -> Option<Command> {
    if pending == Some(ProviderPending::MakingDefault) {
        spinner(ui, 12.0);
    }
    let name = format!("Use {} by default", row.name);
    let chosen = radio(ui, row.is_default, "Default", &name).clicked();
    (chosen && !row.is_default && pending.is_none())
        .then(|| Command::SetDefaultProvider(row.id.clone()))
}

/// The form for a new key, under its row: the masked field, what is wrong
/// with what was pasted, how to get a key, and Save.
fn key_form(ui: &mut Ui, row: &ProviderReport, saving: bool, project: &mut ProjectCtx<'_, '_>) {
    let entry = providers::entry(&row.id);
    let ui_state = &mut *project.ui_state;
    let mut save = false;
    let mut cancel = false;
    inset(ui, |ui| {
        let p = colors(ui);
        ui.spacing_mut().item_spacing.y = space::S8;
        let hint = format!("Paste your {} API key", row.name);
        let field = secret_field(
            ui,
            &mut ui_state.api_key,
            &format!("{} API key", row.name),
            &hint,
        );
        let entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        let key = ui_state.api_key.trim();
        let problem = providers::key_problem(key);
        if let Some(problem) = problem.filter(|_| !key.is_empty()) {
            ui.add(egui::Label::new(Text::Caption.color(problem, p.warning)).wrap());
        }
        steps(ui, entry.map_or(&[][..], |entry| entry.steps));
        ui.horizontal(|ui| {
            let ready = problem.is_none() && !saving;
            let button = Button::primary("Save key")
                .size(Size::Small)
                .loading(saving)
                .enabled(ready)
                .show(ui);
            save = ready && (button.clicked() || entered);
            if !saving {
                cancel = Button::ghost("Cancel").size(Size::Small).show(ui).clicked();
            }
            let url = entry.and_then(|entry| entry.key_url);
            url.iter().for_each(|url| {
                ui.add_space(space::S8);
                if link(ui, "Get a key").clicked() {
                    ui.ctx().open_url(OpenUrl::new_tab(*url));
                }
                icons::show(ui, Icon::External, 12.0, p.accent_text);
            });
        });
    });
    if save {
        let key = std::mem::take(&mut ui_state.api_key).trim().to_string();
        project.out.outbox.push(Command::StoreProviderKey {
            provider: row.id.clone(),
            key: Secret::new(key),
        });
        ui_state.settings.key_sent = Some(row.id.clone());
    }
    if cancel {
        ui_state.api_key.clear();
        ui_state.settings.key_form = None;
    }
}

/// How to get a key, one numbered step a line.
fn steps(ui: &mut Ui, steps: &[&str]) {
    let p = colors(ui);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = space::S2;
        for (index, step) in steps.iter().enumerate() {
            let line = format!("{}. {step}", index + 1);
            ui.label(Text::Caption.color(line, p.text_tertiary));
        }
    });
}

/// The model override. Saving one that trains on the user's data is a
/// one-way door, confirmed first in a popover.
fn model(ui: &mut Ui, report: &SetupReport, project: &mut ProjectCtx<'_, '_>, now: f64) {
    let ui_state = &mut *project.ui_state;
    let field = ui_state.settings.status(Field::Model, now);
    let current = model_override(report);
    // The field shows the override until the user edits it, and the edit
    // until the report catches up with it.
    let mut draft = ui_state
        .model_draft
        .take()
        .unwrap_or_else(|| current.to_string());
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
                .enabled(name != current)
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
        let says = match draft.trim().is_empty() {
            true => PICKS_MODEL,
            false => USES_MODEL,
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
    if draft != current {
        ui_state.model_draft = Some(draft);
    }
}

/// Contents indented to line up with a row's name.
fn inset(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    inset_boxed(ui, Box::new(add));
}

/// [`inset`], drawn once for every kind of contents.
fn inset_boxed(ui: &mut Ui, add: Box<dyn FnOnce(&mut Ui) + '_>) {
    egui::Frame::NONE
        .inner_margin(Margin {
            left: space::S16 as i8,
            right: space::S16 as i8,
            top: 0,
            bottom: space::S12 as i8,
        })
        .show(ui, add);
}
