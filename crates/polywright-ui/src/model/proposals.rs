//! The project's panel proposals, as the worker last listed them
//! ([`polywright_core::panel_proposal`]).

use polywright_core::panel_proposal::PanelProposal;
use polywright_core::worker::ProposalEvent;

/// The panel proposals the project keeps.
#[derive(Debug, Default)]
pub(crate) struct Proposals {
    /// Every proposal, oldest first.
    pub(crate) listed: Vec<PanelProposal>,
}

impl Proposals {
    /// Apply news about the proposals.
    pub(crate) fn apply(&mut self, event: ProposalEvent) {
        match event {
            ProposalEvent::Listed(proposals) => self.listed = proposals,
            // A proposal's conversation and its draft are its window's.
            ProposalEvent::Opened { .. } | ProposalEvent::Drafted { .. } => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use polywright_core::ConversationId;
    use polywright_core::panel_proposal::{ProposalId, ProposalState};

    use super::*;

    fn proposal(id: &str, state: ProposalState) -> PanelProposal {
        PanelProposal {
            id: ProposalId(id.to_owned()),
            words: "a gameplay panel".to_owned(),
            reworks: None,
            origin: None,
            conversation: ConversationId(format!("conv_{id}")),
            brief: None,
            draft: None,
            state,
            at: chrono::Utc::now(),
        }
    }

    #[test]
    fn the_proposals_are_those_last_listed() {
        let mut proposals = Proposals::default();
        let (open, parked) = (
            proposal("pp_a", ProposalState::Open),
            proposal("pp_b", ProposalState::Parked),
        );
        proposals.apply(ProposalEvent::Listed(vec![open.clone(), parked.clone()]));
        assert_eq!(proposals.listed, [open.clone(), parked]);
        // A proposal's conversation and draft change no list.
        proposals.apply(ProposalEvent::Opened {
            proposal: open.id.clone(),
            conversation: open.conversation.clone(),
            messages: Vec::new(),
            draft: None,
        });
        proposals.apply(ProposalEvent::Drafted {
            proposal: open.id.clone(),
            revision: 1,
            spec: "panel_id: a".to_owned(),
        });
        assert_eq!(proposals.listed.len(), 2);
        // Listed again, the list is the new one.
        proposals.apply(ProposalEvent::Listed(Vec::new()));
        assert!(proposals.listed.is_empty());
        // They reach the model as any event does, and sending a proposal's
        // command leaves nothing pending.
        let mut model = crate::model::Model::default();
        let event = ProposalEvent::Listed(vec![open.clone()]);
        model.apply(polywright_core::Event::Proposal(event), 0.0);
        assert_eq!(model.proposals.listed, std::slice::from_ref(&open));
        let park = polywright_core::worker::ProposalCommand::Park(open.id);
        model.sent(&polywright_core::Command::Proposal(park));
        assert!(model.workspace.pending.is_empty());
    }
}
