//! What waits on the user, kept with the project until it is settled: the
//! agents proposed to them, and the news for the Project Agent that has
//! nowhere to go yet.
//!
//! A design the user's autonomy setting does not let the Project Agent
//! save is proposed ([`Service::propose`]). Its call does not wait for the
//! user: it is told at once, and what the user does comes to the Project
//! Agent later as a message ([`Service::tell_later`]). So it is kept in
//! [`WAITING_FILE`] from the moment it is made until it is settled, and
//! the words its call was given stay true across a close.
//! The agent creator's run is over by the time its design waits: its task
//! ended when it handed the design back, so nothing in Leviath waits with
//! it.
//!
//! Reopening the project takes each back ([`Service::restore_waiting`],
//! with the tasks left running), as it was and under its same id. Each
//! OpenConversation shows everything still waiting
//! ([`Service::show_waiting`]); showing one twice is harmless. News for
//! the Project Agent goes only to its conversation the user has open; with
//! none open it is kept, and told when one opens ([`Service::deliver_news`]).
//!
//! In live run 8 (2026-11-11) four agents of a new project were designed,
//! at $0.42 to $0.75 each, and waited for the user's OK; PolyWright closed,
//! and reopening marked each "PolyWright closed before you answered its
//! proposal", so Try again paid for every design a second time. An agent
//! asked for in the conversation was lost the same way, without a word.
//!
//! What is kept is read back as the crate's other ledgers are
//! ([`crate::ledger`]): a file that can't be read (changed by hand, cut
//! short, from a newer build) is set aside and the user is told, so setting
//! up's agents among them say they could not be made, with Try again. A
//! proposal remembers what the project held under its agent's id when it
//! was made (nothing, or the agent it redesigns): one whose agent the user's
//! own accept saved before the close was recorded counts as accepted, and
//! one whose agent changed some other way meanwhile is let go, saying so,
//! since accepting it would write over that change.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use polywright_backend::tools::ProposedAgent;
use polywright_core::conversation::ConversationKind;
use polywright_core::creation::AgentOutcome;
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::worker::Event;
use polywright_core::{ConversationId, SpecialistProposalId};
use serde::{Deserialize, Serialize};

use crate::ledger::Ledger;
use crate::service::{Service, State};
use crate::specialists::{ANSWERED, Proposed, saved};
use crate::tasks::{After, Caller};

/// Where what waits on the user is kept, relative to `.polywright/`.
pub(crate) const WAITING_FILE: &str = "local/waiting.json";

/// What the user is told when what was kept can't be read back.
pub(crate) const UNREAD: &str = "What waited for your answer (agent designs) couldn't be read \
    back, so it isn't shown again. Ask the Project Agent for anything you still want.";

/// Everything kept.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Waiting {
    /// The proposed agents, by proposal.
    proposals: BTreeMap<SpecialistProposalId, KeptProposal>,
    /// News for the Project Agent that no conversation of its was open to
    /// take, oldest first.
    news: Vec<String>,
    /// Work an earlier PolyWright held until the user connected a model,
    /// by the request that held it, as it was kept. Only an agent saved in
    /// the old format was held so, and it no longer runs: each is told of
    /// once ([`held_words`]) and let go, and nothing starts.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    held: BTreeMap<String, serde_json::Value>,
}

/// A proposal as it is kept: everything answering it needs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    /// What the project held under its agent's id when it was proposed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    before: Option<ProjectSpecialist>,
    /// For an agent that is a hookup of a block, the hookup accepting it
    /// saves ([`Proposed::hookup`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hookup: Option<polywright_core::hookup::Hookup>,
    /// For a hooked-up agent with a blueprint of its own, that blueprint
    /// ([`Proposed::manifest`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    manifest: Option<String>,
}

impl KeptProposal {
    /// It in memory again, `hookup` the hookup accepting it saves. A design
    /// asked for in the conversation had its call answered when it was
    /// proposed, so no call waits for it: its answer is told as a report is.
    fn proposed(self, hookup: polywright_core::hookup::Hookup) -> Proposed {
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
            hookup,
            manifest: self.manifest,
        }
    }
}

