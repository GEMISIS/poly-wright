//! Panel proposals: what a panel would be, agreed with the user in a
//! conversation of its own before anything is built
//! ([`polywright_core::panel_proposal`]).
//!
//! A proposal starts at a gesture of the user's
//! ([`ProposalCommand::Start`]) and at no other time. Its record is kept
//! in a ledger ([`Proposals`]) on this machine, with its conversation's
//! transcript and its draft spec beside it, under `.polywright/local/`:
//! none of it is the project's, and nothing reaches the project until the
//! panel is built. Read back when the project opens, the proposals are
//! only listed ([`Service::list_proposals`]); no turn starts for one until
//! the user writes in it.
//!
//! The Panel Proposer talks with the user in the proposal's own
//! conversation, which the service runs as it runs any other
//! ([`crate::turn`]): it is never the open conversation, so the project's
//! chat stays where it is, and both can have a turn running. Its two
//! tools are answered here: `set_proposal` keeps the brief once it holds
//! together ([`brief`]), and `draft_panel` keeps a draft spec once it
//! passes the check a built panel's passes, over the project's model and
//! what the brief says is made first ([`draft`]).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use polywright_backend::tools::{DraftPanelArgs, SetProposalArgs};
use polywright_core::clock::Timestamp;
use polywright_core::conversation::ConversationKind;
use polywright_core::panel::{self, PanelStorage};
use polywright_core::panel_proposal::{Draft, PanelProposal, ProposalId, ProposalState};
use polywright_core::store::TranscriptRecord;
use polywright_core::worker::{Event, ProposalCommand, ProposalEvent, Subject};
use polywright_core::{ConversationId, MARKER_DIR};
use serde::{Deserialize, Serialize};

use crate::calls::NO_STATE;
use crate::context;
use crate::conversation::Conversation;
use crate::ledger::Ledger;
use crate::service::Service;

mod brief;
pub(crate) mod build;
mod draft;
pub(crate) mod needs;
mod request;
mod route;
pub(crate) mod set;

pub(crate) use brief::command_key;
pub(crate) use needs::{NAMES, linked};
pub(crate) use route::{IN_PLACE, rework_refused, reworked};

/// The proposals' ledger, relative to `.polywright/`.
pub(crate) const PROPOSALS_FILE: &str = "local/panel_proposals.json";
/// Where each proposal's conversation and draft are kept, relative to
/// `.polywright/`: a folder per proposal.
pub(crate) const PROPOSALS_DIR: &str = "local/panel-proposals";
/// A proposal's conversation, in its folder.
pub(crate) const TRANSCRIPT_FILE: &str = "chat.jsonl";
/// A proposal's draft spec as last checked, in its folder.
pub(crate) const DRAFT_FILE: &str = "draft.yaml";
/// In it, what the Project Agent passed on when it opened the proposal.
pub(crate) const PASSED_FILE: &str = "passed.md";

/// Why a proposal with nothing asked is refused.
pub(crate) const NOTHING_ASKED: &str = "Say what the panel should be for first.";
/// What a command about a proposal that is gone is told.
pub(crate) const NO_SUCH_PROPOSAL: &str = "That proposal is no longer there.";
/// What the proposer is told when its conversation has no proposal (it
/// was thrown away while it worked).
pub(crate) const PROPOSAL_GONE: &str =
    "This proposal was thrown away: there is nothing to write. End your turn.";

/// The proposals as the ledger keeps them.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Kept {
    /// Every proposal, oldest first.
    #[serde(default)]
    proposals: Vec<PanelProposal>,
}

/// The project's panel proposals, kept for a restart.
#[derive(Debug)]
pub(crate) struct Proposals {
    /// Their records.
    ledger: Ledger<Kept>,
    /// Where each one's folder is.
    dir: PathBuf,
}

impl Proposals {
    /// The proposals of the project at `root`.
    pub(crate) fn new(root: &Path) -> Self {
        Self {
            ledger: Ledger::new(root, PROPOSALS_FILE, "the panel proposals"),
            dir: root.join(MARKER_DIR).join(PROPOSALS_DIR),
        }
    }

