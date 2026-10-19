//! Workspace generation: the Project Agent's first turn in a project the
//! Project Creator just set up.
//!
//! When the interview ends, the fresh Project Agent conversation is given
//! [`GENERATE`] as its first input: ahead of anything the user sent while the
//! project was being set up, and without a message in the transcript, since
//! it is PolyWright asking, not the user. The step's progress row already
//! tells the user what is happening, and the agent's reply says what it
//! added. Views the agent proposes during that one turn are accepted at once,
//! because the user approved the project they are part of; from the next
//! turn on, views wait for the user again unless they chose Autonomous. When
//! the turn ends, however it ends, [`CreationStep::Panels`] is reported and
//! then [`Event::CreationFinished`], so the project always opens.

use polywright_backend::ReasonerError;
use polywright_core::ConversationId;
use polywright_core::worker::{CreationStep, Event, StepState};

use crate::conversation::Conversation;
use crate::service::Service;
use crate::turn::{End, conversation};

/// What the Project Agent is asked on its first turn in a new project.
pub(crate) const GENERATE: &str = "PolyWright has just set this project up with the user, and \
    its workspace has no panels yet. Propose 2-4 starting panels that fit this project, each with \
    propose_view: the views the user will actually reach for while building this product, such as \
    its roadmap, its architecture, its open questions or how its tests stand, filled in with what \
    you know about it. Read the project first if you need to. The user approved the project, so \
    these panels are added to the workspace straight away. Don't ask the user anything or \
    dispatch specialists for this. When the panels are in, say in a sentence or two what you \
    added and what the user might do next.";

/// The Panels step's failure when the model could not be used.
pub(crate) const NEEDS_MODEL: &str =
    "Connect a model so the Project Agent can make the starting panels.";

/// The Panels step's failure when the model call failed otherwise.
pub(crate) const GENERATION_FAILED: &str =
    "The Project Agent couldn't make the starting panels. You can ask it for some any time.";

/// The Panels step's failure when the user stopped the turn first.
pub(crate) const PANELS_STOPPED: &str =
    "Stopped before any panels were made. You can ask the Project Agent for some any time.";

/// The Panels step's failure when the turn ended without a panel.
pub(crate) const NO_PANELS: &str =
    "The Project Agent didn't add any panels. You can ask it for some any time.";

/// A conversation's workspace generation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Generation {
    /// Whether its turn has started.
    pub(crate) running: bool,
    /// The ids of the panels it has added so far, in order.
    pub(crate) panels: Vec<String>,
}

impl Service {
    /// The instruction for `conversation`'s next turn when that turn is its
    /// workspace generation, which is now running; `None` otherwise.
    pub(crate) fn start_generation(&self, conversation: &mut Conversation) -> Option<String> {
        match &mut conversation.generation {
            Some(generation) if !generation.running => {
                generation.running = true;
                self.progress(CreationStep::Panels, StepState::Running, None);
                Some(GENERATE.to_string())
            }
            _ => None,
        }
    }

    /// Whether the conversation `id` is running its workspace generation.
    pub(crate) fn generating(&self, id: &ConversationId) -> bool {
        conversation(&mut self.state(), id)
            .generation
            .as_ref()
            .is_some_and(|generation| generation.running)
    }

    /// Count the view `view` as one of the generation's panels.
    pub(crate) fn generated_panel(&self, id: &ConversationId, view: &str) {
        let mut state = self.state();
        let generation = conversation(&mut state, id).generation.iter_mut();
        generation.for_each(|generation| {
            generation.panels.retain(|known| known != view);
            generation.panels.push(view.to_string());
        });
    }

    /// Report how the generation in `id` ended, then that setting the project
    /// up is over.
    pub(crate) fn finish_generation(
        &self,
        id: &ConversationId,
        state: StepState,
        detail: Option<String>,
    ) {
        self.progress(CreationStep::Panels, state, detail);
        self.emit(Event::CreationFinished {
            conversation: id.clone(),
        });
    }
}

/// When `conversation`'s turn was its workspace generation, end it and say
/// how the Panels step ended, with its detail.
pub(crate) fn generation_outcome(
    conversation: &mut Conversation,
    end: &End,
) -> Option<(StepState, Option<String>)> {
    let generation = conversation
        .generation
        .take_if(|generation| generation.running)?;
    Some(match (generation.panels.len(), end) {
        (0, End::Failed(error)) => (
            StepState::Failed(failure(error).to_string()),
            Some(error.to_string()),
        ),
        (0, End::Cancelled) => (StepState::Failed(PANELS_STOPPED.to_string()), None),
        (0, _) => (StepState::Failed(NO_PANELS.to_string()), None),
        (count, _) => (StepState::Done, Some(panels_label(count))),
    })
}

/// Why the Panels step failed, in plain words, for a model error.
fn failure(error: &ReasonerError) -> &'static str {
    match error {
        ReasonerError::NoCredentials(_) | ReasonerError::Unauthorized(_) => NEEDS_MODEL,
        ReasonerError::RateLimited(_)
        | ReasonerError::Transport(_)
        | ReasonerError::Protocol(_) => GENERATION_FAILED,
    }
}

/// "1 panel", "3 panels".
pub(crate) fn panels_label(count: usize) -> String {
    match count {
        1 => "1 panel".to_string(),
        count => format!("{count} panels"),
    }
}

#[cfg(test)]
mod tests;
