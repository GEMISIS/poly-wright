//! The form for one provider's API key, the same in Settings and in
//! first-run setup: a masked field, what is wrong with what was pasted
//! (checked as it is typed, with [`providers::key_problem`]), Save with its
//! waiting state, where to get a key, and how, step by step.
//!
//! The draft is the caller's, kept for one provider id only, so a key
//! pasted for one provider is never shown in another's form.

use eframe::egui::{self, Align, Key, Layout, OpenUrl, Ui};
use polywright_core::Secret;
use polywright_core::providers::{self, ProviderEntry};

use crate::icons::{self, Icon};
use crate::screens::creator::frame::problem;
use crate::theme::{Text, colors, space};
use crate::widgets::{Button, Size, disclosure, link, secret_field};

/// What the form says while its key is being saved.
pub(crate) const SAVING_KEY: &str = "Saving your key…";

/// How the form looks and what it may offer.
pub(crate) struct KeyFormOpts<'a> {
    /// The Save button's words, such as "Save key" or "Connect".
    pub(crate) save: &'a str,
    /// What assistive technology calls it, such as "Connect OpenRouter".
    pub(crate) save_name: &'a str,
    /// Whether the key is being saved.
    pub(crate) saving: bool,
    /// Whether Save may be pressed at all (another change may be under
    /// way).
    pub(crate) enabled: bool,
    /// Whether to offer Cancel.
    pub(crate) cancel: bool,
    /// Whether to name the field above it, for a form with no row title.
    pub(crate) heading: bool,
    /// Why the last key was refused, if it was.
    pub(crate) refusal: Option<&'a str>,
}

/// What the user did in the form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum KeyFormAction {
    /// Save this key, trimmed.
    Save(Secret),
    /// Close the form.
    Cancel,
}

/// The accessible name of `entry`'s key field.
pub(crate) fn field_name(entry: &ProviderEntry) -> String {
    format!("{} API key", entry.name)
}

/// Draw `entry`'s key form over `draft`, and say what the user did.
pub(crate) fn key_form(
    ui: &mut Ui,
    entry: &ProviderEntry,
    draft: &mut String,
    opts: KeyFormOpts<'_>,
) -> Option<KeyFormAction> {
    let p = colors(ui);
    let name = field_name(entry);
    if opts.heading {
        ui.label(Text::BodyStrong.color(&name, p.text));
    }
    let hint = format!("Paste your {} API key", entry.name);
    let field = secret_field(ui, draft, &name, &hint);
    let entered = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
    let key = draft.trim().to_string();
    let wrong = providers::key_problem(&key);
    if let Some(wrong) = wrong.filter(|_| !key.is_empty()) {
        ui.add_space(space::S4);
        ui.add(egui::Label::new(Text::Caption.color(wrong, p.warning)).wrap());
    }
    if let Some(why) = opts.refusal {
        ui.add_space(space::S4);
        problem(ui, why);
    }
    ui.add_space(space::S8);
    let mut action = None;
    ui.horizontal(|ui| {
        let ready = wrong.is_none() && !opts.saving && opts.enabled;
        // A form of its own, with a heading, takes full-size buttons; one
        // under a Settings row, small ones like the row's.
        let size = match opts.heading {
            true => Size::Regular,
            false => Size::Small,
        };
        let save = Button::primary(opts.save)
            .size(size)
            .loading(opts.saving)
            .enabled(ready || opts.saving)
            .name(opts.save_name)
            .show(ui);
        if ready && (save.clicked() || entered) {
            action = Some(KeyFormAction::Save(Secret::new(key.clone())));
        }
        if opts.saving {
            ui.label(Text::Caption.color(SAVING_KEY, p.text_secondary));
        } else if opts.cancel && Button::ghost("Cancel").size(size).show(ui).clicked() {
            action = Some(KeyFormAction::Cancel);
        }
        entry.key_url.iter().for_each(|url| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                icons::show(ui, Icon::External, 12.0, colors(ui).accent_text);
                if link(ui, "Get a key").clicked() {
                    ui.ctx().open_url(OpenUrl::new_tab(*url));
                }
            });
        });
    });
    disclosure(ui, "How to get a key", |ui| {
        for (index, step) in entry.steps.iter().enumerate() {
            let line = format!("{}. {step}", index + 1);
            ui.label(Text::Caption.color(line, p.text_tertiary));
        }
    });
    action
}
