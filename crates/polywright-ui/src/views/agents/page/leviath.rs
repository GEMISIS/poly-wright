//! An agent's place in Leviath, for every project, on its page.
//!
//! ```text
//! IN EVERY PROJECT
//! ┌ Save this agent in Leviath so every project can use it…  ┐
//! │ [ tidy-reviewer              ]          [Save to Leviath] │
//! └───────────────────────────────────────────────────────────┘
//! ```
//!
//! A project agent can be saved under a name the user picks; once saved,
//! the card says so and offers Remove, after a confirmation. A name Leviath
//! already has is asked about here: replace it (after a confirmation),
//! keep it, or choose another name. An installed agent's card says where
//! it comes from, with Remove when the user saved it from PolyWright.
//! Every step is the user's: nothing is saved, replaced or removed
//! otherwise.

use std::collections::BTreeMap;

use eframe::egui::{self, Align, Id, Layout, Ui};
use polywright_core::agent_page::{AgentPage, AgentPageCommand};
use polywright_core::saved_agents::{LeviathCopy, NameTaken};

use crate::model::agent_pages::PageState;
use crate::theme::{Text, Tone, colors, space};
use crate::widgets::{
    Button, CardOpts, Confirm, Size, card, confirm_popover, section_label, spinner, text_field,
};

/// The section's label.
pub(crate) const SECTION: &str = "In every project";

/// What a project agent's card says before it is saved.
pub(crate) const SAVE_INTRO: &str = "Save this agent in Leviath so every project can use it. \
    The saved copy runs as saved: it doesn’t get this project’s items or the tools that reach \
    them, PolyWright doesn’t re-route its models for each run, and changes here don’t reach it.";

/// What the Save button says.
pub(crate) const SAVE: &str = "Save to Leviath";

/// What screen readers call the name field.
pub(crate) const NAME_FIELD: &str = "Name in Leviath";

/// What an installed agent's card says it is.
pub(crate) const INSTALLED_NOTE: &str = "Installed in Leviath, so every project can use it. You \
    can see how it works here but not change it.";

/// What an installed agent's card says when PolyWright didn't save it.
pub(crate) const NOT_OURS: &str = "It wasn’t saved from PolyWright, so remove it in Leviath.";

/// What Remove's confirmation says happens.
pub(crate) const REMOVE_NOTE: &str = "Every project stops listing it. Runs that used it keep \
    their history.";

/// What Replace's confirmation says happens.
pub(crate) const REPLACE_NOTE: &str = "Every project that lists it gets this agent instead. Runs \
    already started keep the one they started with.";

/// What the card says while Leviath is asked.
pub(crate) const WORKING: &str = "Asking Leviath…";

/// What the page asked of Leviath, or of itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Asked {
    /// Send this.
    Send(AgentPageCommand),
    /// Keep what holds the name, and ask nothing.
    Keep,
}

/// What a project agent's card says once it is saved as `name`.
pub(crate) fn saved_words(name: &str) -> String {
    format!("Saved in Leviath as “{name}”. Every project lists it.")
}

/// What the card asks when Leviath already has `taken`'s name.
pub(crate) fn taken_words(taken: &NameTaken) -> String {
    let name = &taken.name;
    match taken.saved {
        true => format!(
            "Leviath already has “{name}”, saved from PolyWright before. Replace it with this \
             agent, keep it, or save under another name."
        ),
        false => format!(
            "Leviath already has an agent named “{name}”. Replace it with this one, keep it, or \
             save under another name."
        ),
    }
}

/// The section for `page`'s agent `id`, which the page shows for a project
/// agent on a task runner that keeps installed agents, or an installed
/// agent.
/// `names` holds the name being typed for each agent. Returns what was
/// asked.
pub(crate) fn show(
    ui: &mut Ui,
    id: &str,
    page: &AgentPage,
    state: &PageState,
    names: &mut BTreeMap<String, String>,
) -> Option<Asked> {
    section_label(ui, SECTION);
    ui.add_space(space::S8);
    let mut asked = None;
    card(ui, CardOpts::default(), |ui| {
        ui.spacing_mut().item_spacing.y = space::S8;
        if state.leviath_busy {
            return working(ui);
        }
        asked = match (&page.installed, &page.saved_as, &state.taken) {
            (Some(copy), ..) => installed(ui, id, copy),
            (None, Some(copy), _) => saved(ui, id, copy),
            (None, None, Some(taken)) => ask_taken(ui, id, taken, names),
            (None, None, None) => save(ui, id, names),
        };
    });
    asked
}

/// The card while Leviath is asked.
fn working(ui: &mut Ui) {
    let p = colors(ui);
    ui.horizontal(|ui| {
        spinner(ui, 12.0);
        ui.label(Text::Callout.color(WORKING, p.text_secondary));
    });
}

