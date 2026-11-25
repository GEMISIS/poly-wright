//! A conversation's state: its transcript, and where its turn loop stands.
//!
//! The transcript records are the source of truth. The messages shown to the
//! user and the model history are both derived from them, and every record is
//! appended to the store when the project has state, so a reopened
//! conversation replays exactly what the model saw. The first record says
//! which agent it is with (the Project Creator's interview, in which mode),
//! so reopening one restores it.

use std::collections::VecDeque;
use std::sync::Arc;

use leviath_core::mime::Part;
use polywright_backend::tools::DispatchArgs;
use polywright_backend::{CancelToken, TurnItem};
use polywright_core::clock::Timestamp;
use polywright_core::conversation::{
    ConversationKind, CreatorMode, Message, MessageContent, Question, Role,
};
use polywright_core::store::TranscriptRecord;
use polywright_core::worker::{Event, Subject};
use polywright_core::{ActivityId, ConversationId, MessageId, QuestionId, TurnId};

use crate::budget::Budget;
use crate::context;
use crate::creator::Proposal;
use crate::first_step::StructureProposal;
use crate::generate::Generation;
use crate::service::{Service, State};

/// A running turn: one contiguous run of the loop, from TurnStarted to
/// TurnFinished.
#[derive(Debug, Clone)]
pub(crate) struct Turn {
    /// The turn's id.
    pub(crate) id: TurnId,
    /// Its "thinking" activity.
    pub(crate) activity: ActivityId,
    /// Stops it.
    pub(crate) cancel: CancelToken,
}

/// What a question asked by a tool call is for.
#[derive(Debug, Clone)]
pub(crate) enum Purpose {
    /// The agent's own question, from ask_user.
    Ask,
    /// Guide me's confirmation before a dispatch.
    Dispatch(Box<DispatchArgs>),
    /// The same confirmation before one dispatch for each of several items.
    Batch(Vec<DispatchArgs>),
    /// The same confirmation, once, before a plan of dispatches in order
    /// ([`crate::chains`]).
    Chain(Box<crate::chains::ChainPlan>),
    /// The Project Creator's proposal.
    Create(Proposal),
    /// The Project Creator's question whether to make the folder a git
    /// repository.
    VersionControl,
    /// The structure the Project Agent proposed for what the user is
    /// making ([`crate::first_step`]).
    Structure(StructureProposal),
}

/// A question waiting for the user.
#[derive(Debug, Clone)]
pub(crate) struct Asked {
    /// The question as shown.
    pub(crate) question: Question,
    /// What answering it does.
    pub(crate) purpose: Purpose,
    /// The panel the user last wrote from when it was asked, if they wrote
    /// from one: a message from any other panel is not its answer.
    pub(crate) from: Option<String>,
}

/// What waits for the loop: the user's words, or what PolyWright writes for
/// the Project Agent; what the model is told, and what was attached to it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Queued {
    /// The text, marked with where it was asked from.
    pub(crate) text: String,
    /// What was attached, by reference.
    pub(crate) parts: Vec<Part>,
    /// Whether these are the user's own words (a message, or a late answer
    /// to a question): only those answer a question that waits. Everything
    /// PolyWright writes itself (news of a proposal or a held dispatch, a
    /// repair's report, the explorer's map) is not, and is made with
    /// [`Queued::from`].
    pub(crate) user: bool,
    /// Whether the user wrote these words themselves (a message they
    /// typed, or their answer), so the turn they begin may start a job
    /// ([`Conversation::asked_by_user`]); PolyWright's own words sent for
    /// them, such as a panel's request to fix it, are not, though they
    /// answer a waiting question as the user's words do ([`Queued::user`]).
    pub(crate) typed: bool,
    /// For news of failed tasks the Project Agent started, each task's part
    /// of it, in the order they failed; empty for anything else. Failures
    /// that wait together are one message, and the turn it begins starts
    /// nothing ([`crate::task_news`], [`Conversation::after_failure`]).
    pub(crate) failures: Vec<String>,
}

impl From<String> for Queued {
    /// What PolyWright writes for the Project Agent: never the user's words.
    fn from(text: String) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }
}