    /// Every proposal, oldest first.
    pub(crate) fn all(&self) -> Vec<PanelProposal> {
        self.ledger.lock().proposals.clone()
    }

    /// The proposal `id`.
    pub(crate) fn get(&self, id: &ProposalId) -> Option<PanelProposal> {
        self.all().into_iter().find(|proposal| proposal.id == *id)
    }

    /// The proposal discussed in `conversation`.
    pub(crate) fn of(&self, conversation: &ConversationId) -> Option<PanelProposal> {
        self.all()
            .into_iter()
            .find(|proposal| proposal.conversation == *conversation)
    }

    /// Keep `proposal`, new or in place of the one with its id.
    pub(crate) fn put(&self, proposal: PanelProposal) {
        let mut kept = self.ledger.lock();
        match kept.proposals.iter_mut().find(|own| own.id == proposal.id) {
            Some(own) => *own = proposal,
            None => kept.proposals.push(proposal),
        }
        self.ledger.save(&kept);
    }

    /// Change the proposal `id` with `change`, and keep it: the proposal
    /// as it then is, or `None` when it is gone.
    pub(crate) fn change(
        &self,
        id: &ProposalId,
        change: impl FnOnce(&mut PanelProposal),
    ) -> Option<PanelProposal> {
        let mut proposal = self.get(id)?;
        change(&mut proposal);
        self.put(proposal.clone());
        Some(proposal)
    }

    /// Forget the proposal `id`, with its conversation and its draft: the
    /// proposal it was.
    pub(crate) fn remove(&self, id: &ProposalId) -> Option<PanelProposal> {
        let removed = {
            let mut kept = self.ledger.lock();
            let at = kept.proposals.iter().position(|own| own.id == *id)?;
            let removed = kept.proposals.remove(at);
            self.ledger.save(&kept);
            let talk = &removed.conversation;
            let next = kept.proposals.iter().find(|own| own.conversation == *talk);
            if let Some(next) = next {
                self.hand_on(id, &next.id);
            }
            removed
        };
        // A folder that can't be removed is left: nothing reads it again.
        let _ = std::fs::remove_dir_all(self.folder(id));
        Some(removed)
    }

    /// The folder of the proposal `id`: its id as a file name, so one
    /// written by hand can name no place outside the proposals' folder.
    pub(crate) fn folder(&self, id: &ProposalId) -> PathBuf {
        let name: String =
            id.0.chars()
                .map(|c| match c {
                    'a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-' => c,
                    _ => '_',
                })
                .collect();
        self.dir.join(name)
    }

    /// Where the proposal `id`'s conversation is kept.
    pub(crate) fn transcript(&self, id: &ProposalId) -> PathBuf {
        self.folder(id).join(TRANSCRIPT_FILE)
    }

    /// The proposal `id`'s conversation as kept: its records, in order;
    /// none when it was never written, and a line that can't be read is
    /// passed over.
    pub(crate) fn records(&self, id: &ProposalId) -> Vec<TranscriptRecord> {
        let text = std::fs::read_to_string(self.transcript(id)).unwrap_or_default();
        text.lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    /// Where the proposal `id`'s draft spec is kept.
    pub(crate) fn draft_file(&self, id: &ProposalId) -> PathBuf {
        self.folder(id).join(DRAFT_FILE)
    }

    /// Keep what the Project Agent passed on when it opened the proposal
    /// `id`. One that can't be written is done without: the proposer has
    /// the user's own words.
    pub(crate) fn keep_passed(&self, id: &ProposalId, passed: &str) {
        let file = self.folder(id).join(PASSED_FILE);
        let _ = std::fs::create_dir_all(self.folder(id));
        let _ = std::fs::write(file, passed);
    }

    /// What the Project Agent passed on when it opened the proposal `id`,
    /// when it did.
    pub(crate) fn passed(&self, id: &ProposalId) -> Option<String> {
        std::fs::read_to_string(self.folder(id).join(PASSED_FILE)).ok()
    }

    /// The proposal `id`'s draft spec as last checked, when it has one.
    pub(crate) fn draft_text(&self, id: &ProposalId) -> Option<String> {
        std::fs::read_to_string(self.draft_file(id)).ok()
    }
}

impl Service {
    /// What the user asked about a panel proposal: each is their gesture.
    pub(crate) fn proposal_command(self: &Arc<Self>, command: ProposalCommand) {
        if !self.legacy_panels() {
            return self.proposals_gone();
        }
        match command {
            ProposalCommand::Start { words, reworks } => self.start_proposal(&words, reworks),
            ProposalCommand::Open(id) => self.open_proposal(&id),
            ProposalCommand::Build(id) => self.build_proposal(&id),
            ProposalCommand::Park(id) => self.park_proposal(&id),
            ProposalCommand::Discard(id) => self.discard_proposal(&id),
        }
    }