/// `words`, wrapped, in `tone` when it has one.
fn words(ui: &mut Ui, words: &str, tone: Option<Tone>) {
    let p = colors(ui);
    let color = tone.map_or(p.text_secondary, |tone| p.tone(tone));
    ui.add(egui::Label::new(Text::Callout.color(words, color)).wrap());
}

/// An installed agent's card: where it comes from, and Remove for one the
/// user saved.
fn installed(ui: &mut Ui, id: &str, copy: &LeviathCopy) -> Option<Asked> {
    words(ui, INSTALLED_NOTE, None);
    if !copy.saved {
        let p = colors(ui);
        ui.label(Text::Caption.color(NOT_OURS, p.text_tertiary));
        return None;
    }
    remove(ui, id, copy)
}

/// A saved project agent's card: where it was saved, and Remove.
fn saved(ui: &mut Ui, id: &str, copy: &LeviathCopy) -> Option<Asked> {
    words(ui, &saved_words(&copy.name), None);
    remove(ui, id, copy)
}

/// Remove, right-aligned, after a confirmation.
fn remove(ui: &mut Ui, id: &str, copy: &LeviathCopy) -> Option<Asked> {
    let mut asked = None;
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        let button = Button::secondary("Remove from Leviath")
            .size(Size::Small)
            .name(format!("Remove {} from Leviath", copy.name))
            .show(ui);
        let title = format!("Remove “{}” from Leviath?", copy.name);
        let confirm = Confirm {
            title: &title,
            body: REMOVE_NOTE,
            confirm: "Remove",
            destructive: true,
        };
        let key = Id::unique(("polywright-leviath-remove", id));
        if confirmed(ui, key, &button, confirm) {
            asked = Some(Asked::Send(AgentPageCommand::Uninstall {
                agent: id.to_string(),
                name: copy.name.clone(),
                digest: copy.digest.clone(),
            }));
        }
    });
    asked
}

/// Whether `button` opened its confirmation, kept open under `key`, and
/// the user confirmed it.
fn confirmed(ui: &mut Ui, key: Id, button: &egui::Response, confirm: Confirm<'_>) -> bool {
    let mut open = ui.data(|data| data.get_temp::<bool>(key)).unwrap_or(false);
    if button.clicked() {
        open = true;
    }
    let yes = confirm_popover(button, &mut open, confirm) == Some(true);
    ui.data_mut(|data| data.insert_temp(key, open));
    yes
}

/// The name field and its button: Save the agent `id` under the name
/// typed. Returns the name when the button was clicked.
fn name_row(
    ui: &mut Ui,
    id: &str,
    label: &str,
    names: &mut BTreeMap<String, String>,
) -> Option<String> {
    let name = names
        .entry(id.to_string())
        .or_insert_with(|| id.to_string());
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let button = Button::secondary(label)
                .size(Size::Small)
                .enabled(!name.trim().is_empty());
            clicked = button.show(ui).clicked();
            text_field(ui, name, NAME_FIELD, id);
        });
    });
    clicked.then(|| name.trim().to_string())
}

/// A project agent's card before it is saved.
fn save(ui: &mut Ui, id: &str, names: &mut BTreeMap<String, String>) -> Option<Asked> {
    words(ui, SAVE_INTRO, None);
    let name = name_row(ui, id, SAVE, names)?;
    Some(Asked::Send(AgentPageCommand::Install {
        agent: id.to_string(),
        name,
        replace: None,
    }))
}

/// The question when Leviath already has the name chosen: Replace (after a
/// confirmation), Keep it, or save under another name.
fn ask_taken(
    ui: &mut Ui,
    id: &str,
    taken: &NameTaken,
    names: &mut BTreeMap<String, String>,
) -> Option<Asked> {
    words(ui, &taken_words(taken), Some(Tone::Warning));
    let mut asked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        let replace = Button::secondary("Replace it").size(Size::Small).show(ui);
        let title = format!("Replace “{}” in Leviath?", taken.name);
        let confirm = Confirm {
            title: &title,
            body: REPLACE_NOTE,
            confirm: "Replace",
            destructive: true,
        };
        let key = Id::unique(("polywright-leviath-replace", id));
        if confirmed(ui, key, &replace, confirm) {
            asked = Some(Asked::Send(AgentPageCommand::Install {
                agent: id.to_string(),
                name: taken.name.clone(),
                replace: Some(taken.digest.clone()),
            }));
        }
        if Button::ghost("Keep it")
            .size(Size::Small)
            .show(ui)
            .clicked()
        {
            asked = Some(Asked::Keep);
        }
    });
    if let Some(name) = name_row(ui, id, "Save under this name", names) {
        asked = Some(Asked::Send(AgentPageCommand::Install {
            agent: id.to_string(),
            name,
            replace: None,
        }));
    }
    asked
}
