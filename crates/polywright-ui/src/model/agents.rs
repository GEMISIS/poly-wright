//! The project's agents, the specialists the agent creator proposes, and the
//! requests for a model that can handle some content.
//!
//! The Agents page reads [`Agents::list`]. The drawer's conversation shows
//! each [`Proposal`] and [`Request`] as a card at the point it arrived:
//! [`Proposal::after`] and [`Request::after`] count the conversation's
//! messages then, so a card sits after the message it followed.
//!
//! A request moves through [`Step`]s as the worker reports them. What the
//! user sent and has no answer to yet is [`Request::sent`]; what they set
//! aside is [`Request::closed`]; a refusal is kept until they act again.

use std::collections::BTreeSet;

use polywright_core::capability::{
    CapabilityStatus, ConnectHow, ContentNeed, ModelRoute, ProviderOffer, ScoutFinding,
};
use polywright_core::specialist::{AgentSummary, ProjectSpecialist};
use polywright_core::{CapabilityRequestId, Command, SpecialistProposalId};

/// What the shell knows about agents.
#[derive(Debug, Default)]
pub(crate) struct Agents {
    /// Every agent, built in first, once the worker has listed them.
    pub(crate) list: Option<Vec<AgentSummary>>,
    /// Whether a list was asked for and has not arrived.
    pub(crate) loading: bool,
    /// Why listing or removing agents was refused, until the user tries
    /// again.
    pub(crate) refusal: Option<String>,
    /// The project specialists being removed, by id.
    pub(crate) removing: BTreeSet<String>,
    /// The project agents being updated to the new kind of agent, or put
    /// back, by id, until the worker lists the agents again.
    pub(crate) updating: BTreeSet<String>,
    /// The specialists the agent creator proposed, oldest first.
    pub(crate) proposals: Vec<Proposal>,
    /// The requests for a capable model, oldest first.
    pub(crate) requests: Vec<Request>,
    /// Sign-in pages to open in the browser, oldest first.
    urls: Vec<String>,
}

/// A specialist the agent creator designed, for the user to accept or
/// decline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Proposal {
    /// The proposal.
    pub(crate) id: SpecialistProposalId,
    /// The specialist it would save.
    pub(crate) specialist: ProjectSpecialist,
    /// What validating its graph found; empty when it is valid.
    pub(crate) issues: Vec<String>,
    /// How many of the conversation's messages came before it.
    pub(crate) after: usize,
    /// Where the user's decision stands.
    pub(crate) state: ProposalState,
    /// Why accepting or declining was refused, until the user decides again.
    pub(crate) refusal: Option<String>,
}

/// Where the user's decision on a proposal stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProposalState {
    /// Waiting for the user.
    Open,
    /// Accepted; waiting for the worker to save it.
    Accepting,
    /// Saved with the project.
    Accepted,
    /// Declined.
    Declined,
}

/// A task's need for a model that can handle some content.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Request {
    /// The request.
    pub(crate) id: CapabilityRequestId,
    /// What it is for, such as "Mesh checker".
    pub(crate) for_what: String,
    /// The content it needs a model to handle.
    pub(crate) needs: Vec<ContentNeed>,
    /// How many of the conversation's messages came before it.
    pub(crate) after: usize,
    /// Where it stands.
    pub(crate) step: Step,
    /// What the user sent and has no answer to yet.
    pub(crate) sent: Option<Sent>,
    /// How the user set it aside, if they did.
    pub(crate) closed: Option<Closed>,
    /// Why the last thing the user did was refused, until they act again.
    pub(crate) refusal: Option<String>,
    /// How the user last asked to connect a service for it, so a sign-in
    /// that failed can be tried again.
    pub(crate) connecting: Option<ConnectHow>,
    /// Where the worker last said it stands, so a request it shows again
    /// as it was is told from news.
    pub(crate) shown: CapabilityStatus,
}

/// Where a request stands.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Step {
    /// A model the user already has fits.
    Available(ModelRoute),
    /// A service the user has not connected has models that fit.
    Connect(ProviderOffer),
    /// Nothing known fits: the web could be searched, with the user's
    /// consent.
    Research,
    /// The web is being searched, since this egui time.
    Scouting {
        /// When it started.
        since: f64,
    },
    /// The search found this.
    Found(ScoutFinding),
    /// The search found nothing.
    NothingFound,
    /// The user finishes signing in in their browser.
    SignIn {
        /// The sign-in page.
        url: String,
        /// A code to enter there, if the service asks for one.
        code: Option<String>,
    },
    /// Met: tasks route to this model.
    Connected(ModelRoute),
}

/// What the user sent about a request that has no answer yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sent {
    /// Connecting a service (or approving its script), then checking its
    /// models.
    Connecting,
    /// Asking for a browser sign-in.
    SigningIn,
    /// Allowing web research: installing the web tools and starting.
    Researching,
}

