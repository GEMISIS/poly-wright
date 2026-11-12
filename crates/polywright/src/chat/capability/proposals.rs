//! Agents proposed for the user's OK in `polywright chat`.
//!
//! When the agent creator designs an agent the user's Autonomy does not let
//! it add outright, the service proposes it ([`Event::SpecialistProposed`])
//! and setting a project up waits for every agent it designed; the Project
//! Agent hears the answer later, as a message. In run 8 the chat printed nothing for a proposal and had no way to answer
//! one, so setup at the default settings waited 30 minutes for four agents
//! "waiting for your OK" that the user was never asked about.
//!
//! A proposal therefore prints as a numbered request, in the words of the
//! window's card ([`proposal_text`]), and takes the request commands:
//! `/accept [N]` adds the agent, `/decline [N]` (or `/dismiss [N]`) does
//! not, and `/requests` lists the ones still waiting. Its number comes from
//! the same count as the model requests', so one number names one thing.
//! Several can wait at once, each answered alone, in any order. The service
//! shows a proposal again each time the conversation opens while it waits:
//! an id already known is never shown or reset again.
//!
//! A refused answer follows what the service keeps, as the window's card
//! does: a refused accept (the save failed, or the proposal is gone) puts
//! the proposal back to waiting, to try again or decline; a refused decline
//! leaves it closed, since the service has nothing left to decline.
//!
//! [`Event::SpecialistProposed`]: polywright_core::Event::SpecialistProposed

use polywright_core::specialist::ProjectSpecialist;
use polywright_core::{Command, SpecialistProposalId};
use polywright_ui::proposal_text;

use super::{Act, Requests};

/// Where a proposal stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stage {
    /// Waiting for the user's answer.
    Waiting,
    /// Accepted: waiting for the service to save it.
    Adding,
    /// Accepted, and saved.
    Added,
    /// Declined: nothing waits on it.
    Declined,
}

/// A proposed agent.
#[derive(Debug, Clone)]
pub(super) struct Proposal {
    id: SpecialistProposalId,
    specialist: ProjectSpecialist,
    issues: Vec<String>,
    pub(super) stage: Stage,
}

impl Requests {
    /// The agent creator proposed `specialist` as `id`: what to print. An
    /// id already known, whatever became of it, prints nothing and changes
    /// nothing: the service shows a waiting proposal again each time the
    /// conversation opens, and one being added must not read as waiting
    /// again (`/requests` lists what waits).
    pub fn proposed(
        &mut self,
        id: SpecialistProposalId,
        specialist: ProjectSpecialist,
        issues: Vec<String>,
    ) -> String {
        if self.proposal_numbers.contains_key(&id) {
            return String::new();
        }
        let number = self.give_number();
        self.proposal_numbers.insert(id.clone(), number);
        let proposal = Proposal {
            id,
            specialist,
            issues,
            stage: Stage::Waiting,
        };
        let text = shown(number, &proposal);
        self.proposals.insert(number, proposal);
        text
    }

    /// The service saved what proposal `id` proposed, as the answer to the
    /// user's accept ([`Event::SpecialistAccepted`]): it is added. Only this
    /// answer says so; the agent list that follows can't, since a redesign
    /// keeps its agent's id and the list held it before the save.
    ///
    /// [`Event::SpecialistAccepted`]: polywright_core::Event::SpecialistAccepted
    pub fn proposal_accepted(&mut self, id: &SpecialistProposalId) -> String {
        let Some(&number) = self.proposal_numbers.get(id) else {
            return String::new();
        };
        let proposal = self
            .proposals
            .get_mut(&number)
            .expect("numbered when known");
        if proposal.stage == Stage::Added {
            return String::new();
        }
        proposal.stage = Stage::Added;
        let added = proposal_text::added(&proposal.specialist.name);
        format!("agent proposal {number}: {added}\n")
    }

    /// The service refused an answer to proposal `id`: what that means, in
    /// a line, when the proposal is known. A refused accept puts it back to
    /// waiting, as the window's card does: the service keeps a proposal
    /// whose save failed, and a gone one is refused again and can be
    /// declined. A refused decline leaves it declined. The refusal's words
    /// are never read.
    pub fn proposal_refused(&mut self, id: &SpecialistProposalId) -> String {
        let Some(&number) = self.proposal_numbers.get(id) else {
            return String::new();
        };
        let proposal = self
            .proposals
            .get_mut(&number)
            .expect("numbered when known");
        let name = &proposal.specialist.name;
        match proposal.stage {
            Stage::Waiting | Stage::Added => String::new(),
            Stage::Adding => {
                proposal.stage = Stage::Waiting;
                format!(
                    "agent proposal {number} ({name}) wasn't added, and waits for your OK \
                     again: /accept {number} tries again; /decline {number} drops it.\n"
                )
            }
            Stage::Declined => format!(
                "agent proposal {number} ({name}) had nothing left to decline; it stays \
                 declined.\n"
            ),
        }
    }

    /// Whether a proposal waits for the user's answer.
    pub(super) fn proposals_wait(&self) -> bool {
        self.proposals
            .values()
            .any(|proposal| proposal.stage == Stage::Waiting)
    }

    /// Whether an accepted proposal is being saved.
    pub(super) fn proposals_busy(&self) -> bool {
        self.proposals
            .values()
            .any(|proposal| proposal.stage == Stage::Adding)
    }

