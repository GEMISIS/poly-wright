//! An agent's place in every project, on its page.
//!
//! ```text
//! IN EVERY PROJECT
//! ┌ Save this agent so every project can use it…              ┐
//! │                                   [Save for every project] │
//! └────────────────────────────────────────────────────────────┘
//! ┌ Installed in Leviath, so every project can use it…         ┐
//! │                                      [Remove from Leviath] │
//! └────────────────────────────────────────────────────────────┘
//! USE IN THIS PROJECT
//! ┌ Shot                                            [Use for Shot] ┐
//! │ Location — it lacks: …                                         │
//! └────────────────────────────────────────────────────────────────┘
//! ```
//!
//! A project agent can be saved for every project ([`share`]); once saved,
//! the card says so, offers to save it again once it changed, and offers
//! Remove, after a confirmation. A name something else holds is asked
//! about here: replace it (after a confirmation) or keep it. An agent for
//! every project says where it comes from, with Remove when the user saved
//! it from PolyWright ([`show`]), and lists each of this project's kinds it
//! can be hooked up to, with what it would lack on the others ([`fits`]).
//! Every step is the user's: nothing is saved, replaced, used or removed
//! otherwise.

use eframe::egui::{self, Align, Id, Layout, Ui};
use polywright_core::agent_page::{AgentPageCommand, Fit, Share};
use polywright_core::saved_agents::{LeviathCopy, NameTaken};

use crate::model::agent_pages::PageState;
use crate::theme::{Text, Tone, colors, space};
use crate::widgets::{
    Button, CardOpts, Confirm, Size, card, confirm_popover, section_label, spinner,
};

/// The section's label.
pub(crate) const SECTION: &str = "In every project";

/// The label of the section that hooks an agent for every project up here.
pub(crate) const USE_SECTION: &str = "Use in this project";

/// What a project agent's card says before it is saved.
pub(crate) const SAVE_INTRO: &str = "Save this agent so every project can use it. Another \
    project hooks it up to its own kinds, with its instructions; changes here reach it only when \
    you save it again.";

/// What the Save button says.
pub(crate) const SAVE: &str = "Save for every project";

/// What the card says once the agent changed since it was saved.
pub(crate) const CHANGED: &str = "It changed since you saved it. Save it again to bring every \
    project the change.";

/// What an installed agent's card says it is.
pub(crate) const INSTALLED_NOTE: &str = "Installed in Leviath, so every project can use it. You \
    can see how it works here but not change it.";

/// What a preset's card says it is.
pub(crate) const PRESET_NOTE: &str = "Saved from a project, so every project can use it: one of \
    PolyWright’s blocks with its instructions. You can see how it works here but not change it.";

/// What an installed agent's card says when PolyWright didn't save it.
pub(crate) const NOT_OURS: &str = "It wasn’t saved from PolyWright, so remove it in Leviath.";

/// What Remove's confirmation says happens.
pub(crate) const REMOVE_NOTE: &str = "Every project stops listing it. Runs that used it keep \
    their history.";

/// What Replace's confirmation says happens.
pub(crate) const REPLACE_NOTE: &str = "Every project that lists it gets this agent instead. Runs \
    already started keep the one they started with.";

/// What the card says while the worker is asked.
pub(crate) const WORKING: &str = "Working…";

/// What the Use card says when none of this project's kinds fit.
pub(crate) const FITS_NONE: &str = "None of this project’s kinds has what it needs:";

/// What the page asked of the worker, or of itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Asked {
    /// Send this.
    Send(AgentPageCommand),
    /// Keep what holds the name, and ask nothing.
    Keep,
}

/// What a project agent's card says once it is saved as `name`.
pub(crate) fn saved_words(name: &str) -> String {
    format!("Saved for every project as “{name}”. Every project lists it.")
}

/// What the card asks when something else holds `taken`'s name.
pub(crate) fn taken_words(taken: &NameTaken) -> String {
    let name = &taken.name;
    match taken.saved {
        true => format!(
            "“{name}” is already saved for every project, from another agent. Replace it with \
             this one, or keep it."
        ),
        false => format!(
            "Leviath already has an agent named “{name}”, changed or installed outside \
             PolyWright. Replace it with this one, or keep it."
        ),
    }
}

/// What the Use card says of `kind`, when the agent would lack
/// `problems` there.
pub(crate) fn lacks_words(kind: Option<&str>, problems: &[String]) -> String {
    let on = kind.map_or_else(|| "this project".to_owned(), |kind| format!("{kind} items"));
    format!("Not for {on}: {}.", problems.join("; "))
}

/// The section for an agent for every project `id`, whose copy is `copy`,
/// while `busy`. Returns what was asked.
pub(crate) fn show(ui: &mut Ui, id: &str, copy: &LeviathCopy, busy: bool) -> Option<Asked> {
    section(ui, busy, |ui| installed(ui, id, copy))
}

/// The section for the project agent `id`, which stands as `share` for
/// every project, on a page in `state`. Returns what was asked.
pub(crate) fn share(ui: &mut Ui, id: &str, share: &Share, state: &PageState) -> Option<Asked> {
    section(ui, state.leviath_busy, |ui| {
        if let Some(taken) = &state.taken {
            return ask_taken(ui, id, taken);
        }
        match share {
            Share::Unsaved { .. } => {
                words(ui, SAVE_INTRO, None);
                right_row(ui, |ui| save_button(ui, id, SAVE))
            }
            Share::Saved { copy, current } => saved(ui, id, copy, *current),
            Share::Cannot(why) => {
                words(ui, why, None);
                None
            }
        }
    })
}

