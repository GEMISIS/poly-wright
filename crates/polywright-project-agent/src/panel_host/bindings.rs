//! A field bound to a constant the code no longer defines once
//! ([`BrokenBinding`]): the field can't be edited (its slice says why),
//! and its item carries a decision card with the ways to fix it: bind it
//! to one of the files that define the constant once, ask the Project
//! Agent to fix it, or unbind the field. Each is carried out only when the
//! user picks it; PolyWright never writes to a guessed place.

use std::sync::Arc;

use panel_spec::slice::{Actor, Origin};
use polywright_context::files::BrokenBinding;
use polywright_core::worker::{ConflictCard, Event, NoticeLevel, SettleOption};

use crate::service::Service;

/// How a binding's card id starts: `binding:<item>#<field>`.
pub(crate) const PREFIX: &str = "binding:";

/// How a choice that binds the constant to a file starts: `use:<path>`.
pub(crate) const USE: &str = "use:";

/// Ask the Project Agent to fix the binding.
pub(crate) const AGENT: &str = "agent";

/// Unbind the field.
pub(crate) const UNBIND: &str = "unbind";

/// Why a binding's card is open.
pub(crate) const WHY: &str = "PolyWright won't change a constant it can't find exactly once, so \
    the field can't be edited until its binding is fixed.";

/// The card `broken` shows.
pub(crate) fn card(broken: &BrokenBinding) -> ConflictCard {
    let option = |choice: String, label: String, loses: &str| SettleOption {
        choice,
        label,
        loses: loses.to_owned(),
    };
    let mut options: Vec<SettleOption> = broken
        .candidates
        .iter()
        .map(|path| {
            option(
                format!("{USE}{path}"),
                format!("Bind it to {} in {path}", broken.name),
                "Panel edits change that file's constant from now on.",
            )
        })
        .collect();
    options.push(option(
        AGENT.to_owned(),
        "Ask the Project Agent to fix it".to_owned(),
        "Nothing until the agent proposes a fix.",
    ));
    options.push(option(
        UNBIND.to_owned(),
        format!("Unbind {}", broken.field),
        "Editing the field no longer changes the code.",
    ));
    ConflictCard {
        id: format!("{PREFIX}{}#{}", broken.item, broken.field),
        item: broken.item.clone(),
        title: broken.reason(),
        why: WHY.to_owned(),
        options,
    }
}

impl Service {
    /// The broken bindings, as their items' decision cards.
    pub(crate) fn binding_cards(&self) -> Vec<ConflictCard> {
        self.model().broken_bindings().iter().map(card).collect()
    }

    /// The user chose `choice` for the binding card `id`.
    pub(crate) fn settle_binding(self: &Arc<Self>, id: &str, choice: &str) {
        let broken = self
            .model()
            .broken_bindings()
            .into_iter()
            .find(|broken| card(broken).id == id);
        let Some(broken) = broken else {
            return;
        };
        let rebind = |path: Option<&str>| {
            let origin = Origin::Panel {
                id: "binding".to_owned(),
            };
            self.model()
                .rebind(&broken.item, &broken.field, path, Actor::User, origin)
                .map(|_| ())
        };
        let outcome = match choice {
            UNBIND => rebind(None).map_err(|refusal| refusal.to_string()),
            AGENT => self.ask_binding_fix(&broken),
            _ => match choice.strip_prefix(USE) {
                Some(path) => rebind(Some(path)).map_err(|refusal| refusal.to_string()),
                None => Err(crate::resolve::model::NOT_A_CHOICE.to_owned()),
            },
        };
        if let Err(why) = outcome {
            self.emit(Event::Notice {
                level: NoticeLevel::Warning,
                text: why,
            });
        }
        self.emit_model();
    }

    /// Ask the Project Agent, in the open conversation, to fix `broken`.
    fn ask_binding_fix(self: &Arc<Self>, broken: &BrokenBinding) -> Result<(), String> {
        let Some(id) = self.state().current.clone() else {
            return Err(
                "Open a conversation before asking the Project Agent to fix a binding.".to_owned(),
            );
        };
        let candidates = match broken.candidates.is_empty() {
            true => "No file of the project defines it once.".to_owned(),
            false => format!(
                "Files that define it once: {}.",
                broken.candidates.join(", ")
            ),
        };
        let text = format!(
            "{}'s {} is bound to the constant {} in {}, but {}. {candidates} Please fix the \
             code or the binding so the field changes the constant again; never make the code \
             read PolyWright's own folder.",
            broken.item,
            broken.field,
            broken.name,
            broken.path,
            broken.reason()
        );
        self.send_message(&id, text, None, None);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