impl Queued {
    /// The user's own words, `text`, with what they attached.
    pub(crate) fn user(text: String, parts: Vec<Part>) -> Self {
        Self {
            text,
            parts,
            user: true,
            typed: true,
            failures: Vec::new(),
        }
    }

    /// PolyWright's words, `text`, sent in the user's place at their
    /// gesture (a panel's request to fix it): they answer a waiting
    /// question as the user's words do, but the turn they begin may not
    /// start a job.
    pub(crate) fn for_user(text: String) -> Self {
        Self {
            typed: false,
            ..Self::user(text, Vec::new())
        }
    }

    /// It as the user's item in the model history.
    pub(crate) fn item(self) -> TurnItem {
        TurnItem::User {
            text: self.text,
            parts: self.parts,
        }
    }
}

/// A tool call whose result is not in yet.
#[derive(Debug, Clone)]
pub(crate) struct Outstanding {
    /// The call's id.
    pub(crate) call: String,
    /// The question it waits on, or `None` while a task works on it.
    pub(crate) asked: Option<Box<Asked>>,
}

/// One conversation.
#[derive(Debug, Default)]
pub(crate) struct Conversation {
    /// Which agent it is with.
    pub(crate) kind: ConversationKind,
    /// The workspace generation this conversation runs right after the
    /// project was set up, until its turn ends.
    pub(crate) generation: Option<Generation>,
    /// The transcript, in order.
    pub(crate) records: Vec<TranscriptRecord>,
    /// The turn running now, if any.
    pub(crate) running: Option<Turn>,
    /// Tool calls waiting for the user or a task.
    pub(crate) outstanding: Vec<Outstanding>,
    /// What the user sent while the loop was busy, oldest first.
    pub(crate) queue: VecDeque<Queued>,
    /// Whether every outstanding call now has its result and the loop
    /// should continue.
    pub(crate) resume: bool,
    /// Tool rounds since the user last wrote.
    pub(crate) rounds: u32,
    /// What the running turn has spent of its inline budget.
    pub(crate) budget: Budget,
    /// Whether the running turn began with words the user wrote (a
    /// message they typed, or their answer to a question), not with words
    /// PolyWright wrote ([`Queued::typed`]): only such a turn may start a
    /// job ([`polywright_backend::tools::RUN_JOB`]).
    ///
    /// Kept on purpose: a turn carried on after something it waited for
    /// (`resume`, such as the user approving a dispatch inside it) stays
    /// whoever's it was, so a turn PolyWright began does not become the
    /// user's when they approve something else in it; the user's answer to
    /// an `ask_user` question does make it theirs, since that answer is
    /// their own words.
    pub(crate) asked_by_user: bool,
    /// Whether the running turn began with news of failed tasks
    /// ([`Queued::failures`]): such a turn says what happened and starts no
    /// task ([`crate::task_news::STARTS_TASKS`]). Kept across `resume` as
    /// [`Conversation::asked_by_user`] is, and cleared by the user's own
    /// words.
    pub(crate) after_failure: bool,
    /// Notices held while a turn runs, posted once it has ended, so a
    /// job's end never comes before the reply that started it.
    pub(crate) held: Vec<MessageContent>,
}

/// Why StartCreator is refused once the project has state.
pub(crate) const ALREADY_SET_UP: &str =
    "This project is already set up; use the Project Agent instead";

impl Conversation {
    /// A saved conversation, reopened from its `records`: the Project
    /// Creator's when its first record says so, its plan waiting again
    /// when its question was never answered
    /// ([`crate::planning::waiting_plan`]). Nothing else waits, and no
    /// turn runs: reading a conversation back is no gesture.
    pub(crate) fn reopened(records: Vec<TranscriptRecord>) -> Self {
        let kind = records
            .first()
            .and_then(TranscriptRecord::kind)
            .unwrap_or_default();
        let plan = crate::planning::waiting_plan(kind, &records);
        Self {
            kind,
            outstanding: plan.into_iter().collect(),
            records,
            ..Self::default()
        }
    }

    /// Whether a task is working on one of its tool calls. The panel
    /// designer making a new project's starting panels is not: nothing
    /// waits for it ([`crate::generate`]).
    pub(crate) fn has_work(&self) -> bool {
        self.outstanding.iter().any(|call| call.asked.is_none())
    }

