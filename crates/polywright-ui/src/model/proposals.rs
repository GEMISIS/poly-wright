//! The project's panel proposals, as the worker last listed them, and the
//! one whose window is open, with its own conversation and its draft
//! ([`polywright_core::panel_proposal`]).
//!
//! A proposal's conversation is beside the project's, never in its place:
//! the window holds it here, and the events about it are told apart from
//! the open conversation's by its id ([`Proposals::talk`]).

use polywright_core::ConversationId;
use polywright_core::conversation::ConversationKind;
use polywright_core::panel_proposal::{PanelProposal, ProposalId, ProposalState};
use polywright_core::worker::ProposalEvent;

use super::conversation::Conversation;

/// The panel proposals the project keeps.
#[derive(Debug, Default)]
pub(crate) struct Proposals {
    /// Every proposal, oldest first.
    pub(crate) listed: Vec<PanelProposal>,
    /// The one whose window is open.
    pub(crate) open: Option<OpenProposal>,
}

/// The proposal whose window is open.
#[derive(Debug)]
pub(crate) struct OpenProposal {
    /// The proposal.
    pub(crate) id: ProposalId,
    /// Its conversation with the Panel Proposer.
    pub(crate) conversation: Conversation,
    /// That conversation's id.
    pub(crate) talk: ConversationId,
    /// Its draft spec as last checked, when it has one.
    pub(crate) draft: Option<String>,
    /// How many times its draft changed since the window opened: a view
    /// made from an earlier one is made again.
    pub(crate) drafts: u64,
}

impl Proposals {
    /// Apply news about the proposals.
    pub(crate) fn apply(&mut self, event: ProposalEvent) {
        match event {
            ProposalEvent::Listed(proposals) => {
                self.listed = proposals;
                // One thrown away elsewhere has no window.
                let kept = |open: &OpenProposal| self.listed.iter().any(|kept| kept.id == open.id);
                if !self.open.as_ref().is_some_and(kept) {
                    self.open = None;
                }
            }
            ProposalEvent::Opened {
                proposal,
                conversation,
                messages,
                draft,
            } => {
                let mut talk = Conversation::default();
                talk.opened(
                    conversation.clone(),
                    messages,
                    ConversationKind::PanelProposal,
                );
                self.open = Some(OpenProposal {
                    id: proposal,
                    conversation: talk,
                    talk: conversation,
                    draft,
                    drafts: 1,
                });
            }
            ProposalEvent::Drafted { proposal, spec, .. } => {
                if let Some(open) = self.open.as_mut().filter(|open| open.id == proposal) {
                    open.draft = Some(spec);
                    open.drafts += 1;
                }
            }
        }
    }

    /// The proposal `id`, when the project still keeps it.
    pub(crate) fn get(&self, id: &ProposalId) -> Option<&PanelProposal> {
        self.listed.iter().find(|proposal| proposal.id == *id)
    }

    /// The proposals being discussed whose window is not open: each waits
    /// for the user to come back to it.
    pub(crate) fn waiting(&self) -> impl Iterator<Item = &PanelProposal> {
        let open = self.open.as_ref().map(|open| &open.id);
        self.listed.iter().filter(move |proposal| {
            proposal.state == ProposalState::Open && Some(&proposal.id) != open
        })
    }

    /// The open proposal's conversation, when `conversation` is its id.
    pub(crate) fn talk(&mut self, conversation: &ConversationId) -> Option<&mut Conversation> {
        self.open
            .as_mut()
            .filter(|open| open.talk == *conversation)
            .map(|open| &mut open.conversation)
    }
}

#[cfg(test)]
pub(crate) mod tests;
