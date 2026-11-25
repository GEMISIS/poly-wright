//! What is left of the retired way of making panels, and what stands in
//! for it.
//!
//! Panels are arrangements ([`crate::arrangements`]): the Project Agent
//! writes one with `set_panel`, the panel builder arranges one from a
//! request ([`crate::panel_build`]), and every kind has one of its own.
//! The way before that is deleted: the proposal window and its Panel
//! Proposer, setting a project up through its jobs to a gap review, the
//! offer to update the panels for a new agent, and the panel designer.
//!
//! | What a person or the Project Agent does | What happens |
//! |---|---|
//! | accepts a new project's proposal | each kind gets its own panel ([`Service::own_panels`]); no jobs are worked out, no designer runs, nothing is reviewed |
//! | dispatches the panel designer (an older conversation) | refused: there is no such specialist |
//! | opens a project that kept proposals | they stay on disk, unread; none is listed |
//!
//! Continuing a setup an older build began through its jobs makes each
//! kind's own panel too.

use std::sync::Arc;

use polywright_core::ConversationId;
use polywright_core::conversation::{MessageContent, NoticeTone, Role};
use polywright_core::creation::CreationRecord;
use polywright_core::kind::KindCatalog;
use polywright_core::worker::{CreationStep, StepState};

use crate::generate::panels_label;
use crate::service::Service;
use crate::turn::conversation;

/// The Panels step's failure when a kind's own panel could not be made.
pub(crate) const OWN_PANELS_FAILED: &str = "Some kinds have no panel of their own yet. Ask the \
    Project Agent for a panel of the kind once what kept it is fixed.";

impl Service {
    /// The panels of the setup whose Project Agent conversation is `id`:
    /// each of the project's own kinds gets the panel every kind has (a
    /// list of its items beside the picked one), with no agent run. Then
    /// the Panels step is said and setting up carries on to its end.
    ///
    /// It happens once, when the interview has ended (the kinds are the
    /// ones the user accepted): for any other conversation, or a setup
    /// whose panels are over, nothing. It waits, and says so, while an
    /// agent is still being designed or its design waits for the user's
    /// answer, and while the scaffold's files are being settled
    /// ([`crate::scaffold_wait`]): whatever ends that wait calls it again.
    /// In a setup read back as the project
    /// opened it is withheld, since making panels writes into the project
    /// and opening one is no gesture: the user's continue makes them
    /// ([`crate::setup_pause`]).
    ///
    /// A kind whose panel could not be made is named with why, on the
    /// step and in the conversation; the others are made all the same.
    /// The step says how many kinds have their panel, whether it was made
    /// here or was there already (made as the kind was saved).
    pub(crate) fn own_panels(self: &Arc<Self>, id: &ConversationId) {
        let waits = |record: &CreationRecord| {
            let over = record.finished || record.settled(CreationStep::Panels);
            !over && record.agent.as_ref() == Some(id)
        };
        let Some(record) = self.creation_record().filter(waits) else {
            return;
        };
        // Held, it starts nothing, so it says no pause either.
        if let Some(why) = self.panels_held(&record) {
            return self.say_panels_held(&record, why);
        }
        if self.withhold() {
            return;
        }
        let kinds = self.store.load_kinds().unwrap_or_default();
        let own = kinds
            .iter()
            .filter(|kind| !KindCatalog::is_core(kind.id.as_str()));
        let (mut have, mut failed) = (0, Vec::new());
        for kind in own {
            match self.automatic_panel(kind.id.as_str()) {
                Ok(_) => have += 1,
                Err(why) => failed.push(format!("{}: {why}", kind.id)),
            }
        }
        if failed.is_empty() {
            let detail = Some(panels_label(have));
            return self.finish_generation(id, StepState::Done, detail);
        }
        let problems = failed.join("\n- ");
        {
            let text = format!(
                "These kinds have no panel of their own yet:\n- {problems}\nAsk the Project \
                 Agent for a panel of the kind once that is fixed.",
            );
            let mut state = self.state();
            let conversation = conversation(&mut state, id);
            let tone = NoticeTone::Warning;
            let notice = MessageContent::Notice { text, tone };
            self.post(id, conversation, Role::System, notice);
        }
        let state = StepState::Failed(OWN_PANELS_FAILED.to_owned());
        self.finish_generation(id, state, Some(failed.join("; ")));
    }
}

#[cfg(test)]
mod tests;
