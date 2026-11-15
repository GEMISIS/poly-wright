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
    /// Whether the window moved to this proposal by itself, when the one
    /// it showed left its set (built, or removed): its draft is still to
    /// be asked for.
    pub(crate) moved: bool,
}

impl Proposals {
    /// Apply news about the proposals.
    pub(crate) fn apply(&mut self, event: ProposalEvent) {
        match event {
            ProposalEvent::Listed(proposals) => {
                self.listed = proposals;
                let Some(open) = self.open.as_mut() else {
                    return;
                };
                if self.listed.iter().any(|kept| kept.id == open.id) {
                    return;
                }
                // The one shown is gone. Another panel of its set takes
                // its place, with the same conversation; one thrown away
                // or built with none left has no window.
                let talk = &open.talk;
                let next = self.listed.iter().find(|kept| kept.conversation == *talk);
                match next {
                    Some(next) => {
                        open.id = next.id.clone();
                        open.draft = None;
                        open.drafts += 1;
                        open.moved = true;
                    }
                    None => self.open = None,
                }
            }
            ProposalEvent::Opened {
                proposal,
                conversation,
                messages,
                draft,
            } => {
                // Another panel of the set that is open: the conversation
                // goes on as it is, a turn under way included.
                let same = |open: &&mut OpenProposal| open.talk == conversation;
                if let Some(open) = self.open.as_mut().filter(same) {
                    open.id = proposal;
                    open.draft = draft;
                    open.drafts += 1;
                    open.moved = false;
                    return;
                }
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
                    moved: false,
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
    /// A set waits as one, by its first panel.
    pub(crate) fn waiting(&self) -> impl Iterator<Item = &PanelProposal> {
        let open = self.open.as_ref().map(|open| &open.talk);
        self.listed
            .iter()
            .enumerate()
            .filter(move |(at, proposal)| {
                let talk = &proposal.conversation;
                let first = !self.listed[..*at]
                    .iter()
                    .any(|before| before.conversation == *talk);
                proposal.state == ProposalState::Open && Some(talk) != open && first
            })
            .map(|(_, proposal)| proposal)
    }

    /// The proposals discussed in the conversation `talk`, oldest first:
    /// one, or a set's panels.
    pub(crate) fn members(&self, talk: &ConversationId) -> Vec<&PanelProposal> {
        let listed = self.listed.iter();
        listed
            .filter(|proposal| proposal.conversation == *talk)
            .collect()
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
