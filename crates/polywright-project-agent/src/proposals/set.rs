//! A set of proposals: several panels proposed together, as a new
//! project's first panels are.
//!
//! Each panel of a set is a proposal of its own (its brief, its draft, its
//! build), so everything a proposal does holds for it. What makes them a
//! set is that they share one conversation with the Panel Proposer
//! ([`polywright_core::panel_proposal::PanelProposal::set`]): the window
//! shows them as tabs beside that one conversation, and one "Build them"
//! builds them all.
//!
//! - The proposer's tools tell the panels apart by panel id: a brief for
//!   an id the set lacks adds a panel to it ([`Service::brief_member`]),
//!   a draft goes to the panel whose brief names its id
//!   ([`Service::draft_member`]), and `drop_panel` takes one out
//!   ([`Service::drop_panel`]).
//! - What the project needs first is listed once, by the first panel that
//!   uses it: a draft may bind what another panel of its set lists
//!   ([`Service::needs_beside`]), and no two panels list the same kind or
//!   command ([`Service::shared_problems`]).
//! - The panels are built one after another, in the order proposed, so
//!   what one makes first is there for the next
//!   ([`Service::build_set`]): each waits its turn
//!   ([`ProposalState::Queued`]), and a build that stops leaves the rest
//!   open again, for "Build them" to take up.
//! - The conversation and what was passed on are kept with the set's
//!   first panel, and move to the next when that one goes
//!   ([`Proposals::hand_on`]).

use std::sync::Arc;

use polywright_backend::tools::DropPanelArgs;
use polywright_core::ConversationId;
use polywright_core::clock::Timestamp;
use polywright_core::panel;
use polywright_core::panel_proposal::{
    NeedFirst, PanelProposal, ProposalBrief, ProposalId, ProposalState,
};
use polywright_core::worker::Subject;

use super::{PASSED_FILE, PROPOSAL_GONE, Proposals, TRANSCRIPT_FILE};
use crate::service::Service;

/// The most panels a set holds: as many as one designer run may add.
pub(crate) const MAX_SET: usize = crate::fence::MAX_NEW_PANELS;

/// Why a brief for one panel more is refused.
pub(crate) const SET_FULL: &str = "This set already holds six panels, the most there can be: \
    change one of them, or drop one with drop_panel first.";

/// Why `drop_panel` is refused outside a set.
pub(crate) const NOT_A_SET: &str =
    "This proposal is for one panel: there is none to drop. Change it with set_proposal.";

/// Why the last panel of a set is not dropped.
pub(crate) const LAST_PANEL: &str = "This is the set's only panel: a set keeps at least one. \
    Change it with set_proposal, or tell the user they can set the proposal aside.";

/// Why a set is not built while one of its panels is.
pub(crate) const SET_BUILDING: &str = "These panels are already being built.";

impl Proposals {
    /// The proposals discussed in `conversation`, oldest first: one, or a
    /// set's.
    pub(crate) fn members(&self, conversation: &ConversationId) -> Vec<PanelProposal> {
        let all = self.all().into_iter();
        all.filter(|proposal| proposal.conversation == *conversation)
            .collect()
    }

    /// Move what `from` keeps for its set (the conversation, what was
    /// passed on) to `to`, the set's next panel. What can't be moved is
    /// done without: the set goes on from what is said next.
    pub(crate) fn hand_on(&self, from: &ProposalId, to: &ProposalId) {
        let _ = std::fs::create_dir_all(self.folder(to));
        for file in [TRANSCRIPT_FILE, PASSED_FILE] {
            let _ = std::fs::rename(self.folder(from).join(file), self.folder(to).join(file));
        }
    }
}

/// What the proposer is told of a draft for the panel `id`, which its set
/// has no brief for.
fn no_brief_for(id: &str) -> String {
    format!(
        "No panel \"{id}\" is proposed in this set: call set_proposal for it first, with this \
         panel_id."
    )
}

impl Service {
    /// The proposal a brief for the panel `panel`, written in
    /// `conversation`, belongs to, and whether it is new to its set: the
    /// one proposal discussed there; in a set, the panel of that id, else
    /// one still without a brief, else a new one.
    pub(crate) fn brief_member(
        &self,
        conversation: &ConversationId,
        panel: &str,
    ) -> Result<(PanelProposal, bool), String> {
        let members = self.panels.proposals.members(conversation);
        let first = members.first().ok_or_else(|| PROPOSAL_GONE.to_string())?;
        if !first.set {
            return Ok((first.clone(), false));
        }
        let named = |member: &&PanelProposal| {
            let brief = member.brief.as_ref();
            brief.is_some_and(|brief| brief.panel_id == panel)
        };
        let named = members.iter().find(named);
        let found = named.or_else(|| members.iter().find(|member| member.brief.is_none()));
        if let Some(found) = found {
            return Ok((found.clone(), false));
        }
        if members.len() >= MAX_SET {
            return Err(SET_FULL.to_string());
        }
        let fresh = PanelProposal {
            id: ProposalId::generate(),
            brief: None,
            draft: None,
            state: ProposalState::Open,
            made: 0,
            at: Timestamp::now(),
            ..first.clone()
        };
        Ok((fresh, true))
    }