    /// Tell the UI every proposal the project keeps. With the proposal
    /// window retired ([`crate::retired_panels`]) the ones a project kept
    /// are left where they are, unread, and nothing is listed.
    pub(crate) fn list_proposals(&self) {
        if !self.legacy_panels() {
            return;
        }
        let proposals = self.panels.proposals.all();
        self.emit(Event::Proposal(ProposalEvent::Listed(proposals)));
    }

    /// Whether the project has the panel `id`, committed or kept on this
    /// machine.
    pub(crate) fn panel_there(&self, id: &str) -> bool {
        let root = &self.project.root;
        panel::valid_panel_id(id)
            && [PanelStorage::Committed, PanelStorage::Local]
                .into_iter()
                .any(|storage| panel::panel_path(root, storage, id).is_file())
    }

    /// Start: propose a panel for `words`, the user's own, reworking the
    /// panel `reworks` when they named one. Its conversation is made
    /// beside the open one, which stays open, and the proposer's first
    /// turn starts on the user's words.
    fn start_proposal(self: &Arc<Self>, words: &str, reworks: Option<String>) {
        let origin = self.state().current.clone();
        if let Err(why) = self.begin_proposal(origin.clone(), words, reworks, None, false) {
            let subject = Subject::Conversation(origin.unwrap_or_default());
            self.refuse(subject, why);
        }
    }

    /// Open a proposal asked from the conversation `origin` for `words`,
    /// the user's own, reworking the panel `reworks` when one is named,
    /// with what the Project Agent `passed` on when it opened it; or why
    /// none was opened. As a `set`, it is the first of several panels
    /// proposed together ([`set`]).
    pub(crate) fn begin_proposal(
        self: &Arc<Self>,
        origin: Option<ConversationId>,
        words: &str,
        reworks: Option<String>,
        passed: Option<&str>,
        set: bool,
    ) -> Result<PanelProposal, String> {
        if !self.store.exists() {
            return Err(NO_STATE.to_string());
        }
        let words = words.trim();
        if words.is_empty() {
            return Err(NOTHING_ASKED.to_string());
        }
        if let Some(panel) = reworks.as_deref().filter(|panel| !self.panel_there(panel)) {
            return Err(format!("There is no panel {panel} to rework."));
        }
        Ok(self.opened_proposal(origin, words, reworks, passed, set))
    }

