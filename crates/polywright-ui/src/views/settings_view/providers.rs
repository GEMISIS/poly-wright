//! Providers & model: one row for each provider PolyWright offers, each
//! connected with an API key or a browser sign-in; which connected one is
//! tried first; and, under them, the model override
//! ([`super::model_override`]).
//!
//! Every button shows its state at once: a key being saved, a sign-in
//! waiting on the browser (with Cancel, since the browser may never
//! answer), a key being removed. Each row waits only on its own command,
//! and says what came of it beside it: a refusal, a caution, or, when the
//! outcome is not visible yet, Check again. Nothing here connects on its
//! own; each change starts from a click.

use eframe::egui::{self, Margin, Ui};
use polywright_core::Command;
use polywright_core::capability::ProviderAuth;
use polywright_core::providers;
use polywright_core::setup::{KeyOrigin, ProviderCredential, ProviderReport};

use super::{ProjectCtx, WAITING, group, model_override, note, refusal, row_divider};
use crate::model::setup::{NoteKind, ProviderPending, SetupState};
use crate::theme::{Text, Tone, colors, control, space};
use crate::views::Confirm;
use crate::views::key_form::{KeyFormAction, KeyFormOpts, key_form};
use crate::views::provider_words::{is_connected, status_text};
use crate::widgets::{self, Button, Size, radio, spinner, status_dot};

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

/// What Providers says when the only connection is one it does not list.
pub(crate) const CONNECTED_ELSEWHERE: &str =
    "The Project Agent is connected through a provider you set up earlier.";

/// What the default choice means, beside it and under the list.
pub(crate) const DEFAULT_HINT: &str =
    "The default provider is tried first when more than one can run a model.";

/// What a key from an environment variable says instead of Remove: only
/// unsetting the variable removes it.
pub(crate) fn env_hint(var: &str) -> String {
    format!("Set by {var}. Unset it to remove.")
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
    let said = match (any_connected, report.connected) {
        (true, _) => Some(DEFAULT_HINT),
        (false, true) => Some(CONNECTED_ELSEWHERE),
        (false, false) => None,
    };
    if let Some(said) = said {
        // A caption for the card above, closer to it than the next group.
        ui.add_space(-space::S8);
        note(ui, said);
        ui.add_space(space::S20);
    }
    group(ui, Some("Model"), |ui| {
        model_override::show(ui, report, project, now);
    });
}

/// The environment variable `row`'s key comes from, when it does.
fn env_var(row: &ProviderReport) -> Option<&str> {
    match &row.state {
        ProviderCredential::Key {
            origin: KeyOrigin::Environment(var),
        } => Some(var),
        _ => None,
    }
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
    let form = project.ui_state.settings.key_form.as_deref() == Some(row.id.as_str());
    let setup = project.setup;
    let mut act = None;
    let mut check = false;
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
                    |ui| check = identity(ui, row, pending, setup),
                    |ui| act = actions(ui, row, (pending, form, any_connected), project),
                );
        });
    if let Some(command) = act {
        project.out.outbox.push(command);
    }
    if check {
        project.out.outbox.push(Command::CheckSetup);
    }
    let entry = providers::entry(&row.id).filter(|_| form);
    if let Some(entry) = entry {
        inset(ui, |ui| key_form_for(ui, entry, pending, project));
    }
}

/// A row's name and, under it, its status, or what is under way; where an
/// environment key comes from; and what came of the row's last command.
/// Returns whether Check again was pressed.
fn identity(
    ui: &mut Ui,
    row: &ProviderReport,
    pending: Option<ProviderPending>,
    setup: &SetupState,
) -> bool {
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
        if let Some(var) = env_var(row) {
            ui.label(Text::Caption.color(env_hint(var), p.text_tertiary));
        }
        row_note(ui, row, setup)
    })
    .inner
}