/// How the user set a request aside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Closed {
    /// Not now, to searching the web.
    NotNow,
    /// Declined the script the search found.
    ScriptDeclined,
    /// Dismissed it.
    Dismissed,
}

impl Request {
    /// Whether nothing more is asked of the user: a model fits, or they set
    /// it aside.
    pub(crate) fn settled(&self) -> bool {
        self.closed.is_some() || matches!(self.step, Step::Available(_) | Step::Connected(_))
    }
}

impl Proposal {
    /// Whether the user has decided, and the worker agreed.
    pub(crate) fn settled(&self) -> bool {
        matches!(
            self.state,
            ProposalState::Accepted | ProposalState::Declined
        )
    }
}

/// The step a capability check's `status` calls for.
fn step_for(status: CapabilityStatus) -> Step {
    match status {
        CapabilityStatus::Available { route } => Step::Available(route),
        CapabilityStatus::NeedsProvider { offer } => Step::Connect(offer),
        CapabilityStatus::Unknown => Step::Research,
    }
}

impl Agents {
    /// Every agent, as the worker listed them. A specialist being removed
    /// is gone once it is not. A proposal is not saved by being listed: a
    /// redesign keeps its agent's id, so the list held it before the save
    /// ([`Agents::accepted`]).
    pub(crate) fn listed(&mut self, list: Vec<AgentSummary>) {
        self.removing
            .retain(|id| list.iter().any(|agent| &agent.id == id));
        self.updating.clear();
        self.loading = false;
        self.refusal = None;
        self.list = Some(list);
    }

    /// The worker saved the specialist proposal `id` proposed, as the
    /// answer to the user's accept: its card folds to "Added".
    pub(crate) fn accepted(&mut self, id: &SpecialistProposalId) {
        if let Some(proposal) = self.proposal(id) {
            proposal.state = ProposalState::Accepted;
            proposal.refusal = None;
        }
    }

    /// The agent creator proposed `specialist`, after `after` messages. The
    /// worker shows every proposal still waiting each time a conversation
    /// opens: one the shell already holds keeps its card, its place and
    /// where the user's decision stands, taking only its design again.
    pub(crate) fn proposed(&mut self, proposal: Proposal) {
        match self.proposal(&proposal.id) {
            Some(known) => {
                known.specialist = proposal.specialist;
                known.issues = proposal.issues;
            }
            None => self.proposals.push(proposal),
        }
    }

    /// The request `id`, if the shell knows it.
    fn request(&mut self, id: &CapabilityRequestId) -> Option<&mut Request> {
        self.requests.iter_mut().find(|request| &request.id == id)
    }

    /// The proposal `id`, if the shell knows it.
    fn proposal(&mut self, id: &SpecialistProposalId) -> Option<&mut Proposal> {
        self.proposals
            .iter_mut()
            .find(|proposal| &proposal.id == id)
    }

    /// A capability check answered `status` for `request`, after `after`
    /// messages: a new card, or a known one checked again.
    pub(crate) fn needed(
        &mut self,
        id: CapabilityRequestId,
        for_what: String,
        needs: Vec<ContentNeed>,
        status: CapabilityStatus,
        after: usize,
    ) {
        // The worker shows every request still open again each time a
        // conversation opens: one shown as it was keeps where the user's
        // answer stands.
        if let Some(request) = self.request(&id)
            && request.shown == status
            && request.needs == needs
            && request.for_what == for_what
        {
            return;
        }
        let step = step_for(status.clone());
        if let Some(request) = self.request(&id) {
            request.shown = status;
            request.step = step;
            request.needs = needs;
            request.for_what = for_what;
            request.sent = None;
            request.closed = None;
            request.refusal = None;
            return;
        }
        self.requests.push(Request {
            id,
            for_what,
            needs,
            after,
            step,
            sent: None,
            closed: None,
            refusal: None,
            connecting: None,
            shown: status,
        });
    }

    /// `request` moved on to `step`: whatever was sent is answered.
    pub(crate) fn stepped(&mut self, id: &CapabilityRequestId, step: Step) {
        if let Some(request) = self.request(id) {
            request.step = step;
            request.sent = None;
            request.refusal = None;
        }
    }

    /// Connecting `request` needs a browser sign-in at `url`, which opens.
    pub(crate) fn sign_in(&mut self, id: &CapabilityRequestId, url: String, code: Option<String>) {
        if self.request(id).is_none() {
            return;
        }
        if crate::views::messages::safe_url(&url) {
            self.urls.push(url.clone());
        }
        self.stepped(id, Step::SignIn { url, code });
    }

    /// Open `url` in the browser on the next frame: a sign-in the user
    /// started from Settings. One that is not a web address is dropped.
    pub(crate) fn open_url(&mut self, url: String) {
        if crate::views::messages::safe_url(&url) {
            self.urls.push(url);
        }
    }

    /// The sign-in pages to open since the last call.
    pub(crate) fn take_urls(&mut self) -> Vec<String> {
        std::mem::take(&mut self.urls)
    }