    /// Open the proposal that [`Service::begin_proposal`] describes, with
    /// nothing left to check: kept, shown, and the proposer's first turn
    /// started on `words`.
    pub(crate) fn opened_proposal(
        self: &Arc<Self>,
        origin: Option<ConversationId>,
        words: &str,
        reworks: Option<String>,
        passed: Option<&str>,
        set: bool,
    ) -> PanelProposal {
        let proposal = PanelProposal {
            id: ProposalId::generate(),
            words: words.to_string(),
            reworks,
            origin,
            conversation: ConversationId::generate(),
            brief: None,
            draft: None,
            state: ProposalState::Open,
            made: 0,
            set,
            left: Vec::new(),
            at: Timestamp::now(),
        };
        // Kept before its conversation's first record, which is written
        // into its folder.
        self.panels.proposals.put(proposal.clone());
        if let Some(passed) = passed {
            self.panels.proposals.keep_passed(&proposal.id, passed);
        }
        {
            let mut state = self.state();
            let conversation = self.fresh(&proposal.conversation, ConversationKind::PanelProposal);
            state
                .conversations
                .insert(proposal.conversation.clone(), conversation);
        }
        self.list_proposals();
        self.show_proposal(&proposal);
        self.send_attached(
            &proposal.conversation,
            words.to_string(),
            None,
            None,
            Vec::new(),
        );
        proposal
    }

    /// Open: show the proposal `id` again, its conversation read back when
    /// this session has not had it yet. One set aside is open again. No
    /// turn starts: the proposer works when the user next writes.
    fn open_proposal(&self, id: &ProposalId) {
        let Some(proposal) = self.panels.proposals.get(id) else {
            return self.refuse(Subject::Settings, NO_SUCH_PROPOSAL.to_string());
        };
        // One set aside is open again, with every panel of its set.
        let proposals = &self.panels.proposals;
        let members = proposals.members(&proposal.conversation);
        let parked = members
            .iter()
            .filter(|member| member.state == ProposalState::Parked);
        let mut opened = false;
        for member in parked {
            proposals.change(&member.id, |member| member.state = ProposalState::Open);
            opened = true;
        }
        if opened {
            self.list_proposals();
        }
        let proposal = PanelProposal {
            state: match proposal.state {
                ProposalState::Parked => ProposalState::Open,
                state => state,
            },
            ..proposal
        };
        // The talk is kept with the first panel of its set.
        let home = members.first().map_or(id, |first| &first.id);
        {
            let mut state = self.state();
            let conversations = &mut state.conversations;
            conversations
                .entry(proposal.conversation.clone())
                .or_insert_with(|| {
                    let records = self.panels.proposals.records(home);
                    Conversation {
                        // Whatever its transcript says, or doesn't: it is
                        // the proposer's.
                        kind: ConversationKind::PanelProposal,
                        ..Conversation::reopened(records)
                    }
                });
        }
        self.show_proposal(&proposal);
    }

    /// Tell the UI `proposal`'s conversation so far and its draft.
    fn show_proposal(&self, proposal: &PanelProposal) {
        let messages = {
            let state = self.state();
            state
                .conversations
                .get(&proposal.conversation)
                .map(|conversation| context::messages(&conversation.records))
                .unwrap_or_default()
        };
        self.emit(Event::Proposal(ProposalEvent::Opened {
            proposal: proposal.id.clone(),
            conversation: proposal.conversation.clone(),
            messages,
            draft: self.panels.proposals.draft_text(&proposal.id),
        }));
    }

    /// Stop the turn the proposer is running in `conversation`, if any.
    fn stop_proposer(&self, conversation: &ConversationId) {
        let state = self.state();
        let running = state
            .conversations
            .get(conversation)
            .and_then(|conversation| conversation.running.as_ref());
        if let Some(turn) = running {
            turn.cancel.cancel();
        }
    }

    /// Park: set the proposal `id` aside. It is kept as it is, and its
    /// proposer stops.
    fn park_proposal(&self, id: &ProposalId) {
        let parked = self.panels.proposals.change(id, |proposal| {
            proposal.state = ProposalState::Parked;
        });
        let Some(proposal) = parked else {
            return self.refuse(Subject::Settings, NO_SUCH_PROPOSAL.to_string());
        };
        // The other panels of its set that are open go with it.
        let proposals = &self.panels.proposals;
        for member in proposals.members(&proposal.conversation) {
            if member.state == ProposalState::Open {
                proposals.change(&member.id, |member| member.state = ProposalState::Parked);
            }
        }
        self.stop_proposer(&proposal.conversation);
        self.list_proposals();
    }