/// What came of the row's last command, in its tone; with Check again
/// when the outcome is not visible yet. Returns whether that was pressed.
fn row_note(ui: &mut Ui, row: &ProviderReport, setup: &SetupState) -> bool {
    let Some(said) = setup.note(&row.id) else {
        return false;
    };
    let p = colors(ui);
    let color = match said.kind {
        NoteKind::Refused => p.danger,
        NoteKind::Caution => p.warning,
        NoteKind::Info | NoteKind::CheckAgain => p.text_secondary,
    };
    ui.add_space(space::S2);
    ui.add(egui::Label::new(Text::Caption.color(&said.text, color)).wrap());
    if said.kind != NoteKind::CheckAgain {
        return false;
    }
    let again = Button::secondary("Check again")
        .size(Size::Small)
        .loading(setup.loading)
        .name(format!("Check {} again", row.name));
    again.show(ui).clicked() && !setup.loading
}

/// A row's buttons, right to left: the default choice once any provider
/// is connected, then connect or disconnect. Returns the command a click
/// sends.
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
    let idle = pending.is_none();
    let mut command = None;
    match (row.auth, connected) {
        (ProviderAuth::SignIn, false) if pending == Some(ProviderPending::SigningIn) => {
            let stop = Button::ghost("Cancel")
                .size(Size::Small)
                .name(format!("Stop waiting for {}", row.name));
            if stop.show(ui).clicked() {
                project.ui_state.stop_waiting.push(id);
            }
        }
        (ProviderAuth::SignIn, false) => {
            let button = Button::secondary(SIGN_IN)
                .size(Size::Small)
                .enabled(idle)
                .name(format!("Sign in to {}", row.name));
            if button.show(ui).clicked() && idle {
                command = Some(Command::SignIn(id));
            }
        }
        (ProviderAuth::SignIn, true) => {
            let button = Button::ghost(SIGN_OUT)
                .size(Size::Small)
                .loading(pending == Some(ProviderPending::Forgetting))
                .name(format!("Sign out of {}", row.name));
            if button.show(ui).clicked() && idle {
                command = Some(Command::SignOut(id));
            }
        }
        (_, _) if form => {}
        (_, false) => {
            let button = Button::secondary(ADD_KEY)
                .size(Size::Small)
                .enabled(idle)
                .name(format!("Add a key for {}", row.name));
            if button.show(ui).clicked() && idle {
                project.ui_state.settings.open_key_form(&id);
            }
        }
        // A key from the environment is the environment's: only unsetting
        // the variable removes it, and it is read before a stored key.
        (_, true) if env_var(row).is_some() => {}
        (_, true) => {
            let replace = Button::secondary(REPLACE_KEY)
                .size(Size::Small)
                .enabled(idle)
                .name(format!("Replace the {} key", row.name));
            if replace.show(ui).clicked() && idle {
                project.ui_state.settings.open_key_form(&id);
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

/// The radio that makes a connected provider the one tried first, with a
/// spinner while that is saved.
fn default_choice(
    ui: &mut Ui,
    row: &ProviderReport,
    pending: Option<ProviderPending>,
) -> Option<Command> {
    if pending == Some(ProviderPending::MakingDefault) {
        spinner(ui, 12.0);
    }
    let name = format!("Use {} by default", row.name);
    let chosen = radio(ui, row.is_default, "Default", &name)
        .on_hover_text(DEFAULT_HINT)
        .clicked();
    (chosen && !row.is_default && pending.is_none())
        .then(|| Command::SetDefaultProvider(row.id.clone()))
}

/// The key form under its row: the shared form, over this provider's own
/// draft. Save keeps the draft until the outcome is known, so a refused key
/// can be tried again; Cancel forgets it.
fn key_form_for(
    ui: &mut Ui,
    entry: &providers::ProviderEntry,
    pending: Option<ProviderPending>,
    project: &mut ProjectCtx<'_, '_>,
) {
    let saving = pending == Some(ProviderPending::SavingKey);
    let save_name = format!("Save the {} key", entry.name);
    let settings = &mut project.ui_state.settings;
    let draft = settings.key_drafts.entry(entry.id.to_string()).or_default();
    let opts = KeyFormOpts {
        save: "Save key",
        save_name: &save_name,
        saving,
        enabled: pending.is_none(),
        cancel: true,
        heading: false,
        refusal: None,
    };
    match key_form(ui, entry, draft, opts) {
        Some(KeyFormAction::Save(key)) => {
            project.out.outbox.push(Command::StoreProviderKey {
                provider: entry.id.to_string(),
                key,
            });
            settings.key_sent = Some(entry.id.to_string());
        }
        Some(KeyFormAction::Cancel) => settings.close_key_form(),
        None => {}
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