/// What waits on the user, in memory and in [`WAITING_FILE`]
/// ([`crate::ledger`]).
#[derive(Debug)]
pub(crate) struct Kept {
    /// What is kept.
    ledger: Ledger<Waiting>,
}

impl Kept {
    /// What is kept in the project at `root`; nothing when the file is
    /// missing or can't be read.
    pub(crate) fn new(root: &Path) -> Self {
        Self {
            ledger: Ledger::new(root, WAITING_FILE, "what waits on the user"),
        }
    }

    /// Change what is kept with `change`, and keep it.
    fn change<T>(&self, change: impl FnOnce(&mut Waiting) -> T) -> T {
        let mut kept = self.ledger.lock();
        let changed = change(&mut kept);
        self.ledger.save(&kept);
        changed
    }
}

/// The Project Agent's conversation the user has open, where its news goes:
/// none while the setup interview, or nothing, is open.
pub(crate) fn news_home(state: &State) -> Option<ConversationId> {
    let id = state.current.as_ref()?;
    let agent = state
        .conversations
        .get(id)
        .is_some_and(|open| open.kind == ConversationKind::ProjectAgent);
    agent.then(|| id.clone())
}

/// What the user is told of the kept design of the agent `name` made
/// before every agent was a hookup of a block: it isn't proposed again.
pub(crate) fn old_design(name: &str) -> String {
    format!(
        "The design of the {name} agent that waited for your answer was made in the old \
         format, which no longer runs, so it isn't proposed again. Ask the Project Agent for \
         the agent again to have it set up as the new kind of agent."
    )
}

/// What the user is told of work an earlier PolyWright held for the agent
/// `name` until a model was connected: it isn't started, and why.
pub(crate) fn held_words(name: Option<&str>) -> String {
    let agent = name.map_or_else(|| "an agent".to_owned(), |name| format!("the {name} agent"));
    format!(
        "Work for {agent} waited for a model when PolyWright last closed, and isn't started: \
         that agent was saved in the old format, which no longer runs. Update it on its page \
         in Agents, then ask for the work again."
    )
}

impl Service {
    /// Keep the proposal `id`, `proposed`, until it is answered, with what
    /// the project holds under its agent's id now.
    pub(crate) fn keep_proposal(&self, id: &SpecialistProposalId, proposed: &Proposed) {
        let starting = match &proposed.caller.after {
            After::Starting(agent) => Some((**agent).clone()),
            _ => None,
        };
        let kept = KeptProposal {
            conversation: proposed.caller.conversation.clone(),
            call: proposed.caller.call.clone(),
            starting,
            specialist: proposed.specialist.clone(),
            routing: proposed.routing.clone(),
            before: self.project_specialist(&proposed.specialist.id),
            hookup: Some(proposed.hookup.clone()),
            manifest: proposed.manifest.clone(),
        };
        self.kept
            .change(|waiting| waiting.proposals.insert(id.clone(), kept));
    }

    /// The proposal `id` is answered: it is no longer kept.
    pub(crate) fn forget_proposal(&self, id: &SpecialistProposalId) {
        self.kept.change(|waiting| waiting.proposals.remove(id));
    }

    /// Keep `text`, news for the Project Agent, until its conversation
    /// opens.
    pub(crate) fn hold_news(&self, text: String) {
        self.kept.change(|waiting| waiting.news.push(text));
    }

    /// Tell the Project Agent the news kept for it, once its conversation
    /// is the open one.
    pub(crate) fn deliver_news(self: &Arc<Self>) {
        if news_home(&self.state()).is_none() {
            return;
        }
        let news = self
            .kept
            .change(|waiting| std::mem::take(&mut waiting.news));
        for text in news {
            self.tell_later(text);
        }
    }

