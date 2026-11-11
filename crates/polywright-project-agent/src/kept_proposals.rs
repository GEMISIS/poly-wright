//! Proposed agents kept with the project until the user answers them.
//!
//! A design the user's autonomy setting does not let the Project Agent
//! save is proposed ([`Service::propose`]): it waits, as a card, for the
//! user to accept or decline it. The agent creator's run is over by then:
//! its task ended when it handed the design back, so nothing in Leviath
//! waits with it. The proposal is kept in [`PROPOSALS_FILE`] as it is made
//! and taken out when it is answered, so closing PolyWright no longer
//! throws the design away: reopening the project takes each one back
//! ([`Service::restore_proposals`], with the tasks left running) and shows
//! it again, under its same id, once the conversation is open
//! ([`Service::show_proposals`]). Showing it starts nothing.
//!
//! In live run 8 (2026-11-11) four agents of a new project were designed,
//! at $0.42 to $0.75 each, and waited for the user's OK; PolyWright closed,
//! and reopening marked each "PolyWright closed before you answered its
//! proposal", so Try again paid for every design a second time. An agent
//! asked for in the conversation was lost the same way, without a word.
//!
//! A kept proposal is read back as the crate's other ledgers are
//! ([`crate::ledger`]): a file that can't be read (changed by hand, cut
//! short, from a newer build) is set aside and the user is told its
//! designs aren't proposed again, so setting up's agents among them say
//! they could not be made, with Try again. One whose agent the project has
//! saved meanwhile is let go, saying so: accepting it would write over that
//! agent.

use std::collections::BTreeMap;
use std::path::Path;

use polywright_backend::tools::ProposedAgent;
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::worker::Event;
use polywright_core::{ConversationId, SpecialistProposalId};
use serde::{Deserialize, Serialize};

use crate::ledger::Ledger;
use crate::service::Service;
use crate::specialists::Proposed;
use crate::tasks::{After, Caller};

/// Where the proposals waiting for the user are kept, relative to
/// `.polywright/`.
pub(crate) const PROPOSALS_FILE: &str = "local/proposals.json";

/// What the user is told when the kept proposals can't be read back.
pub(crate) const UNREAD: &str = "The agent designs that waited for your answer couldn't be read \
    back, so they aren't proposed again. Ask the Project Agent for any you still want.";

/// A proposal as it is kept: everything answering it needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct KeptProposal {
    /// The conversation that asked for it.
    conversation: ConversationId,
    /// The call that asked for it, answered once it was proposed.
    call: String,
    /// For an agent setting the project up designs, its brief.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    starting: Option<ProposedAgent>,
    /// What accepting it saves.
    specialist: ProjectSpecialist,
    /// Which model it routes to, in words for the Project Agent.
    routing: String,
}

impl KeptProposal {
    /// `proposed`, as it is kept.
    fn of(proposed: &Proposed) -> Self {
        let starting = match &proposed.caller.after {
            After::Starting(agent) => Some((**agent).clone()),
            _ => None,
        };
        Self {
            conversation: proposed.caller.conversation.clone(),
            call: proposed.caller.call.clone(),
            starting,
            specialist: proposed.specialist.clone(),
            routing: proposed.routing.clone(),
        }
    }

    /// It in memory again. A design asked for in the conversation had its
    /// call answered when it was proposed, so no call waits for it: its
    /// answer is told as a report is.
    fn proposed(self) -> Proposed {
        let after = match self.starting {
            Some(agent) => After::Starting(Box::new(agent)),
            None => After::Report,
        };
        Proposed {
            caller: Caller {
                conversation: self.conversation,
                call: self.call,
                after,
            },
            specialist: self.specialist,
            routing: self.routing,
        }
    }
}

/// The proposals waiting for the user, by id ([`crate::ledger`]).
#[derive(Debug)]
pub(crate) struct Proposals {
    /// What is kept.
    ledger: Ledger<BTreeMap<SpecialistProposalId, KeptProposal>>,
}

impl Proposals {
    /// The proposals kept in the project at `root`; none when the file is
    /// missing or can't be read.
    pub(crate) fn new(root: &Path) -> Self {
        Self {
            ledger: Ledger::new(root, PROPOSALS_FILE, "the proposed agents"),
        }
    }

    /// Keep `proposed` as `id`.
    fn keep(&self, id: &SpecialistProposalId, proposed: &Proposed) {
        let mut kept = self.ledger.lock();
        kept.insert(id.clone(), KeptProposal::of(proposed));
        self.ledger.save(&kept);
    }

    /// Let `id` go, once it is answered.
    fn forget(&self, id: &SpecialistProposalId) {
        let mut kept = self.ledger.lock();
        kept.remove(id);
        self.ledger.save(&kept);
    }
}

impl Service {
    /// Keep the proposal `id`, `proposed`, until it is answered.
    pub(crate) fn keep_proposal(&self, id: &SpecialistProposalId, proposed: &Proposed) {
        self.kept.keep(id, proposed);
    }

    /// The proposal `id` is answered: it is no longer kept.
    pub(crate) fn forget_proposal(&self, id: &SpecialistProposalId) {
        self.kept.forget(id);
    }

    /// Reopening: take every kept proposal back, each waiting again as it
    /// was, before setting up is picked up, so its agents whose design
    /// waits stay waiting ([`Service::agents_left_designing`]). One whose
    /// agent the project has saved meanwhile is let go, saying so. They are
    /// shown once the conversation opens ([`Service::show_proposals`]).
    pub(crate) fn restore_proposals(&self) {
        if self.kept.ledger.unread() {
            self.warn(UNREAD.to_string());
        }
        let kept = self.kept.ledger.lock().clone();
        if kept.is_empty() {
            return;
        }
        let saved: Vec<String> = self
            .project_specialists()
            .into_iter()
            .map(|specialist| specialist.id)
            .collect();
        for (id, kept) in kept {
            if saved.contains(&kept.specialist.id) {
                self.forget_proposal(&id);
                self.warn(format!(
                    "The design of the {} agent that waited for your answer isn't proposed \
                     again: the project has saved an agent with its id since.",
                    kept.specialist.name
                ));
                continue;
            }
            let proposed = kept.proposed();
            let mut state = self.state();
            if let After::Starting(agent) = &proposed.caller.after {
                state
                    .starting_agents
                    .insert(agent.id.clone(), (**agent).clone());
            }
            state.proposals.insert(id.clone(), proposed);
            state.unshown.push(id);
        }
    }

    /// Show each proposal taken back on reopening and not shown yet, as it
    /// was first shown.
    pub(crate) fn show_proposals(&self) {
        let shown: Vec<(SpecialistProposalId, ProjectSpecialist)> = {
            let mut state = self.state();
            let unshown = std::mem::take(&mut state.unshown);
            unshown
                .into_iter()
                .filter_map(|id| {
                    let specialist = state.proposals.get(&id)?.specialist.clone();
                    Some((id, specialist))
                })
                .collect()
        };
        for (proposal, specialist) in shown {
            self.emit(Event::SpecialistProposed {
                proposal,
                specialist,
                issues: Vec::new(),
            });
        }
    }
}

#[cfg(test)]
mod tests;
