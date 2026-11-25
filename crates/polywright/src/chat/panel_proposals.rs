//! Panel proposals in the chat: what the window's proposal shows, printed,
//! and its buttons as commands ([`polywright_core::panel_proposal`]).
//!
//! `/panel TEXT` has the panel builder arrange a panel from the user's
//! words, as "New panel" does in the window: its task prints as any
//! task's does, then the panel it made. A proposal that waits from before
//! still prints when the Panel Proposer writes
//! it and each time it or its draft changes: what the panel is for, what
//! it holds, what the project needs first and what it can't do yet, then
//! the commands that act on it. `/proposal TEXT` says what to change (a
//! message to the proposer, in the proposal's own conversation), `/build`
//! builds the panel from the draft, and `/later` sets the proposal aside.
//! Each acts on the latest proposal being discussed. The chat draws no
//! draft: it says which draft passed the check.

use std::collections::BTreeMap;

use polywright_core::Command;
use polywright_core::panel_proposal::{PanelProposal, ProposalId, ProposalState};
use polywright_core::worker::{PanelCommand, ProposalCommand, ProposalEvent};

use super::capability::Act;

/// What a proposal says under it: the commands that act on it.
pub const PROPOSAL_HOW: &str = "/proposal TEXT says what to change, /build builds it, /later sets \
    it aside.";
/// How `/panel` is used.
pub const PANEL_USAGE: &str = "Use /panel TEXT: say what you want to do in the panel.\n";
/// How `/proposal` is used.
pub const PROPOSAL_USAGE: &str = "Use /proposal TEXT: say what to change in the proposal.\n";
/// What a command about a proposal says when none is being discussed.
pub const NO_PROPOSAL: &str = "No panel proposal is being discussed. /panel TEXT makes a panel.\n";
/// What `/panel` says as it asks for the panel.
pub const STARTING: &str = "Arranging the panel. Its task prints here, then the panel.\n";
/// What `/build` says as it asks for the build.
pub const BUILDING: &str = "Building the panel from the proposal's draft.\n";
/// What `/later` says as it sets the proposal aside.
pub const SET_ASIDE: &str = "Set aside. It is kept, and its window lists it.\n";
/// What a proposal with no draft yet says of its draft.
pub const NO_DRAFT: &str = "No draft passed the check yet.";

/// The panel proposals, as the chat knows them.
#[derive(Debug, Default)]
pub struct Proposals {
    /// Every proposal, oldest first, as last listed.
    listed: Vec<PanelProposal>,
    /// What was last printed of each, so one is printed again only when
    /// what it says changed.
    printed: BTreeMap<ProposalId, String>,
}

impl Proposals {
    /// Fold news of the proposals in: what to print for it.
    pub fn apply(&mut self, event: ProposalEvent) -> String {
        let ProposalEvent::Listed(proposals) = event else {
            // A window's conversation opening and a draft's spec: the list
            // that follows says what changed.
            return String::new();
        };
        self.listed = proposals;
        self.printed
            .retain(|id, _| self.listed.iter().any(|kept| kept.id == *id));
        let mut out = String::new();
        for proposal in &self.listed {
            let Some(said) = said(proposal) else {
                continue;
            };
            let known = self.printed.insert(proposal.id.clone(), said.clone());
            if known.as_ref() != Some(&said) {
                out.push_str(&said);
            }
        }
        out
    }

    /// The latest proposal being discussed.
    fn latest(&self) -> Option<&PanelProposal> {
        self.listed
            .iter()
            .rev()
            .find(|proposal| proposal.state == ProposalState::Open)
    }

    /// `/panel TEXT`: have a panel arranged for `words`.
    pub fn start(&self, words: &str) -> Act {
        let words = words.trim();
        if words.is_empty() {
            return Act::Say(PANEL_USAGE.to_string());
        }
        let build = PanelCommand::Build {
            request: words.to_string(),
            panel: None,
        };
        Act::Send(vec![Command::Panel(build)], STARTING.to_string())
    }

    /// `/proposal TEXT`: tell the proposer what to change.
    pub fn reply(&self, text: &str) -> Act {
        let text = text.trim();
        if text.is_empty() {
            return Act::Say(PROPOSAL_USAGE.to_string());
        }
        let Some(proposal) = self.latest() else {
            return Act::Say(NO_PROPOSAL.to_string());
        };
        let message = Command::SendMessage {
            conversation: proposal.conversation.clone(),
            text: text.to_string(),
            panel: None,
            attachments: Vec::new(),
        };
        Act::Send(vec![message], String::new())
    }

    /// `/build`: build the latest proposal's panel from its draft.
    pub fn build(&self) -> Act {
        self.on_latest(ProposalCommand::Build, BUILDING)
    }

    /// `/later`: set the latest proposal aside.
    pub fn later(&self) -> Act {
        self.on_latest(ProposalCommand::Park, SET_ASIDE)
    }

    /// Send `command` about the latest proposal being discussed, saying
    /// `said`; or say there is none.
    fn on_latest(&self, command: fn(ProposalId) -> ProposalCommand, said: &str) -> Act {
        match self.latest() {
            Some(proposal) => {
                let command = Command::Proposal(command(proposal.id.clone()));
                Act::Send(vec![command], said.to_string())
            }
            None => Act::Say(NO_PROPOSAL.to_string()),
        }
    }
}

/// What the chat prints of `proposal`: nothing until the proposer wrote
/// it, and nothing for one set aside or being built.
fn said(proposal: &PanelProposal) -> Option<String> {
    let brief = proposal.brief.as_ref()?;
    if proposal.state != ProposalState::Open {
        return None;
    }
    let mut lines = vec![
        format!("Panel proposal: {}", proposal.title()),
        format!("  {}", brief.purpose.trim()),
    ];
    for section in &brief.sections {
        lines.push(format!("  - {}: {}", section.name, section.shows));
    }
    if !brief.needs_first.is_empty() {
        lines.push("  Needs first:".to_string());
        for (at, need) in brief.needs_first.iter().enumerate() {
            lines.push(format!("    {}. {}", at + 1, need.said()));
        }
    }
    if !proposal.left.is_empty() {
        lines.push("  Left undone by what made these:".to_string());
        for undone in &proposal.left {
            lines.push(format!("    - {undone}"));
        }
    }
    if !brief.cant_do_yet.is_empty() {
        lines.push("  Can't do yet:".to_string());
        for limit in &brief.cant_do_yet {
            lines.push(format!("    - {}: {}", limit.what, limit.why));
        }
    }
    lines.push(match &proposal.draft {
        Some(draft) => format!("  Draft {} passed the check.", draft.revision),
        None => format!("  {NO_DRAFT}"),
    });
    lines.push(PROPOSAL_HOW.to_string());
    Some(format!("{}\n", lines.join("\n")))
}

#[cfg(test)]
pub(crate) mod tests;