    /// The proposal the draft `spec`, written in `conversation`, belongs
    /// to: the one proposal discussed there; in a set, the panel whose
    /// brief names the spec's panel id. A spec that reads as no panel goes
    /// to the set's first, whose check says what is wrong with it.
    pub(crate) fn draft_member(
        &self,
        conversation: &ConversationId,
        spec: &str,
    ) -> Result<PanelProposal, String> {
        let members = self.panels.proposals.members(conversation);
        let first = members.first().ok_or_else(|| PROPOSAL_GONE.to_string())?;
        let id = panel::from_text(spec).ok().map(|file| file.id);
        let Some(id) = id.filter(|_| first.set) else {
            return Ok(first.clone());
        };
        let named = |member: &&PanelProposal| {
            let brief = member.brief.as_ref();
            brief.is_some_and(|brief| brief.panel_id == id)
        };
        let found = members.iter().find(named);
        found.cloned().ok_or_else(|| no_brief_for(&id))
    }

    /// What the other panels of `proposal`'s set say the project needs
    /// first: a draft may bind those too. None outside a set.
    pub(crate) fn needs_beside(&self, proposal: &PanelProposal) -> Vec<NeedFirst> {
        if !proposal.set {
            return Vec::new();
        }
        let members = self.panels.proposals.members(&proposal.conversation);
        let others = members
            .into_iter()
            .filter(|member| member.id != proposal.id);
        others
            .filter_map(|member| member.brief)
            .flat_map(|brief| brief.needs_first)
            .collect()
    }

    /// What is wrong with `brief`, written for `proposal`, beside the
    /// other panels of its set: a kind or a command another of them adds
    /// already. Each is listed once, by the first panel that uses it.
    pub(crate) fn shared_problems(
        &self,
        proposal: &PanelProposal,
        brief: &ProposalBrief,
    ) -> Vec<String> {
        let beside = self.needs_beside(proposal);
        let listed = |what: &str, id: &str| {
            beside.iter().any(|need| match need {
                NeedFirst::Kind { id: other, .. } => what == "kind" && other == id,
                NeedFirst::Command { id: other, .. } => what == "command" && other == id,
                _ => false,
            })
        };
        let needs = brief.needs_first.iter().enumerate();
        needs
            .filter_map(|(at, need)| {
                let (what, id) = match need {
                    NeedFirst::Kind { id, .. } => ("kind", id),
                    NeedFirst::Command { id, .. } => ("command", id),
                    _ => return None,
                };
                listed(what, id).then(|| {
                    format!(
                        "needs_first[{at}]: another panel of this set already adds the {what} \
                         {id}; list it once, there, and bind it here."
                    )
                })
            })
            .collect()
    }

    /// drop_panel: take the panel `args.panel_id` out of the set discussed
    /// in `conversation`, with its draft. Refused outside a set, for its
    /// last panel, and for one being built.
    pub(crate) fn drop_panel(
        &self,
        conversation: &ConversationId,
        args: &DropPanelArgs,
    ) -> Result<String, String> {
        let proposals = &self.panels.proposals;
        let members = proposals.members(conversation);
        let first = members.first().ok_or_else(|| PROPOSAL_GONE.to_string())?;
        if !first.set {
            return Err(NOT_A_SET.to_string());
        }
        let id = args.panel_id.trim();
        let named = |member: &&PanelProposal| {
            let brief = member.brief.as_ref();
            brief.is_some_and(|brief| brief.panel_id == id)
        };
        let found = members.iter().find(named);
        let found = found.ok_or_else(|| format!("No panel \"{id}\" is proposed in this set."))?;
        if members.len() == 1 {
            return Err(LAST_PANEL.to_string());
        }
        if found.state != ProposalState::Open {
            return Err(format!(
                "The panel \"{id}\" is being built: it can't be dropped now."
            ));
        }
        proposals.remove(&found.id);
        self.list_proposals();
        Ok(format!(
            "Dropped the panel \"{id}\" from the set: {} left.",
            members.len() - 1
        ))
    }

    /// Build every panel of `proposal`'s set, one after another, at the
    /// user's gesture: each waits its turn, and the first starts now.
    /// Refused, saying why, while one is being built or when one has no
    /// draft yet.
    pub(crate) fn build_set(self: &Arc<Self>, proposal: &PanelProposal) {
        let proposals = &self.panels.proposals;
        let members = proposals.members(&proposal.conversation);
        let refuse = |why: String| self.refuse(Subject::Settings, why);
        let busy = |member: &PanelProposal| {
            matches!(
                member.state,
                ProposalState::Building { .. } | ProposalState::Queued
            )
        };
        if members.iter().any(busy) {
            return refuse(SET_BUILDING.to_string());
        }
        if let Some(undrafted) = members.iter().find(|member| member.draft.is_none()) {
            return refuse(format!(
                "\"{}\" has no draft that passed the check yet: ask the proposer for it, or \
                 have it dropped from the set, then build.",
                undrafted.title()
            ));
        }
        for member in &members {
            proposals.change(&member.id, |member| member.state = ProposalState::Queued);
        }
        self.build_next(&proposal.conversation);
    }

    /// Start building the next panel of the set discussed in
    /// `conversation` that waits its turn, if one does.
    pub(crate) fn build_next(self: &Arc<Self>, conversation: &ConversationId) {
        let members = self.panels.proposals.members(conversation);
        let next = members
            .into_iter()
            .find(|member| member.state == ProposalState::Queued);
        if let Some(next) = next {
            self.build_one(&next.id);
        }
    }

    /// The build of the set discussed in `conversation` stopped: the
    /// panels that waited their turn are open again.
    pub(crate) fn release_queue(&self, conversation: &ConversationId) {
        let proposals = &self.panels.proposals;
        for member in proposals.members(conversation) {
            if member.state == ProposalState::Queued {
                proposals.change(&member.id, |member| member.state = ProposalState::Open);
            }
        }
    }
}