    /// The proposals `/requests` lists, by number: those still waiting in
    /// full, and a line for each being added.
    pub(super) fn proposals_listed(&self) -> impl Iterator<Item = (usize, String)> + '_ {
        self.proposals
            .iter()
            .filter_map(|(&number, proposal)| match proposal.stage {
                Stage::Waiting => Some((number, shown(number, proposal))),
                Stage::Adding => Some((number, adding(number, proposal))),
                Stage::Added | Stage::Declined => None,
            })
    }

    /// What setup's standing adds while agents wait for the user's OK: who
    /// they are, by number, and how to give it; empty when none waits.
    pub fn ok_hint(&self) -> String {
        let waiting: Vec<String> = self.proposals_waiting().map(|(_, said)| said).collect();
        if waiting.is_empty() {
            return String::new();
        }
        format!(
            "  Waiting for your OK: {}. /accept N adds one and /decline N doesn't; /requests \
             shows them again.\n",
            waiting.join(", ")
        )
    }

    /// Each proposal waiting, by number: "Game Coder (agent proposal 1)".
    pub(super) fn proposals_waiting(&self) -> impl Iterator<Item = (usize, String)> + '_ {
        self.proposals
            .iter()
            .filter(|(_, proposal)| proposal.stage == Stage::Waiting)
            .map(|(&number, proposal)| {
                let name = &proposal.specialist.name;
                (number, format!("{name} (agent proposal {number})"))
            })
    }

    /// The waiting proposal `number` names, or else the latest one: `Err`
    /// says why there is none.
    fn waiting_proposal(&self, number: Option<usize>, command: &str) -> Result<usize, String> {
        let number = match number {
            Some(number) => number,
            None => self
                .latest_waiting()
                .ok_or_else(|| format!("No agent proposal is waiting for {command}.\n"))?,
        };
        match self.proposals.get(&number).map(|proposal| proposal.stage) {
            Some(Stage::Waiting) => Ok(number),
            Some(_) => Err(format!(
                "Agent proposal {number} isn't waiting for {command}.\n"
            )),
            None => Err(format!(
                "There is no agent proposal {number}; /requests lists what is open.\n"
            )),
        }
    }

    /// The latest proposal still waiting.
    pub(super) fn latest_waiting(&self) -> Option<usize> {
        self.proposals
            .iter()
            .rev()
            .find(|(_, proposal)| proposal.stage == Stage::Waiting)
            .map(|(&number, _)| number)
    }

    /// `/accept [N]` on a proposal: add the agent proposal N (or the
    /// latest) proposes.
    pub(super) fn accept_proposal(&mut self, number: Option<usize>) -> Act {
        let number = match self.waiting_proposal(number, "/accept") {
            Ok(number) => number,
            Err(why) => return Act::Say(why),
        };
        let proposal = self.proposals.get_mut(&number).expect("waiting");
        proposal.stage = Stage::Adding;
        let said = format!(
            "agent proposal {number}: adding {}.\n",
            proposal.specialist.name
        );
        Act::Send(vec![Command::AcceptSpecialist(proposal.id.clone())], said)
    }

    /// `/decline N` or `/dismiss N` on proposal N, or on the latest when it
    /// is newer than any model request the command fits (`request`): don't
    /// add the agent. `None` when the command is for a model request.
    pub(super) fn decline_proposal(
        &mut self,
        number: Option<usize>,
        request: Option<usize>,
        command: &str,
    ) -> Option<Act> {
        let ours = match number {
            Some(number) => self.proposals.contains_key(&number),
            None => self.latest_waiting() > request,
        };
        if !ours {
            return None;
        }
        let number = match self.waiting_proposal(number, command) {
            Ok(number) => number,
            Err(why) => return Some(Act::Say(why)),
        };
        let proposal = self.proposals.get_mut(&number).expect("waiting");
        proposal.stage = Stage::Declined;
        let declined = proposal_text::declined(&proposal.specialist.name);
        let said = format!("agent proposal {number}: {declined}\n");
        let command = Command::DeclineSpecialist(proposal.id.clone());
        Some(Act::Send(vec![command], said))
    }
}

/// Proposal `number` in full: the card's label, the agent's name and
/// whether it changes files, what it does, the card's facts (its stages'
/// models a line each), any issues its validation found, and how to answer.
fn shown(number: usize, proposal: &Proposal) -> String {
    let specialist = &proposal.specialist;
    let mut text = format!(
        "agent proposal {number}: {}: {} ({}), waiting for your OK\n",
        proposal_text::LABEL,
        specialist.name,
        proposal_text::tag(specialist.read_only)
    );
    if !specialist.description.is_empty() {
        text.push_str(&format!("  {}\n", specialist.description));
    }
    for (label, value) in proposal_text::facts(specialist) {
        // Further lines line up under the first.
        let pad = format!("\n{}", " ".repeat(label.chars().count() + 4));
        text.push_str(&format!("  {label}: {}\n", value.replace('\n', &pad)));
    }
    if !specialist.model_reason.is_empty() {
        text.push_str(&format!("  Why: {}\n", specialist.model_reason));
    }
    if !proposal.issues.is_empty() {
        text.push_str(&format!("  {}\n", proposal_text::ISSUES_HEADING));
        for issue in &proposal.issues {
            text.push_str(&format!("    • {issue}\n"));
        }
    }
    text.push_str(&format!(
        "  /accept {number} adds it to this project's agents; /decline {number} doesn't.\n"
    ));
    text
}

/// Proposal `number`, accepted and being saved, in a line.
fn adding(number: usize, proposal: &Proposal) -> String {
    format!(
        "agent proposal {number}: adding {}; {}\n",
        proposal.specialist.name,
        proposal_text::SAVING
    )
}

#[cfg(test)]
#[path = "proposals_tests.rs"]
mod tests;
