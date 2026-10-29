//! A field bound to a constant the code no longer defines once
//! ([`BrokenBinding`]): the field can't be edited (its slice says why),
//! and its item carries a decision card
//! ([`polywright_core::worker::bindings::card`]) with the ways to fix it:
//! bind it to one of the files that define the constant once, ask the
//! Project Agent to fix it, or unbind the field. Each is carried out only
//! when the user picks it; PolyWright never writes to a guessed place.

use std::sync::Arc;

use panel_spec::slice::{Actor, Origin};
use polywright_context::files::BrokenBinding;
use polywright_core::worker::bindings::{AGENT, UNBIND, USE, card};
use polywright_core::worker::{ConflictCard, Event, NoticeLevel};

use crate::service::Service;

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
                .map_err(|refusal| refusal.to_string())
        };
        let outcome = match choice {
            UNBIND => rebind(None),
            AGENT => self.ask_binding_fix(&broken),
            _ => match choice.strip_prefix(USE) {
                Some(path) => rebind(Some(path)),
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