    /// The question with `id`, if this conversation asked it.
    pub(crate) fn question(&self, id: &QuestionId) -> Option<Question> {
        context::messages(&self.records)
            .into_iter()
            .find_map(|message| match message.content {
                MessageContent::Question(question) if question.id == *id => Some(question),
                _ => None,
            })
    }

    /// Take the outstanding question `id`: its call stays outstanding, as
    /// work in progress, until its result is recorded.
    pub(crate) fn take_question(&mut self, id: &QuestionId) -> Option<(String, Asked)> {
        let slot = self.outstanding.iter_mut().find(|call| {
            call.asked
                .as_ref()
                .is_some_and(|asked| asked.question.id == *id)
        })?;
        let call = slot.call.clone();
        slot.asked.take().map(|asked| (call, *asked))
    }

    /// Whether `text`, a message the user sent while questions wait, was
    /// written from a panel none of them was asked from: then it is a
    /// message of its own, not their answer.
    pub(crate) fn written_elsewhere(&self, text: &str) -> bool {
        let Some(panel) = context::panel_marker(text) else {
            return false;
        };
        self.outstanding
            .iter()
            .filter_map(|call| call.asked.as_ref())
            .all(|asked| asked.from.as_deref() != Some(panel))
    }
}

/// A new message from `role`.
pub(crate) fn new_message(role: Role, content: MessageContent) -> Message {
    Message {
        id: MessageId::generate(),
        role,
        author: None,
        panel: None,
        attachments: Vec::new(),
        file: None,
        at: Timestamp::now(),
        content,
    }
}

/// A tool result item.
pub(crate) fn tool_result(call: &str, output: String, is_error: bool) -> TurnItem {
    TurnItem::ToolResult {
        id: call.to_string(),
        output,
        is_error,
    }
}

impl Service {
    /// Append `record` to a conversation, and to the store when the project
    /// has state.
    pub(crate) fn record(
        &self,
        id: &ConversationId,
        conversation: &mut Conversation,
        record: TranscriptRecord,
    ) {
        if conversation.kind.is_proposal() {
            // A proposal's talk is kept with the proposal, never among the
            // project's conversations ([`crate::proposals`]).
            self.keep_proposal_record(id, &record);
        } else if self.store.exists() {
            self.save_record(id, &record);
        }
        conversation.records.push(record);
    }

    /// Add a message to a conversation and show it.
    pub(crate) fn post(
        &self,
        id: &ConversationId,
        conversation: &mut Conversation,
        role: Role,
        content: MessageContent,
    ) {
        self.post_message(id, conversation, new_message(role, content));
    }

    /// Add a ready-made `message` to a conversation and show it.
    pub(crate) fn post_message(
        &self,
        id: &ConversationId,
        conversation: &mut Conversation,
        message: Message,
    ) {
        self.record(
            id,
            conversation,
            TranscriptRecord::Message {
                message: message.clone(),
            },
        );
        self.emit(Event::MessageAdded {
            conversation: id.clone(),
            message,
        });
    }

    /// Append model items to a conversation's history, verbatim.
    pub(crate) fn record_items(
        &self,
        id: &ConversationId,
        conversation: &mut Conversation,
        items: &[TurnItem],
    ) {
        if items.is_empty() {
            return;
        }
        let items = items
            .iter()
            .map(|item| serde_json::to_value(item).expect("turn items serialize to JSON"))
            .collect();
        self.record(id, conversation, TranscriptRecord::ModelItems { items });
    }

    /// A new conversation `id`, starting with its [`TranscriptRecord::Opened`].
    pub(crate) fn fresh(&self, id: &ConversationId, kind: ConversationKind) -> Conversation {
        let mut conversation = Conversation {
            kind,
            ..Conversation::default()
        };
        self.record(id, &mut conversation, TranscriptRecord::opened(kind));
        conversation
    }