/// The section labelled [`SECTION`], whose card is drawn by `inside`
/// unless `busy`.
fn section(
    ui: &mut Ui,
    busy: bool,
    inside: impl FnOnce(&mut Ui) -> Option<Asked>,
) -> Option<Asked> {
    section_label(ui, SECTION);
    ui.add_space(space::S8);
    let mut asked = None;
    card(ui, CardOpts::default(), |ui| {
        ui.spacing_mut().item_spacing.y = space::S8;
        if busy {
            return working(ui);
        }
        asked = inside(ui);
    });
    asked
}

/// The card while the worker is asked.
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

/// An agent for every project's card: where it comes from, and Remove for
/// one the user saved.
fn installed(ui: &mut Ui, id: &str, copy: &LeviathCopy) -> Option<Asked> {
    let note = match copy.preset {
        true => PRESET_NOTE,
        false => INSTALLED_NOTE,
    };
    words(ui, note, None);
    if !copy.saved {
        let p = colors(ui);
        ui.label(Text::Caption.color(NOT_OURS, p.text_tertiary));
        return None;
    }
    remove(ui, id, copy)
}

/// A saved project agent's card: where it was saved, then Remove and,
/// once it changed, Save again, in one row.
fn saved(ui: &mut Ui, id: &str, copy: &LeviathCopy, current: bool) -> Option<Asked> {
    words(ui, &saved_words(&copy.name), None);
    if !current {
        words(ui, CHANGED, Some(Tone::Warning));
    }
    right_row(ui, |ui| {
        let removed = remove_button(ui, id, copy);
        let saved = (!current)
            .then(|| save_button(ui, id, "Save again"))
            .flatten();
        removed.or(saved)
    })
}

/// A right-aligned row, its first button rightmost, drawn by `inside`.
fn right_row(ui: &mut Ui, inside: impl FnOnce(&mut Ui) -> Option<Asked>) -> Option<Asked> {
    let row = ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        inside(ui)
    });
    row.inner
}

/// A button labelled `label`, right-aligned, that saves the agent `id`.
fn save_button(ui: &mut Ui, id: &str, label: &str) -> Option<Asked> {
    let clicked = Button::secondary(label)
        .size(Size::Small)
        .show(ui)
        .clicked();
    clicked.then(|| {
        Asked::Send(AgentPageCommand::Save {
            agent: id.to_string(),
            replace: None,
        })
    })
}

/// Remove, right-aligned, after a confirmation.
fn remove(ui: &mut Ui, id: &str, copy: &LeviathCopy) -> Option<Asked> {
    right_row(ui, |ui| remove_button(ui, id, copy))
}

/// The Remove button, and its confirmation.
fn remove_button(ui: &mut Ui, id: &str, copy: &LeviathCopy) -> Option<Asked> {
    let label = match copy.preset {
        true => "Remove from every project",
        false => "Remove from Leviath",
    };
    let button = Button::secondary(label)
        .size(Size::Small)
        .name(format!("Remove {} from every project", copy.name))
        .show(ui);
    let title = format!("Remove “{}” from every project?", copy.name);
    let confirm = Confirm {
        title: &title,
        body: REMOVE_NOTE,
        confirm: "Remove",
        destructive: true,
    };
    let key = Id::unique(("polywright-leviath-remove", id));
    confirmed(ui, key, &button, confirm).then(|| {
        Asked::Send(AgentPageCommand::Uninstall {
            agent: id.to_string(),
            name: copy.name.clone(),
            digest: copy.digest.clone(),
        })
    })
}

/// The question when something else holds the name: Replace (after a
/// confirmation) or Keep it.
fn ask_taken(ui: &mut Ui, id: &str, taken: &NameTaken) -> Option<Asked> {
    words(ui, &taken_words(taken), Some(Tone::Warning));
    let mut asked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        let replace = Button::secondary("Replace it").size(Size::Small).show(ui);
        let title = format!("Replace “{}” for every project?", taken.name);
        let confirm = Confirm {
            title: &title,
            body: REPLACE_NOTE,
            confirm: "Replace",
            destructive: true,
        };
        let key = Id::unique(("polywright-leviath-replace", id));
        if confirmed(ui, key, &replace, confirm) {
            asked = Some(Asked::Send(AgentPageCommand::Save {
                agent: id.to_string(),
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

/// The section that hooks the agent for every project `id` up here: a Use
/// button for each way that fits, and what it would lack on the others,
/// while not `busy`. Returns what was asked.
pub(crate) fn fits(ui: &mut Ui, id: &str, fits: &[Fit], busy: bool) -> Option<Asked> {
    section_label(ui, USE_SECTION);
    ui.add_space(space::S8);
    let mut asked = None;
    card(ui, CardOpts::default(), |ui| {
        ui.spacing_mut().item_spacing.y = space::S8;
        if busy {
            return working(ui);
        }
        let (fitting, lacking): (Vec<&Fit>, Vec<&Fit>) =
            fits.iter().partition(|fit| fit.problems.is_empty());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            for fit in &fitting {
                let label = match &fit.kind {
                    Some(kind) => format!("Use for {kind} items"),
                    None => "Use in this project".to_owned(),
                };
                if Button::secondary(label)
                    .size(Size::Small)
                    .show(ui)
                    .clicked()
                {
                    asked = Some(Asked::Send(AgentPageCommand::Use {
                        agent: id.to_string(),
                        kind: fit.kind.clone(),
                    }));
                }
            }
        });
        if fitting.is_empty() {
            words(ui, FITS_NONE, None);
        }
        let p = colors(ui);
        for fit in lacking {
            let lacks = lacks_words(fit.kind.as_deref(), &fit.problems);
            ui.add(egui::Label::new(Text::Caption.color(lacks, p.text_tertiary)).wrap());
        }
    });
    asked
}
