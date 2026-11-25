//! What waits on the user, kept with the project until it is settled: the
//! agents proposed to them, the dispatches held until they connect a model,
//! and the news for the Project Agent that has nowhere to go yet.
//!
//! A design the user's autonomy setting does not let the Project Agent
//! save is proposed ([`Service::propose`]); a dispatch whose agent needs a
//! model the user has not connected is held ([`Service::hold`]). Neither
//! call waits for the user: each is told at once, and what the user does
//! comes to the Project Agent later as a message ([`Service::tell_later`]).
//! So each is kept in [`WAITING_FILE`] from the moment it is made until it
//! is settled, and the words its call was given stay true across a close.
//! The agent creator's run is over by the time its design waits: its task
//! ended when it handed the design back, so nothing in Leviath waits with
//! it.
//!
//! Reopening the project takes each back ([`Service::restore_waiting`],
//! with the tasks left running), as it was and under its same id: a held
//! dispatch's request to the user is open again and starts nothing until
//! they act. Each OpenConversation shows everything still waiting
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

use polywright_backend::tools::{DispatchArgs, ProposedAgent};
use polywright_core::capability::{CapabilityStatus, ContentNeed};
use polywright_core::conversation::{ConversationKind, MessageContent, NoticeTone, Role};
use polywright_core::creation::AgentOutcome;
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::worker::Event;
use polywright_core::{CapabilityRequestId, ConversationId, SpecialistProposalId};
use serde::{Deserialize, Serialize};

use crate::capabilities::{Held, Request};
use crate::conversation::Conversation;
use crate::ledger::Ledger;
use crate::service::{Service, State};
use crate::specialists::{ANSWERED, Proposed, saved};
use crate::tasks::{After, Caller};

/// Where what waits on the user is kept, relative to `.polywright/`.
pub(crate) const WAITING_FILE: &str = "local/waiting.json";

/// What the user is told when what was kept can't be read back.
pub(crate) const UNREAD: &str = "What waited for your answer (agent designs, and work held \
    for a model) couldn't be read back, so it isn't shown again. Ask the Project Agent for \
    anything you still want.";

/// Everything kept.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Waiting {
    /// The proposed agents, by proposal.
    proposals: BTreeMap<SpecialistProposalId, KeptProposal>,
    /// The dispatches held for a model, by the request that holds each.
    held: BTreeMap<CapabilityRequestId, KeptHeld>,
    /// News for the Project Agent that no conversation of its was open to
    /// take, oldest first.
    news: Vec<String>,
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
            hookup: self.hookup,
            manifest: self.manifest,
        }
    }
}

/// A dispatch held for a model, with the request to the user that holds
/// it, as it is kept. Only the Project Agent's own dispatches are held, so
/// it starts as one ([`After::Report`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct KeptHeld {
    /// What the request is for, such as the agent's name.
    for_what: String,
    /// The content a model must handle.
    needs: Vec<ContentNeed>,
    /// Where it stood.
    status: CapabilityStatus,
    /// The conversation that dispatched it.
    conversation: ConversationId,
    /// The dispatch_specialist call, answered once it was held.
    call: String,
    /// What it asked for.
    args: DispatchArgs,
    /// The agent, as it was dispatched.
    specialist: ProjectSpecialist,
}

