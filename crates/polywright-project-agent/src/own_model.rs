//! The models PolyWright's own work runs on, and what the Project Agent's
//! model can do.
//!
//! PolyWright's own turns (the Project Agent's chat, the setup interview, a
//! look at a panel) run on a role's ranked list ([`roles`]): the model the
//! user picked first when they picked one, then the role's models that a
//! configured provider serves, best first ([`role_models`]). The turn's
//! `model` is the list's head; its `models` the whole list.

use polywright_core::capability::resolve::bare_id;
use polywright_core::capability::roles::{self, Role};
use polywright_core::capability::{self, ContentNeed, ModelInfo, can_browse};
use polywright_core::settings::UserSettings;

use crate::capabilities::{NO_SPECIALIST_CAN, uncovered};
use crate::service::Service;
use crate::specialists::describe_needs;

/// The models a turn of `role` runs on, best first: `asked` (the model the
/// user picked) first, then the role's models that some configured model
/// of `models` serves, and that can browse when `browse`. With none of the
/// role's models served, the other roles' models that are, in the table's
/// order; with none of those either, or no catalog read yet, the role's
/// whole list.
pub(crate) fn role_models(
    asked: Option<&str>,
    role: Role,
    models: Option<&[ModelInfo]>,
    browse: bool,
) -> Vec<String> {
    let table = roles::table();
    let listed = table.names(role);
    let served = |id: &String| {
        models.is_none_or(|models| {
            models.iter().any(|model| {
                model.configured && bare_id(&model.model) == id && (!browse || can_browse(model))
            })
        })
    };
    let mut kept: Vec<String> = listed.iter().filter(|id| served(id)).cloned().collect();
    if kept.is_empty() {
        kept = Role::ALL
            .into_iter()
            .flat_map(|other| table.names(other))
            .filter(|id| served(id))
            .collect();
    }
    if kept.is_empty() {
        kept = listed;
    }
    let mut chosen: Vec<String> = asked.map(str::to_string).into_iter().collect();
    for id in kept {
        if !chosen.iter().any(|named| bare_id(named) == id) {
            chosen.push(id);
        }
    }
    chosen
}

/// The first of `names` that a configured model of `models` serves, else
/// the first of them.
pub(crate) fn effective_head(names: &[String], models: &[ModelInfo]) -> String {
    let served = |name: &&String| {
        models
            .iter()
            .any(|model| model.configured && bare_id(&model.model) == bare_id(name))
    };
    names
        .iter()
        .find(served)
        .or(names.first())
        .cloned()
        .unwrap_or_default()
}

impl Service {
    /// The models the Project Agent's chat runs on: the user's pick, then
    /// the open role's models a configured provider serves, as Leviath was
    /// last read ([`role_models`]).
    pub(crate) fn chat_models(&self, settings: &UserSettings) -> Vec<String> {
        self.turn_models(settings, Role::Open)
    }

    /// The models a turn of PolyWright's own on `role` runs on: the user's
    /// pick, then the role's models a configured provider serves, as Leviath
    /// was last read ([`role_models`]).
    pub(crate) fn turn_models(&self, settings: &UserSettings, role: Role) -> Vec<String> {
        let snapshot = self.cached_snapshot();
        let models = snapshot.as_ref().map(|snapshot| snapshot.0.as_slice());
        role_models(settings.model_override(), role, models, false)
    }

    /// The models a media reader runs on, best first: `head`, the model the
    /// catalog lookup picked for `need`, then the vision role's models that
    /// a configured model reading `need`'s type serves, as Leviath was last
    /// read.
    pub(crate) fn reader_models(&self, head: String, need: &ContentNeed) -> Vec<String> {
        let snapshot = self.cached_snapshot();
        let models = snapshot.as_ref().map_or(&[][..], |snapshot| &snapshot.0);
        let mut chosen = vec![head];
        for id in roles::table().names(Role::Vision) {
            let reads = models.iter().any(|model| {
                model.configured
                    && bare_id(&model.model) == id
                    && capability::handles(model, std::slice::from_ref(need))
            });
            if reads && !chosen.iter().any(|named| bare_id(named) == id) {
                chosen.push(id);
            }
        }
        chosen
    }

    /// Whether the model the Project Agent runs on (the head of its chat
    /// list that `models` serves, [`effective_head`]) handles `needs`, in
    /// words for the Project Agent: what it can't handle is never the
    /// Project Agent's to do, so the words name the project specialists
    /// whose models can, or say to propose one.
    pub(crate) fn own_words(&self, needs: &[ContentNeed], models: &[ModelInfo]) -> String {
        let chat = self.chat_models(&self.user_settings());
        let head = effective_head(&chat, models);
        let own: Vec<&ModelInfo> = models
            .iter()
            .filter(|model| model.configured && bare_id(&model.model) == bare_id(&head))
            .collect();
        let unhandled: Vec<ContentNeed> = needs
            .iter()
            .filter(|need| {
                !own.iter()
                    .any(|model| capability::handles(model, std::slice::from_ref(need)))
            })
            .cloned()
            .collect();
        if unhandled.is_empty() {
            return format!(
                "{head}, which the Project Agent runs on, can {}.",
                describe_needs(needs)
            );
        }
        let able: Vec<String> = self
            .project_specialists()
            .into_iter()
            .filter(|specialist| uncovered(&specialist.graph, &unhandled, models).is_empty())
            .map(|specialist| format!("{} (\"{}\")", specialist.name, specialist.id))
            .collect();
        let next = match able.is_empty() {
            true => NO_SPECIALIST_CAN.to_string(),
            false => format!(
                "Dispatch a project specialist that can: {}.",
                able.join(", ")
            ),
        };
        format!(
            "{head}, which the Project Agent runs on, can't {}, so never do that step yourself \
             or hand it to a specialist that runs on it alone. {next}",
            describe_needs(&unhandled)
        )
    }
}

#[cfg(test)]
mod tests;