    /// Reopening: take back everything kept, before setting up is picked
    /// up, so its agents whose design waits stay waiting. A design kept
    /// from before every agent was a hookup of a block is let go, saying so
    /// ([`old_design`]), and so is work an earlier PolyWright held for a
    /// model ([`held_words`]): nothing of it starts. A proposal whose
    /// hookup the user's own accept saved counts as answered: a setup agent
    /// is made ([`Service::agents_left_designing`]), and the Project Agent
    /// hears of one it asked for. One whose agent changed otherwise is let
    /// go, saying so.
    pub(crate) fn restore_waiting(&self) {
        if self.kept.ledger.unread() {
            self.warn(UNREAD.to_string());
        }
        // Work held for a model was for an agent in the old format: said
        // once, let go, and never started.
        if !self.kept.ledger.lock().held.is_empty() {
            let held = self
                .kept
                .change(|waiting| std::mem::take(&mut waiting.held));
            for entry in held.values() {
                let name = entry["specialist"]["name"].as_str();
                self.warn(held_words(name.or_else(|| entry["for_what"].as_str())));
            }
        }
        let kept = self.kept.ledger.lock().clone();
        for (id, kept) in kept.proposals {
            // A design made before every agent was a hookup of a block would
            // be saved in the old format, which no longer runs.
            let Some(hookup) = kept.hookup.clone() else {
                self.forget_proposal(&id);
                self.warn(old_design(&kept.specialist.name));
                continue;
            };
            if self.hooked(&hookup.id).as_ref() == Some(&hookup) {
                self.forget_proposal(&id);
                if kept.starting.is_none() {
                    let said = saved(&kept.specialist, &kept.routing, "The user accepted it");
                    self.hold_news(format!("{ANSWERED} {said}"));
                }
                continue;
            }
            if self.project_specialist(&kept.specialist.id) != kept.before {
                self.forget_proposal(&id);
                self.warn(format!(
                    "The design of the {} agent that waited for your answer isn't proposed \
                     again: the project's agent with its id changed since it was proposed.",
                    kept.specialist.name
                ));
                continue;
            }
            self.state().proposals.insert(id, kept.proposed(hookup));
        }
    }

    /// Once setting up is picked up or not: a kept setup agent's proposal
    /// whose agent still waits in it holds that agent as being set up
    /// ([`Service::not_ready`]); with no setting up to go back to, it is an
    /// ordinary proposal, whose answer the Project Agent hears.
    pub(crate) fn settle_setup_proposals(&self) {
        let record = self.creation_record();
        let waits = |id: &str| {
            let agent = record.as_ref().and_then(|record| record.agents.get(id));
            agent.is_some_and(|agent| agent.outcome == AgentOutcome::AwaitingApproval)
        };
        let mut state = self.state();
        let State {
            proposals,
            starting_agents,
            ..
        } = &mut *state;
        for proposed in proposals.values_mut() {
            let After::Starting(agent) = &proposed.caller.after else {
                continue;
            };
            if waits(&agent.id) {
                starting_agents.insert(agent.id.clone(), (**agent).clone());
            } else {
                proposed.caller.after = After::Report;
            }
        }
    }

    /// The setup agents whose design waits in an open proposal, by id.
    pub(crate) fn kept_setup_agents(&self) -> Vec<String> {
        let state = self.state();
        let starting = state.proposals.values().filter_map(|proposed| {
            let After::Starting(agent) = &proposed.caller.after else {
                return None;
            };
            Some(agent.id.clone())
        });
        starting.collect()
    }

    /// Show every proposal that waits on the user, as when it was first
    /// shown. The window and the chat keep one card per id, so showing one
    /// again is harmless.
    pub(crate) fn show_waiting(&self) {
        let proposals: Vec<(SpecialistProposalId, ProjectSpecialist)> = self
            .state()
            .proposals
            .iter()
            .map(|(id, proposed)| (id.clone(), proposed.specialist.clone()))
            .collect();
        for (proposal, specialist) in proposals {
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