    /// Something about `request` was refused: nothing waits on it, it is
    /// open again, and the reason shows.
    pub(crate) fn request_refused(&mut self, id: &CapabilityRequestId, message: String) {
        if let Some(request) = self.request(id) {
            request.sent = None;
            request.closed = None;
            request.refusal = Some(message);
        }
    }

    /// Accepting or declining `proposal` was refused: it waits for the user
    /// again, with the reason.
    pub(crate) fn proposal_refused(&mut self, id: &SpecialistProposalId, message: String) {
        if let Some(proposal) = self.proposal(id) {
            proposal.state = ProposalState::Open;
            proposal.refusal = Some(message);
        }
    }

    /// Whether listing or removing agents waits on the worker.
    pub(crate) fn waiting(&self) -> bool {
        self.loading || !self.removing.is_empty() || !self.updating.is_empty()
    }

    /// Listing or removing agents was refused.
    pub(crate) fn refused(&mut self, message: String) {
        self.loading = false;
        self.removing.clear();
        self.updating.clear();
        self.refusal = Some(message);
    }

    /// A conversation opened with `messages` in it: cards that need nothing
    /// more go, and the rest follow its history.
    pub(crate) fn reanchor(&mut self, messages: usize) {
        self.proposals.retain(|proposal| !proposal.settled());
        self.requests.retain(|request| !request.settled());
        for proposal in &mut self.proposals {
            proposal.after = messages;
        }
        for request in &mut self.requests {
            request.after = messages;
        }
    }

    /// The user is acting on what `command` is about again: drop the
    /// refusal shown for it.
    pub(crate) fn retrying(&mut self, command: &Command) {
        match command {
            Command::LoadAgents
            | Command::RemoveSpecialist(_)
            | Command::UpdateAgents(_)
            | Command::UndoAgentUpdate(_) => self.refusal = None,
            Command::AcceptSpecialist(id) | Command::DeclineSpecialist(id) => {
                if let Some(proposal) = self.proposal(id) {
                    proposal.refusal = None;
                }
            }
            Command::ConnectProvider { request, .. }
            | Command::AllowWebResearch { request, .. }
            | Command::ApproveScript { request, .. }
            | Command::DismissCapability(request) => {
                if let Some(request) = self.request(request) {
                    request.refusal = None;
                }
            }
            _ => {}
        }
    }

    /// Show the pending state of `command` at once.
    pub(crate) fn pending(&mut self, command: &Command) {
        match command {
            Command::LoadAgents => self.loading = true,
            Command::RemoveSpecialist(id) => {
                self.removing.insert(id.clone());
            }
            Command::UndoAgentUpdate(id) => {
                self.updating.insert(id.clone());
            }
            Command::UpdateAgents(ids) => self.updating.extend(ids.iter().cloned()),
            Command::AcceptSpecialist(id) => self.decide(id, ProposalState::Accepting),
            Command::DeclineSpecialist(id) => self.decide(id, ProposalState::Declined),
            Command::ConnectProvider { request, how, .. } => {
                let sent = match how {
                    ConnectHow::SignIn { .. } => Sent::SigningIn,
                    _ => Sent::Connecting,
                };
                self.send(request, sent);
                if let Some(request) = self.request(request) {
                    request.connecting = Some(how.clone());
                }
            }
            Command::AllowWebResearch {
                request,
                allow: true,
                ..
            } => self.send(request, Sent::Researching),
            Command::AllowWebResearch { request, .. } => self.close(request, Closed::NotNow),
            Command::ApproveScript {
                request,
                approve: true,
            } => self.send(request, Sent::Connecting),
            Command::ApproveScript { request, .. } => self.close(request, Closed::ScriptDeclined),
            Command::DismissCapability(request) => self.close(request, Closed::Dismissed),
            _ => {}
        }
    }

    /// The user decided on `proposal`.
    fn decide(&mut self, id: &SpecialistProposalId, state: ProposalState) {
        if let Some(proposal) = self.proposal(id) {
            proposal.state = state;
        }
    }

    /// The user sent `sent` about `request`.
    fn send(&mut self, id: &CapabilityRequestId, sent: Sent) {
        if let Some(request) = self.request(id) {
            request.sent = Some(sent);
        }
    }

    /// The user set `request` aside.
    fn close(&mut self, id: &CapabilityRequestId, closed: Closed) {
        if let Some(request) = self.request(id) {
            request.closed = Some(closed);
        }
    }

    /// Forget everything waiting on the worker, which has stopped.
    pub(crate) fn worker_stopped(&mut self) {
        self.loading = false;
        self.removing.clear();
        self.updating.clear();
        for proposal in &mut self.proposals {
            if proposal.state == ProposalState::Accepting {
                proposal.state = ProposalState::Open;
            }
        }
        for request in &mut self.requests {
            request.sent = None;
        }
    }
}

#[cfg(test)]
mod tests;
