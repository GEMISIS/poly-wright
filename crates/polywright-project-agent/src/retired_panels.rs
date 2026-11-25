//! What is left of the retired way of making panels, and what stands in
//! for it.
//!
//! Panels are arrangements ([`crate::arrangements`]): the Project Agent
//! writes one with `set_panel`, the panel builder arranges one from a
//! request ([`crate::panel_build`]), and every kind has one of its own.
//! The way before that is retired: the proposal window and its Panel
//! Proposer ([`crate::proposals`]), the panel designer
//! ([`crate::designer`], [`crate::generate`]), setting a project up
//! through its jobs to a gap review ([`crate::setup_flow`],
//! [`crate::gaps`]), and the offer to update the panels for a new agent.
//!
//! Its code is still here, and is deleted in order after this. Until then
//! one switch decides whether any of it runs
//! ([`Service::legacy_panels`], the catalog's
//! [`legacy_panels`](polywright_backend::AgentCatalog::legacy_panels)),
//! and no catalog PolyWright ships turns it on. With it off:
//!
//! | What a person or the Project Agent does | What happens |
//! |---|---|
//! | accepts a new project's proposal | each kind gets its own panel ([`Service::own_panels`]); no jobs are worked out, no designer runs, nothing is reviewed |
//! | dispatches or follows up the panel designer | refused, with what to call ([`DESIGNER_GONE`]) |
//! | sends a proposal command (a build of PolyWright that still could) | refused, with what to do ([`PROPOSALS_GONE`]) |
//! | opens a project that kept proposals | they stay on disk, unread; none is listed |
//! | saves an agent after the project's jobs were worked out | no offer to update the panels |
//!
//! The Project Agent's own tools no longer include `propose_panel` or
//! `edit_panel` ([`polywright_agents`]), so a call to either is an unknown
//! tool.

use std::sync::Arc;

use polywright_core::ConversationId;
use polywright_core::conversation::{MessageContent, NoticeTone, Role};
use polywright_core::creation::CreationRecord;
use polywright_core::kind::KindCatalog;
use polywright_core::worker::{CreationStep, NoticeLevel, StepState, Subject};

use crate::generate::panels_label;
use crate::service::Service;
use crate::turn::conversation;

/// Why a dispatch of the panel designer is refused.
pub(crate) const DESIGNER_GONE: &str = "The panel designer is no longer dispatched: panels are \
    arrangements now. To make a panel, or to change what one shows, call set_panel: write the \
    arrangement, or give a `request` (and `panel`, the id of the one to change) for the panel \
    builder. Nothing was started.";

/// What a proposal command is told.
pub(crate) const PROPOSALS_GONE: &str = "Panel proposals are no longer part of PolyWright. Ask \
    for a panel with New panel, or in the chat: it is arranged from your words and shows there \
    when it is made.";

/// The Panels step's failure when a kind's own panel could not be made.
pub(crate) const OWN_PANELS_FAILED: &str = "Some kinds have no panel of their own yet. Ask the \
    Project Agent for a panel of the kind once what kept it is fixed.";

impl Service {
    /// Whether the retired way of making panels still runs. See the
    /// module docs.
    pub(crate) fn legacy_panels(&self) -> bool {
        self.catalog.legacy_panels
    }

    /// A proposal command came: say that proposals are gone, and what
    /// to do instead, where the user is.
    pub(crate) fn proposals_gone(&self) {
        let current = self.state().current.clone().unwrap_or_default();
        let subject = Subject::Conversation(current);
        self.refuse_with(NoticeLevel::Warning, subject, PROPOSALS_GONE.to_owned());
    }

    /// The panels of the setup whose Project Agent conversation is `id`:
    /// each of the project's own kinds gets the panel every kind has (a
    /// list of its items beside the picked one), with no agent run. Then
    /// the Panels step is said and setting up carries on to its end.
    ///
    /// It happens once, when the interview has ended (the kinds are the
    /// ones the user accepted): for any other conversation, or a setup
    /// whose panels are over, nothing. In a setup read back as the project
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
        if self.with_record(waits) != Some(true) || self.withhold() {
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