impl KeptHeld {
    /// The request again, holding its dispatch.
    fn request(self) -> Request {
        Request {
            for_what: self.for_what,
            needs: self.needs,
            status: self.status,
            conversation: self.conversation.clone(),
            held: Some(Held {
                conversation: self.conversation,
                call: self.call,
                args: self.args,
                after: After::Report,
                specialist: self.specialist,
            }),
            script: None,
            approved: None,
            signing_in: false,
            found: None,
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

/// Whether `saved` is `proposed` as accepting it saves it.
fn accepted(saved: &ProjectSpecialist, proposed: &ProjectSpecialist) -> bool {
    *saved
        == ProjectSpecialist {
            stages: Vec::new(),
            created_at: saved.created_at,
            ..proposed.clone()
        }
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
            hookup: proposed.hookup.clone(),
            manifest: proposed.manifest.clone(),
        };
        self.kept
            .change(|waiting| waiting.proposals.insert(id.clone(), kept));
    }

    /// The proposal `id` is answered: it is no longer kept.
    pub(crate) fn forget_proposal(&self, id: &SpecialistProposalId) {
        self.kept.change(|waiting| waiting.proposals.remove(id));
    }

    /// Keep the request `id`, `request`, while it is open, when it holds a
    /// dispatch.
    pub(crate) fn keep_held(&self, id: &CapabilityRequestId, request: &Request) {
        let Some(held) = &request.held else {
            return;
        };
        let kept = KeptHeld {
            for_what: request.for_what.clone(),
            needs: request.needs.clone(),
            status: request.status.clone(),
            conversation: held.conversation.clone(),
            call: held.call.clone(),
            args: held.args.clone(),
            specialist: held.specialist.clone(),
        };
        self.kept
            .change(|waiting| waiting.held.insert(id.clone(), kept));
    }

    /// The request `id` closed: what it held is no longer kept.
    pub(crate) fn forget_held_dispatch(&self, id: &CapabilityRequestId) {
        self.kept.change(|waiting| waiting.held.remove(id));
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
    /// up, so its agents whose design waits stay waiting. A proposal whose
    /// agent the user's own accept saved counts as answered: a setup agent
    /// is made ([`Service::agents_left_designing`]), and the Project Agent
    /// hears of one it asked for. One whose agent changed otherwise is let
    /// go, saying so. A held dispatch's request is open again, in its
    /// conversation, read back if it is not open.
    pub(crate) fn restore_waiting(&self) {
        if self.kept.ledger.unread() {
            self.warn(UNREAD.to_string());
        }
        let kept = self.kept.ledger.lock().clone();
        for (id, kept) in kept.proposals {
            let now = self.project_specialist(&kept.specialist.id);
            if let Some(agent) = now.as_ref().filter(|now| accepted(now, &kept.specialist)) {
                self.forget_proposal(&id);
                if kept.starting.is_none() {
                    let said = saved(agent, &kept.routing, "The user accepted it");
                    self.hold_news(format!("{ANSWERED} {said}"));
                }
                continue;
            }
            if now != kept.before {
                self.forget_proposal(&id);
                self.warn(format!(
                    "The design of the {} agent that waited for your answer isn't proposed \
                     again: the project's agent with its id changed since it was proposed.",
                    kept.specialist.name
                ));
                continue;
            }
            self.state().proposals.insert(id, kept.proposed());
        }
        for (id, held) in kept.held {
            let mut state = self.state();
            let records = || self.store.load_transcript(&held.conversation);
            state
                .conversations
                .entry(held.conversation.clone())
                .or_insert_with(|| Conversation::reopened(records().unwrap_or_default()));
            state.capabilities.insert(id, held.request());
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

    /// Show everything that waits on the user: each proposal, and each
    /// request that holds a dispatch, as when it was first shown. The
    /// window and the chat keep one card per id, so showing one again is
    /// harmless.
    pub(crate) fn show_waiting(&self) {
        let (proposals, requests) = {
            let state = self.state();
            let proposals: Vec<(SpecialistProposalId, ProjectSpecialist)> = state
                .proposals
                .iter()
                .map(|(id, proposed)| (id.clone(), proposed.specialist.clone()))
                .collect();
            let requests: Vec<(CapabilityRequestId, Request)> = state
                .capabilities
                .iter()
                .filter(|(_, request)| request.held.is_some())
                .map(|(id, request)| (id.clone(), request.clone()))
                .collect();
            (proposals, requests)
        };
        for (proposal, specialist) in proposals {
            self.emit(Event::SpecialistProposed {
                proposal,
                specialist,
                issues: Vec::new(),
            });
        }
        for (request, open) in requests {
            self.emit(Event::CapabilityNeeded {
                request,
                holds: open.holds(),
                for_what: open.for_what,
                needs: open.needs,
                status: open.status,
            });
        }
    }

    /// Post `text` as a warning in the conversation the user has open, or
    /// in `fallback` before any is.
    pub(crate) fn notice_open(&self, fallback: &ConversationId, text: String) {
        let mut state = self.state();
        let id = state.current.clone().unwrap_or(fallback.clone());
        let conversation = crate::turn::conversation(&mut state, &id);
        let notice = MessageContent::Notice {
            text,
            tone: NoticeTone::Warning,
        };
        self.post(&id, conversation, Role::System, notice);
    }
}

#[cfg(test)]
mod tests;
