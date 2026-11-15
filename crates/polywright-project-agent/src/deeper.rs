//! Cached model catalog and setup interview model selection.

use std::sync::{Arc, PoisonError};

use polywright_backend::TurnRequest;
use polywright_core::ConversationId;
use polywright_core::capability::roles::Role;
use polywright_core::settings::UserSettings;

use crate::capabilities::Snapshot;
use crate::own_model::role_models;
use crate::service::Service;

impl Service {
    /// What Leviath reported the last time it was read, if it has been.
    pub(crate) fn cached_snapshot(&self) -> Option<Arc<Snapshot>> {
        self.known_models
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Keep `snapshot` as what Leviath reported last.
    pub(crate) fn keep_snapshot(&self, snapshot: &Snapshot) {
        *self
            .known_models
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(snapshot.clone()));
    }

    /// Run the setup interview `id`'s turn `request` on the models chosen
    /// for the interview ([`Service::interview_models`]): its work is
    /// clarifying what the user wants.
    pub(crate) fn interview(&self, id: &ConversationId, request: &mut TurnRequest) {
        request.models = self.interview_models(id, &self.user_settings());
    }

    /// The models the setup interview `id` runs on, best first, chosen at
    /// its first turn and kept, so an interview never changes model part
    /// way through: the model the user picked, then the open role's models
    /// that a provider Leviath (as last read, or read now when it hasn't
    /// been) has set up serves, taking tools with room to browse
    /// ([`role_models`]). A list made while Leviath can't be read (the
    /// role's whole list) is not kept, so the next turn reads it again.
    pub(crate) fn interview_models(
        &self,
        id: &ConversationId,
        settings: &UserSettings,
    ) -> Vec<String> {
        self.kept_models(id, settings, Role::Open)
    }

    /// The models the conversation `id` runs on, best first, when it runs
    /// on `role`'s rather than the chat's (the setup interview on the open
    /// role's, a panel proposal on the design role's): chosen at its first
    /// turn and kept, as [`Service::interview_models`] says.
    pub(crate) fn kept_models(
        &self,
        id: &ConversationId,
        settings: &UserSettings,
        role: Role,
    ) -> Vec<String> {
        if let Some(chosen) = self.state().interview_models.get(id) {
            return chosen.clone();
        }
        let known = self.models_known();
        let models = known.as_ref().map(|snapshot| snapshot.0.as_slice());
        let chosen = role_models(settings.model_override(), role, models, true);
        if known.is_some() {
            let mut state = self.state();
            state.interview_models.insert(id.clone(), chosen.clone());
        }
        chosen
    }

    /// What Leviath reported last, or, when it hasn't been read yet, what
    /// it reports now; `None` when it can't be read.
    pub(crate) fn models_known(&self) -> Option<Arc<Snapshot>> {
        self.cached_snapshot()
            .or_else(|| self.snapshot().ok().map(Arc::new))
    }
}

#[cfg(test)]
mod tests;