    /// Discard: throw the proposal `id` away, with its conversation and
    /// its draft. Its proposer stops; what it still writes is dropped
    /// ([`Service::keep_proposal_record`]).
    fn discard_proposal(&self, id: &ProposalId) {
        let Some(proposal) = self.panels.proposals.remove(id) else {
            return self.refuse(Subject::Settings, NO_SUCH_PROPOSAL.to_string());
        };
        // The proposer goes on for the panels of its set that are left.
        if self.panels.proposals.of(&proposal.conversation).is_none() {
            self.stop_proposer(&proposal.conversation);
        }
        self.list_proposals();
    }

    /// Keep `record` of the proposer's conversation `id` with its
    /// proposal, never among the project's conversations: a proposal's
    /// talk is not the project's. One whose proposal was thrown away is
    /// dropped.
    pub(crate) fn keep_proposal_record(&self, id: &ConversationId, record: &TranscriptRecord) {
        let Some(proposal) = self.panels.proposals.of(id) else {
            return;
        };
        let path = self.panels.proposals.transcript(&proposal.id);
        let line = serde_json::to_string(record).expect("a transcript record always serializes");
        if let Err(error) = polywright_core::files::append_line(&path, &line) {
            tracing::warn!(%error, proposal = %proposal.id.0, "a proposal's conversation could not be kept");
        }
    }

    /// set_proposal: keep the brief the proposer wrote for the proposal
    /// discussed in `conversation`, once it holds together; what is wrong
    /// with it otherwise, for the proposer to fix.
    pub(crate) fn set_proposal(
        &self,
        conversation: &ConversationId,
        args: SetProposalArgs,
    ) -> Result<String, String> {
        let proposals = &self.panels.proposals;
        let (proposal, fresh) = self.brief_member(conversation, &args.panel_id)?;
        let mut problems = self.brief_problems(&proposal, &args);
        problems.extend(self.shared_problems(&proposal, &args));
        if !problems.is_empty() {
            return Err(format!("{}\n- {}", brief::FIX_BRIEF, problems.join("\n- ")));
        }
        // A panel new to its set joins it.
        if fresh {
            proposals.put(proposal.clone());
        }
        // A proposal written again says anew what is still to be made.
        proposals.change(&proposal.id, |proposal| {
            proposal.brief = Some(args);
            proposal.made = 0;
        });
        self.list_proposals();
        Ok(brief::KEPT.to_string())
    }

    /// draft_panel: keep the draft spec the proposer wrote for the
    /// proposal discussed in `conversation`, once it passes the check, and
    /// have it drawn; every problem with it otherwise, each with its fix.
    pub(crate) fn draft_panel(
        &self,
        conversation: &ConversationId,
        args: &DraftPanelArgs,
    ) -> Result<String, String> {
        let proposals = &self.panels.proposals;
        let proposal = self.draft_member(conversation, &args.spec)?;
        let notes = self.check_draft(&proposal, &args.spec)?;
        let path = proposals.draft_file(&proposal.id);
        polywright_core::files::write_atomic(&path, args.spec.as_bytes())
            .map_err(|error| format!("{}{error}", draft::NOT_KEPT))?;
        let revision = proposal
            .draft
            .as_ref()
            .map_or(1, |draft| draft.revision + 1);
        let hash = leviath_core::mime::sha256_hex(args.spec.as_bytes());
        proposals.change(&proposal.id, |proposal| {
            proposal.draft = Some(Draft { revision, hash });
        });
        self.list_proposals();
        self.emit(Event::Proposal(ProposalEvent::Drafted {
            proposal: proposal.id.clone(),
            revision,
            spec: args.spec.clone(),
        }));
        Ok(draft::passed(revision, &notes))
    }
}

#[cfg(test)]
mod build_tests;
#[cfg(test)]
mod needs_tests;
#[cfg(test)]
mod route_tests;
#[cfg(test)]
mod set_tests;
#[cfg(test)]
mod tests;