    /// Show the conversation `id` to the UI, with its history.
    pub(crate) fn opened(&self, state: &State, id: &ConversationId) {
        let conversation = &state.conversations[id];
        self.emit(Event::ConversationOpened {
            conversation: id.clone(),
            messages: context::messages(&conversation.records),
            kind: conversation.kind,
        });
        // A plan still waiting there comes with what can be left out of it.
        if let Some(parts) = conversation.plan() {
            self.emit(Event::Plan(parts));
        }
    }

    /// OpenConversation: the open conversation, else the latest saved one,
    /// else a new one, and what the project's own calls have cost, whole,
    /// told once the state's lock is let go. The first time, it also picks
    /// up the tasks left running when PolyWright last closed, and the
    /// proposals waiting for the user. Returns its id.
    pub(crate) fn open_conversation(self: &Arc<Self>) -> ConversationId {
        self.resume_tasks();
        let mut state = self.state();
        let id = match state.current.clone() {
            Some(id) => id,
            None => {
                let (id, conversation) = self.latest_conversation();
                state.conversations.insert(id.clone(), conversation);
                state.current = Some(id.clone());
                id
            }
        };
        self.opened(&state, &id);
        // A window opened again learns whether the project is being planned.
        self.say_planning(&mut state, &id);
        drop(state);
        // What waits on the user shows each time, once the conversation is
        // there to anchor it, and news kept for the Project Agent reaches
        // it ([`crate::waiting`]).
        self.show_waiting();
        self.deliver_news();
        self.say_ledger();
        // The proposals left open are listed, and nothing more: none
        // starts work until the user writes in it.
        self.list_proposals();
        id
    }

    fn latest_conversation(&self) -> (ConversationId, Conversation) {
        if let Some(id) = self.store.latest_conversation().ok().flatten() {
            match self.store.load_transcript(&id) {
                Ok(records) => return (id, Conversation::reopened(records)),
                Err(error) => self.warn(format!(
                    "Could not read the last conversation ({error}); starting a new one."
                )),
            }
        }
        let id = ConversationId::generate();
        let conversation = self.fresh(&id, ConversationKind::ProjectAgent);
        (id, conversation)
    }

    /// NewConversation, and StartCreator's interview: a fresh conversation,
    /// now the open one. Returns its id.
    pub(crate) fn new_conversation(&self, kind: ConversationKind) -> ConversationId {
        let mut state = self.state();
        let id = ConversationId::generate();
        let conversation = self.fresh(&id, kind);
        state.conversations.insert(id.clone(), conversation);
        state.current = Some(id.clone());
        self.opened(&state, &id);
        id
    }

    /// StartCreator: the interview that plans a project, asked for from the
    /// Project Agent's chat. Once the project is set up it is refused, and
    /// the Project Agent's conversation opens instead: an existing project
    /// as soon as it has its `.polywright/`, a new one (which has it from
    /// the start) once it was planned. For a codebase that already exists, the
    /// explorer maps it first ([`crate::explore`]), then the creator starts
    /// by reading the map: its first turn is asked for with
    /// [`READ_FIRST`](crate::creator::READ_FIRST),
    /// which the model sees and the transcript does not show, so the user's
    /// first sight of the interview is the summary. A new project's folder
    /// that already has files is mapped too, while the interview goes on.
    /// In a project that has its state the interview runs beside the
    /// Project Agent's conversation ([`crate::planning`]).
    pub(crate) fn start_creator(self: &Arc<Self>, mode: CreatorMode) {
        // A project made a moment ago has its `.polywright/` already, and
        // may still be planned once: until it was, nothing is set up.
        let planned = mode == CreatorMode::ExistingProject || self.creation_record().is_some();
        if self.store.exists() && planned {
            let id = self.open_conversation();
            return self.refuse(Subject::Conversation(id), ALREADY_SET_UP.to_string());
        }
        // The Project Agent's conversation it was asked from stays beside it.
        let beside = crate::waiting::news_home(&self.state());
        let id = self.new_conversation(ConversationKind::Creator(mode));
        if self.store.exists() {
            self.planning_started(&id, beside);
        }
        match mode {
            CreatorMode::ExistingProject => self.explore(id, true),
            CreatorMode::NewProject if !self.scanned_map().is_empty() => self.explore(id, false),
            CreatorMode::NewProject => {}
        }
    }
}
