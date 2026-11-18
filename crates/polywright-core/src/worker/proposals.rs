//! What the UI asks about panel proposals, and what it is told
//! ([`crate::panel_proposal`]).
//!
//! Every command here is a gesture of the user's: nothing about a proposal
//! starts on its own, and a proposal read back when the project opens only
//! lists itself ([`ProposalEvent::Listed`]). What the user writes to the
//! Panel Proposer goes as any message does
//! ([`super::Command::SendMessage`]), to the proposal's own conversation.

use crate::ConversationId;
use crate::conversation::Message;
use crate::panel_proposal::{PanelProposal, ProposalId};

/// A request about a panel proposal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProposalCommand {
    /// Propose a panel for what the user asked, before anything is built:
    /// the Panel Proposer starts on it at once, in a conversation of its
    /// own. Answers with [`ProposalEvent::Listed`], then
    /// [`ProposalEvent::Opened`].
    Start {
        /// What the user asked for, in their own words.
        words: String,
        /// The existing panel to rework, by id; `None` for a new panel.
        reworks: Option<String>,
    },
    /// Show a proposal: its conversation so far and its draft. Answers
    /// with [`ProposalEvent::Opened`]; starts nothing.
    Open(ProposalId),
    /// Build the proposal's panel from its approved draft ("Build it"):
    /// the panel designer starts from the draft, and the build reports in
    /// the conversation the panel was asked for in.
    Build(ProposalId),
    /// Set a proposal aside ("Not now"): it is kept, and its proposer
    /// stops working on it.
    Park(ProposalId),
    /// Throw a proposal away, with its conversation and its draft.
    Discard(ProposalId),
}

/// News about panel proposals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProposalEvent {
    /// Every proposal the project keeps, oldest first: sent when the
    /// project opens and whenever one changes.
    Listed(Vec<PanelProposal>),
    /// A proposal is open, with its conversation so far.
    Opened {
        /// The proposal.
        proposal: ProposalId,
        /// Its conversation with the Panel Proposer.
        conversation: ConversationId,
        /// That conversation's messages, oldest first.
        messages: Vec<Message>,
        /// Its draft spec's text as last checked, when it has one.
        draft: Option<String>,
    },
    /// A proposal's draft passed the check: its spec, to draw.
    Drafted {
        /// The proposal.
        proposal: ProposalId,
        /// Which draft this is, 1 for the first.
        revision: u32,
        /// The spec's text.
        spec: String,
    },
}
