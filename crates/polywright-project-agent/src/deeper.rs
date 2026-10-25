//! Cached model catalog and setup interview model selection.

use std::sync::{Arc, PoisonError};

use polywright_backend::TurnRequest;
use polywright_core::ConversationId;
use polywright_core::capability::can_browse;
use polywright_core::capability::resolve::{MUSE_SPARK, MUSE_WONDER, bare_id};
use polywright_core::settings::UserSettings;

use crate::capabilities::Snapshot;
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

    /// Run the setup interview `id`'s turn `request` on the model chosen
    /// for the interview ([`Service::interview_model`]): its work is
    /// clarifying what the user wants. What the model reads is asked of
    /// that model.
    pub(crate) fn interview(&self, id: &ConversationId, request: &mut TurnRequest) {
        let model = self.interview_model(id, &self.user_settings());
        if model == request.model {
            return;
        }
        if !request.input_types.is_empty() {
            request.input_types = self.model_inputs(&model);
        }
        request.model = model;
    }

    /// The model the setup interview `id` runs on, chosen at its first turn
    /// and kept, so an interview never changes model part way through:
    /// Muse Wonder when the user keeps Muse Spark and Leviath (as last read, or read now when it hasn't
    /// been) has Muse Wonder set up, taking tools with room to
    /// browse. Otherwise the user's model, quietly.
    pub(crate) fn interview_model(&self, id: &ConversationId, settings: &UserSettings) -> String {
        if let Some(chosen) = self.state().interview_models.get(id) {
            return chosen.clone();
        }
        let deeper = bare_id(&settings.model) == MUSE_SPARK;
        let wonder = deeper
            && self.models_known().is_some_and(|snapshot| {
                snapshot.0.iter().any(|model| {
                    model.configured && bare_id(&model.model) == MUSE_WONDER && can_browse(model)
                })
            });
        let chosen = match wonder {
            true => MUSE_WONDER.to_string(),
            false => settings.model.clone(),
        };
        let mut state = self.state();
        state.interview_models.insert(id.clone(), chosen.clone());
        chosen
    }

    /// What Leviath reported last, or, when it hasn't been read yet, what
    /// it reports now; `None` when it can't be read.
    fn models_known(&self) -> Option<Arc<Snapshot>> {
        self.cached_snapshot()
            .or_else(|| self.snapshot().ok().map(Arc::new))
    }
}

#[cfg(test)]
mod tests;
