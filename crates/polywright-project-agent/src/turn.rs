//! The Project Agent's loop: user input in, model calls and tool rounds, and
//! back to the user.
//!
//! A conversation is in one of four places: idle; running a turn; paused on
//! questions for the user; or waiting on work a call needs before it can go
//! on (the agent creator's design). A call never waits on the user outside
//! a question: a proposed agent and a dispatch held for a model answer
//! their call at once, and what the user does about them later comes as a
//! message ([`Service::tell_later`]). Every
//! change of place is decided by [`Service::decide`] under the state lock,
//! so work that finishes while its turn is still running, or a message that
//! arrives mid-turn, is picked up exactly once. Turns are one at a time: what
//! the user sends during a turn is queued and handled when it ends, and a
//! message that arrives while questions wait answers them in the user's own
//! words, unless it was written from a panel the questions were not asked
//! from: then it is a message of its own, and they stay open. The specialist
//! tasks the Project Agent dispatches run on their own ([`crate::tasks`]),
//! so a message sent while they work is answered at once.

use std::sync::Arc;

use polywright_backend::CancelToken;
use polywright_backend::{ReasonerError, StopReason, TurnEvent, TurnItem, TurnSink};
use polywright_core::attachment::StagedAttachment;
use polywright_core::clock::Timestamp;
use polywright_core::contain;
use polywright_core::conversation::{
    Answer, Attachment, FileContext, Message, MessageContent, NoticeTone, Question, Role,
};
use polywright_core::decision::{DecidedBy, DecisionRecord, DecisionStatus, Door};
use polywright_core::progress::Doing;
use polywright_core::worker::{Event, NoticeLevel, Subject};
use polywright_core::{
    ActivityKind, ActivityOutcome, ConversationId, DecisionId, QuestionId, TurnId,
};

use crate::budget::{self, Budget};
use crate::calls::Call;
use crate::context;
use crate::conversation::{Asked, Purpose, Queued, Turn, new_message, tool_result};
use crate::service::{Service, State, Target};
use crate::waiting::news_home;

/// The most tool rounds the Project Agent may take for one message from the
/// user before it has to stop and check in.
pub const MAX_TOOL_ROUNDS: u32 = 24;

/// The notice when a turn hits [`MAX_TOOL_ROUNDS`].
pub(crate) const CAP_NOTICE: &str = "Stopped after 24 steps; say 'continue' to keep going";

/// The result of a tool call stopped by the user before it ran.
pub(crate) const STOPPED: &str = "Not run: cancelled by the user.";

/// The result of a tool call PolyWright lost track of, such as a question
/// asked before PolyWright restarted.
pub(crate) const INTERRUPTED: &str =
    "Interrupted: PolyWright restarted before this call finished, so it has no result.";

/// How a revertible decision the user made can be undone.
pub(crate) const REVERT_BY_ASKING: &str = "Tell the Project Agent you changed your mind.";

/// What a command for a conversation that is not open is told.
pub(crate) const NOT_OPEN: &str = "That conversation is not open.";

/// What the model is told with what the user attached to a message that
/// answered its questions in their own words.
pub(crate) const ATTACHED_WITH_IT: &str = "What the user attached to that message:";

/// The result of a question still open when the user wrote from another
/// panel: their message follows it, on its own.
pub(crate) const STILL_OPEN: &str = "Not answered yet: the question stays open on screen, and \
    the user's answer will come later as a message. Meanwhile they wrote from another panel, in \
    the message after this: answer that on its own.";

/// Why a stop is refused when no turn runs.
pub(crate) const NOTHING_TO_STOP: &str =
    "The Project Agent is not working on a reply there, so there is nothing to stop.";

/// Why an answer naming an option the question does not have is refused.
pub(crate) const NO_SUCH_OPTION: &str =
    "That option does not exist; pick one of the options shown, or answer in your own words.";

/// Why words are refused for a question that takes only its options.
pub(crate) const OPTIONS_ONLY: &str =
    "This question takes one of its options; pick one, or write a message instead.";

/// What a model error says, in lower case, when the conversation no longer
/// fits the model's context window.
pub(crate) const CONTEXT_SIGNALS: [&str; 8] = [
    "context length",
    "context_length",
    "context window",
    "context_window",
    "maximum context",
    "too many tokens",
    "token limit",
    "prompt is too long",
];

/// Why a turn ended.
#[derive(Debug)]
pub(crate) enum End {
    /// The model finished its reply.
    Done(StopReason),
    /// Tool calls wait for the user or a task.
    Waiting,
    /// The turn hit [`MAX_TOOL_ROUNDS`].
    Capped,
    /// The user stopped it.
    Cancelled,
    /// The model call failed.
    Failed(ReasonerError),
    /// PolyWright hit a bug driving it, which the panic said.
    Bug(String),
}

impl Service {
    /// [`Service::send_attached`] with nothing attached (tests: the user
    /// typing a message).
    #[cfg(test)]
    pub(crate) fn send_message(
        self: &Arc<Self>,
        id: &ConversationId,
        text: String,
        panel: Option<String>,
        file: Option<FileContext>,
    ) {
        self.send_attached(id, text, panel, file, Vec::new());
    }

    /// [`Service::send_attached`] for words PolyWright wrote in the user's
    /// place at their gesture (a panel's request to fix it, a changed
    /// assumption): shown and queued as theirs, but the turn they begin may
    /// not start a job ([`Queued::for_user`]).
    pub(crate) fn send_for_user(
        self: &Arc<Self>,
        id: &ConversationId,
        text: String,
        panel: Option<String>,
    ) {
        self.queue_message(id, (text, panel, None), Vec::new(), false);
    }

    /// SendMessage: show the user's message, marked with the panel they
    /// wrote it from if any, or the part of a file it is about
    /// (AskAboutFile), and queue it for the loop. What the model sees starts
    /// with [`context::from_panel`]'s marker, so its history keeps where
    /// each message was asked from; the transcript shows the panel's title
    /// instead. What was attached becomes `attachment` items first; the
    /// message is refused when they can't be kept.
    pub(crate) fn send_attached(
        self: &Arc<Self>,
        id: &ConversationId,
        text: String,
        panel: Option<String>,
        file: Option<FileContext>,
        staged: Vec<StagedAttachment>,
    ) {
        self.queue_message(id, (text, panel, file), staged, true);
    }

    /// Show the message `text`, from `panel` or about `file`, with
    /// `staged` attached, and queue it for the loop: as words the user
    /// `typed` themselves, or PolyWright's for them.
    fn queue_message(
        self: &Arc<Self>,
        id: &ConversationId,
        (text, panel, file): (String, Option<String>, Option<FileContext>),
        staged: Vec<StagedAttachment>,
        typed: bool,
    ) {
        let next = {
            let mut state = self.state();
            let subject = Subject::Conversation(id.clone());
            let Some(conversation) = state.conversations.get_mut(id) else {
                return self.refuse_with(NoticeLevel::Warning, subject, NOT_OPEN.to_string());
            };
            let attachments = match self.attachment_items(id, staged) {
                Ok(attachments) => attachments,
                Err(why) => return self.refuse_with(NoticeLevel::Warning, subject, why),
            };
            let asked = crate::editor::with_file(&text, file.as_ref());
            let asked = context::from_panel(panel.as_deref(), asked);
            let parts = attachments.iter().map(Attachment::part).collect();
            let message = Message {
                panel,
                file: file.map(Box::new),
                attachments,
                ..new_message(Role::User, MessageContent::Text { text })
            };
            self.post_message(id, conversation, message);
            let queued = match typed {
                true => Queued::user(asked, parts),
                false => Queued::for_user(asked),
            };
            conversation.queue.push_back(queued);
            self.decide(&mut state, id)
        };
        self.resume(id, next);
    }

    /// AnswerQuestion: show the answer and act on it.
    pub(crate) fn answer_question(
        self: &Arc<Self>,
        id: &ConversationId,
        question: &QuestionId,
        answer: &Answer,
    ) {
        let subject = Subject::Question(question.clone());
        // Setting up waits on these, with no tool call behind them.
        let offer = self.offers_panels(question);
        let duplicate = self.duplicates().asks(question);
        let pressed = self.chains().asks(question);
        let mut state = self.state();
        let Some(conversation) = state.conversations.get_mut(id) else {
            return self.refuse_with(NoticeLevel::Warning, subject, NOT_OPEN.to_string());
        };
        let Some(asked) = conversation.question(question) else {
            let message = "That question is not part of this conversation.".to_string();
            return self.refuse_with(NoticeLevel::Warning, subject, message);
        };
        let choice = match choice_text(&asked, answer) {
            Ok(choice) => choice,
            Err(problem) => {
                return self.refuse_with(NoticeLevel::Warning, subject, problem.to_string());
            }
        };
        self.post(
            id,
            conversation,
            Role::User,
            MessageContent::Answer {
                question: question.clone(),
                answer: answer.clone(),
            },
        );
        if offer {
            drop(state);
            return self.panel_offer_answered(id, &asked, answer, &choice);
        }
        // A panel button's plan was asked about with no call behind it.
        if pressed {
            drop(state);
            let yes = *answer == Answer::Option(0);
            return self.press_answered(id, &asked, yes, &choice);
        }
        // A duplicate's card is placement's, with no tool call behind it.
        if let (true, Answer::Option(index)) = (duplicate, answer) {
            drop(state);
            return self.duplicate_answered(id, &asked, *index, &choice);
        }
        match conversation.take_question(question) {
            Some((call, asked)) => {
                conversation.rounds = 0;
                // The user's answer: the turn it carries on is theirs.
                conversation.asked_by_user = true;
                conversation.after_failure = false;
                drop(state);
                self.answered(id, &call, asked, answer, choice);
            }
            None => {
                let prompt = asked.prompt;
                // The user's own answer, given late.
                let text = format!("About your earlier question \"{prompt}\": {choice}");
                conversation.queue.push_back(Queued::user(text, Vec::new()));
                let next = self.decide(&mut state, id);
                drop(state);
                self.resume(id, next);
            }
        }
    }

    /// Act on the answer to an outstanding question.
    fn answered(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        asked: Asked,
        answer: &Answer,
        choice: String,
    ) {
        let first = *answer == Answer::Option(0);
        let question = asked.question;
        match asked.purpose {
            Purpose::Ask => {
                self.decided(id, &question, &choice, DecisionStatus::Accepted);
                self.complete(id, call, format!("The user answered: {choice}"), false);
            }
            Purpose::Dispatch(args) if first => {
                self.decided(id, &question, &choice, DecisionStatus::Accepted);
                // Creating its worktree runs git: not on the dispatcher.
                let (id, call) = (id.clone(), call.to_string());
                self.spawn(Box::new(move |service| {
                    service.dispatch_confirmed(&id, &call, *args);
                }));
            }
            Purpose::Batch(all) if first => {
                self.decided(id, &question, &choice, DecisionStatus::Accepted);
                let (id, call) = (id.clone(), call.to_string());
                self.spawn(Box::new(move |service| {
                    service.batch_confirmed(&id, &call, all);
                }));
            }
            Purpose::Chain(plan) if first => {
                self.decided(id, &question, &choice, DecisionStatus::Accepted);
                let (id, call) = (id.clone(), call.to_string());
                self.spawn(Box::new(move |service| {
                    service.chain_confirmed(&id, &call, *plan);
                }));
            }
            Purpose::Dispatch(_) | Purpose::Batch(_) | Purpose::Chain(_) => {
                self.decided(id, &question, &choice, DecisionStatus::Rejected);
                self.complete(
                    id,
                    call,
                    format!("The user chose not to run it now: {choice}"),
                    false,
                );
            }
            Purpose::Create(args) if first => self.create_project(id, call, question, args),
            Purpose::Create(_) => {
                self.decided(id, &question, &choice, DecisionStatus::Rejected);
                self.complete(
                    id,
                    call,
                    format!("The user wants to change something: {choice}"),
                    false,
                );
            }
            Purpose::VersionControl => {
                self.version_control_answered(id, call, &question, &choice, first);
            }
            Purpose::Structure(proposal) if first => {
                // Saving items and starting the designer run git: not on
                // the dispatcher.
                let (id, call) = (id.clone(), call.to_string());
                self.spawn(Box::new(move |service| {
                    service.structure_accepted(&id, &call, &question, proposal, &choice);
                }));
            }
            Purpose::Structure(_) => self.structure_declined(id, call, &question, &choice),
        }
    }

    /// Record the user's answer to `question` in the ledger.
    pub(crate) fn decided(
        &self,
        id: &ConversationId,
        question: &Question,
        choice: &str,
        status: DecisionStatus,
    ) {
        let record = DecisionRecord {
            id: DecisionId::generate(),
            at: Timestamp::now(),
            conversation: Some(id.clone()),
            task: None,
            summary: question
                .prompt
                .lines()
                .next()
                .unwrap_or_default()
                .to_string(),
            choice: choice.to_string(),
            rationale: "The user chose this.".to_string(),
            door: question.door,
            category: question.category,
            impact: question.impact,
            decided_by: DecidedBy::User,
            status,
            revert: (question.door == Door::TwoWay).then_some(REVERT_BY_ASKING.to_string()),
        };
        self.record_decision(&mut self.state(), record);
    }

    /// Record a tool call's result and continue the loop once nothing else is
    /// outstanding.
    pub(crate) fn complete(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        output: String,
        is_error: bool,
    ) {
        let next = {
            let mut state = self.state();
            self.complete_locked(&mut state, id, call, output, is_error);
            self.decide(&mut state, id)
        };
        self.resume(id, next);
    }

    /// [`Service::complete`] with the lock held, without continuing.
    pub(crate) fn complete_locked(
        &self,
        state: &mut State,
        id: &ConversationId,
        call: &str,
        output: String,
        is_error: bool,
    ) {
        let conversation = conversation(state, id);
        conversation
            .outstanding
            .retain(|waiting| waiting.call != call);
        self.record_items(id, conversation, &[tool_result(call, output, is_error)]);
        if conversation.outstanding.is_empty() {
            conversation.resume = true;
        }
    }

    /// ChangeAssumption: supersede the assumption, then tell the agent.
    pub(crate) fn change_assumption(
        self: &Arc<Self>,
        id: &ConversationId,
        decision: &DecisionId,
        correction: &str,
    ) {
        let subject = Subject::Decision(decision.clone());
        if !self.state().conversations.contains_key(id) {
            return self.refuse_with(NoticeLevel::Warning, subject, NOT_OPEN.to_string());
        }
        let Some(old) = self
            .ledger()
            .into_iter()
            .find(|record| record.id == *decision)
        else {
            let message = "That assumption is not in the decision ledger.".to_string();
            return self.refuse_with(NoticeLevel::Warning, subject, message);
        };
        let superseded = DecisionRecord {
            at: Timestamp::now(),
            status: DecisionStatus::Superseded,
            ..old.clone()
        };
        self.record_decision(&mut self.state(), superseded);
        let assumption = old.choice;
        // The user's correction, inside PolyWright's sentence about an
        // assumption: it changes the assumption, and asks for no job.
        let text = format!("Change to the assumption \"{assumption}\": {correction}");
        self.send_for_user(id, text, None);
    }

    /// Tell the Project Agent `text`, news that comes while nothing waits
    /// for it (the user's answer to a proposed agent, how a held dispatch
    /// went), as a message of its own once it is free, in the Project
    /// Agent's conversation the user has open: never in the setup interview
    /// or a conversation they left, where a turn would run unseen. It starts
    /// a turn when none runs, and never answers a question that waits. With
    /// no such conversation open, it is kept with the project until one
    /// opens ([`Service::deliver_news`]).
    pub(crate) fn tell_later(self: &Arc<Self>, text: String) {
        let next = {
            let mut state = self.state();
            let Some(id) = news_home(&state) else {
                drop(state);
                return self.hold_news(text);
            };
            let conversation = conversation(&mut state, &id);
            conversation.queue.push_back(Queued::from(text));
            (id.clone(), self.decide(&mut state, &id))
        };
        self.resume(&next.0, next.1);
    }

    /// StopTurn (or Cancel of a turn's activity, which `subject` names): ask
    /// the running turn to stop. Refused when no turn runs there.
    pub(crate) fn stop_turn(&self, id: &ConversationId, subject: Subject) {
        let state = self.state();
        match state
            .conversations
            .get(id)
            .and_then(|conversation| conversation.running.as_ref())
        {
            Some(turn) => turn.cancel.cancel(),
            None => self.refuse(subject, NOTHING_TO_STOP.to_string()),
        }
    }

    /// What `id` does next. Returns the turn to run, if one should start.
    pub(crate) fn decide(&self, state: &mut State, id: &ConversationId) -> Option<Turn> {
        let State {
            ids,
            targets,
            conversations,
            current,
            ..
        } = state;
        let conversation = conversations
            .get_mut(id)
            .expect("conversations stay in memory for the whole session");
        if conversation.running.is_some() || conversation.has_work() {
            return None;
        }
        if !conversation.outstanding.is_empty() {
            // Only the user's own words answer a question: what PolyWright
            // wrote waits until the questions are answered.
            let at = conversation.queue.iter().position(|queued| queued.user)?;
            let queued = conversation.queue.remove(at).expect("found above");
            let queued_typed = queued.typed;
            // Written from another panel, it is a message of its own: the
            // questions stay open, and their answers come later as messages.
            let elsewhere = conversation.written_elsewhere(&queued.text);
            let output = match elsewhere {
                true => STILL_OPEN.to_string(),
                false => format!(
                    "The user did not pick an answer and wrote instead: {}",
                    queued.text
                ),
            };
            let mut items: Vec<TurnItem> = conversation
                .outstanding
                .drain(..)
                .map(|waiting| tool_result(&waiting.call, output.clone(), false))
                .collect();
            if elsewhere {
                items.push(queued.item());
            } else if !queued.parts.is_empty() {
                // What they attached still reaches the model, after the
                // results that carry their words.
                items.push(TurnItem::User {
                    text: ATTACHED_WITH_IT.to_string(),
                    parts: queued.parts,
                });
            }
            self.record_items(id, conversation, &items);
            conversation.rounds = 0;
            conversation.asked_by_user = queued_typed;
            conversation.after_failure = false;
        } else if conversation.resume {
            // The same turn carries on: whoever began it still has.
            conversation.resume = false;
        } else {
            // News of a failure is told only where the user is looking.
            let open = current.as_ref() == Some(id);
            crate::task_news::drop_left_news(&mut conversation.queue, open);
            let queued = conversation.queue.pop_front()?;
            conversation.asked_by_user = queued.typed;
            conversation.after_failure = !queued.failures.is_empty();
            let history = context::history(&conversation.records);
            let mut items: Vec<TurnItem> = context::dangling_calls(&history)
                .iter()
                .map(|call| tool_result(call, INTERRUPTED.to_string(), true))
                .collect();
            items.push(queued.item());
            self.record_items(id, conversation, &items);
            conversation.rounds = 0;
        }
        let turn = Turn {
            id: TurnId::generate(),
            activity: ids.allocate(),
            cancel: CancelToken::new(),
        };
        targets.insert(turn.activity, Target::Turn(id.clone()));
        conversation.running = Some(turn.clone());
        conversation.budget = Budget::default();
        let name = &self.agent(conversation.kind).name;
        self.emit(Event::ActivityStarted {
            id: turn.activity,
            label: format!("{name}: thinking"),
            kind: ActivityKind::Agent,
            cancellable: true,
        });
        self.emit(Event::TurnStarted {
            conversation: id.clone(),
            turn: turn.id.clone(),
        });
        Some(turn)
    }

    /// Run `next` on its own task, if there is one.
    pub(crate) fn resume(self: &Arc<Self>, id: &ConversationId, next: Option<Turn>) {
        if let Some(turn) = next {
            let id = id.clone();
            self.spawn(Box::new(move |service| service.run_loop(&id, turn)));
        }
    }

    /// Run turns until the conversation yields.
    fn run_loop(self: &Arc<Self>, id: &ConversationId, first: Turn) {
        let mut next = Some(first);
        while let Some(turn) = next {
            // A bug in driving the turn ends just the turn.
            let end = contain::catch(|| self.drive(id, &turn)).unwrap_or_else(End::Bug);
            next = self.end_turn(id, &turn, end);
        }
    }

    /// One turn: model calls and tool rounds until it ends.
    fn drive(self: &Arc<Self>, id: &ConversationId, turn: &Turn) -> End {
        loop {
            if turn.cancel.is_cancelled() {
                return End::Cancelled;
            }
            let (kind, records, rounds) = {
                let mut state = self.state();
                let conversation = conversation(&mut state, id);
                (
                    conversation.kind,
                    conversation.records.clone(),
                    conversation.rounds,
                )
            };
            if rounds >= MAX_TOOL_ROUNDS {
                return End::Capped;
            }
            let mut request =
                context::request(self, self.agent(kind), &records, turn.cancel.clone());
            // The setup interview clarifies what the user wants: open work,
            // on the open role's models.
            if let polywright_core::conversation::ConversationKind::Creator(_) = kind {
                self.interview(id, &mut request);
            }
            // A proposal's turn is the Panel Proposer's.
            if kind.is_proposal() {
                self.proposing(id, &mut request);
            }
            let sink = self.turn_sink(id, turn);
            let ended = self.runtime.block_on(self.reasoner.turn(request, sink));
            // Every call that reached a provider is counted, failed or not.
            let usage = ended.as_ref().map_or_else(|f| f.usage, |o| o.usage);
            self.turn_spent(id, &usage);
            let outcome = match ended {
                Ok(outcome) => outcome,
                Err(_) if turn.cancel.is_cancelled() => return End::Cancelled,
                Err(failure) => return End::Failed(failure.error),
            };
            let calls = self.accept(id, &outcome.items);
            if outcome.stop == StopReason::Cancelled || turn.cancel.is_cancelled() {
                let items: Vec<TurnItem> = calls
                    .iter()
                    .map(|call| tool_result(&call.id, STOPPED.to_string(), true))
                    .collect();
                self.add_items(id, &items, 0);
                return End::Cancelled;
            }
            if calls.is_empty() {
                return End::Done(outcome.stop);
            }
            let mut results = Vec::new();
            let mut waiting = false;
            let mut handed_off = false;
            // A round that proposes a structure creates nothing beside it,
            // before or after the proposal ([`crate::first_step`]).
            let proposing = calls
                .iter()
                .any(|call| call.name == polywright_backend::tools::PROPOSE_STRUCTURE);
            for call in &calls {
                // A stop during the round closes the calls not yet run: none
                // of them asks, dispatches or reads anything.
                if turn.cancel.is_cancelled() {
                    results.push(tool_result(&call.id, STOPPED.to_string(), true));
                    continue;
                }
                self.actions.add(1);
                let result = match self.awaits_answer(id, &call.name, proposing) {
                    Some(why) => Some(tool_result(&call.id, why.to_string(), true)),
                    None => self.call_tool(id, kind, call),
                };
                handed_off |= budget::hands_off(&call.name, result.as_ref());
                match result {
                    Some(result) => results.push(result),
                    None => waiting = true,
                }
            }
            self.spend(id, kind, handed_off, &mut results);
            self.add_items(id, &results, 1);
            // Stopped with calls still waiting: the next pass ends it as
            // cancelled, and the waiting calls stay open for their answers.
            if waiting && !turn.cancel.is_cancelled() {
                return End::Waiting;
            }
        }
    }

    /// Record what the model produced, show its text, and return its calls.
    fn accept(&self, id: &ConversationId, items: &[TurnItem]) -> Vec<Call> {
        let mut state = self.state();
        let conversation = conversation(&mut state, id);
        self.record_items(id, conversation, items);
        let mut calls = Vec::new();
        for item in items {
            match item {
                TurnItem::Agent { text } if !text.trim().is_empty() => self.post(
                    id,
                    conversation,
                    Role::Agent,
                    MessageContent::Text { text: text.clone() },
                ),
                TurnItem::ToolCall {
                    id: call,
                    name,
                    arguments,
                    ..
                } => calls.push(Call {
                    id: call.clone(),
                    name: name.clone(),
                    arguments: arguments.clone(),
                }),
                _ => {}
            }
        }
        calls
    }

    /// Record tool results, counting `rounds` more tool rounds.
    fn add_items(&self, id: &ConversationId, items: &[TurnItem], rounds: u32) {
        let mut state = self.state();
        let conversation = conversation(&mut state, id);
        self.record_items(id, conversation, items);
        conversation.rounds += rounds;
    }

    /// End a turn, then decide what the conversation does next.
    fn end_turn(self: &Arc<Self>, id: &ConversationId, turn: &Turn, end: End) -> Option<Turn> {
        let mut state = self.state();
        state.targets.remove(&turn.activity);
        let failed = matches!(end, End::Failed(_));
        let (notice, outcome) = match end {
            End::Done(stop) => (stop_notice(stop), ActivityOutcome::Succeeded),
            End::Waiting => (None, ActivityOutcome::Succeeded),
            End::Capped => (Some(CAP_NOTICE.to_string()), ActivityOutcome::Succeeded),
            End::Cancelled => (None, ActivityOutcome::Cancelled),
            End::Failed(error) => {
                let message = error.to_string();
                (Some(explain(&error)), ActivityOutcome::Failed { message })
            }
            End::Bug(panic) => {
                tracing::error!(%panic, "a bug in a turn was contained");
                let notice = contain::bug("the agent was working", "");
                let message = format!("PolyWright hit a bug: {panic}");
                (Some(notice), ActivityOutcome::Failed { message })
            }
        };
        let conversation = conversation(&mut state, id);
        conversation.running = None;
        // A job's end held while the turn ran comes after its reply.
        self.post_held(id, conversation);
        if let Some(text) = notice {
            self.post(
                id,
                conversation,
                Role::System,
                MessageContent::Notice {
                    text,
                    tone: NoticeTone::Warning,
                },
            );
        }
        self.emit(Event::TurnFinished {
            conversation: id.clone(),
            turn: turn.id.clone(),
        });
        self.emit(Event::ActivityFinished {
            id: turn.activity,
            outcome,
        });
        // After a model failure, check the setup again (a missing or rejected
        // key shows there), once the user has been told what happened.
        if failed {
            self.refresh_setup();
        }
        self.decide(&mut state, id)
    }

    /// Stream a turn's text and reasoning to the UI.
    fn turn_sink(&self, id: &ConversationId, turn: &Turn) -> TurnSink {
        let events = self.events.clone();
        let conversation = id.clone();
        let turn_id: TurnId = turn.id.clone();
        let activity = turn.activity;
        Arc::new(move |event| {
            let event = match event {
                TurnEvent::TextDelta(text) => Event::ReplyDelta {
                    conversation: conversation.clone(),
                    turn: turn_id.clone(),
                    text,
                },
                TurnEvent::ThinkingDelta(text) => Event::ThinkingDelta {
                    conversation: conversation.clone(),
                    turn: turn_id.clone(),
                    text,
                },
                TurnEvent::ToolCallStarted { name, .. } => Event::ActivityDoing {
                    id: activity,
                    task: None,
                    doing: Doing {
                        stage: None,
                        tool: Some(name),
                    },
                },
            };
            events.emit(event);
        })
    }
}

/// The conversation `id`, which stays in memory for the session.
pub(crate) fn conversation<'a>(
    state: &'a mut State,
    id: &ConversationId,
) -> &'a mut crate::conversation::Conversation {
    state
        .conversations
        .get_mut(id)
        .expect("conversations stay in memory for the whole session")
}

/// What the user chose, in words, or why the answer does not fit the
/// question: an option it does not have, or words for one that takes only
/// its options.
pub(crate) fn choice_text(question: &Question, answer: &Answer) -> Result<String, &'static str> {
    match answer {
        Answer::Option(index) => question
            .options
            .get(*index)
            .map(|option| option.label.clone())
            .ok_or(NO_SUCH_OPTION),
        Answer::Text(_) if !question.allow_free_text => Err(OPTIONS_ONLY),
        Answer::Text(text) => Ok(text.clone()),
    }
}

/// A notice for a reply that stopped early.
pub(crate) fn stop_notice(stop: StopReason) -> Option<String> {
    match stop {
        StopReason::MaxTokens => Some(
            "The reply hit the length limit and was cut short; say 'continue' to get the rest."
                .to_string(),
        ),
        StopReason::Refusal => {
            Some("The model declined this request. Try rephrasing it.".to_string())
        }
        StopReason::EndTurn | StopReason::ToolUse | StopReason::Cancelled => None,
    }
}

/// A model failure in words the user can act on. A conversation grown past
/// the model's context window needs a new one, whatever the error's kind.
pub(crate) fn explain(error: &ReasonerError) -> String {
    let text = error.to_string().to_lowercase();
    if CONTEXT_SIGNALS.iter().any(|signal| text.contains(signal)) {
        return format!(
            "This conversation has grown too long for the model ({error}). Start a new \
             conversation to keep going; the project's decisions and tasks carry over to it."
        );
    }
    match error {
        // Nothing connected at all says it twice: the sentence alone.
        ReasonerError::NoCredentials(detail) if detail == polywright_backend::NOT_CONNECTED => {
            format!(
                "The Project Agent has no model connected. {}",
                polywright_core::providers::connect_sentence()
            )
        }
        ReasonerError::NoCredentials(detail) => format!(
            "The Project Agent has no model connected ({detail}). {}",
            polywright_core::providers::connect_sentence()
        ),
        ReasonerError::Unauthorized(detail) => format!(
            "The model provider rejected your key or sign-in ({detail}); check it in Settings › \
             Providers."
        ),
        ReasonerError::RateLimited(detail) => format!(
            "The model API is rate-limiting requests ({detail}). Wait a moment, then send your \
             message again."
        ),
        ReasonerError::Transport(detail) => format!(
            "Could not reach the model API ({detail}). Check your connection, then try again."
        ),
        ReasonerError::Protocol(detail) => format!(
            "The model API answered with something PolyWright did not understand ({detail}). \
             Try again; if it keeps happening, check for a PolyWright update."
        ),
        ReasonerError::Unavailable(detail) => format!(
            "No connected model provider can answer right now ({detail}). Check Settings › \
             Providers, then send your message again."
        ),
        ReasonerError::NoModel(detail) => format!(
            "The connected provider has no model the Project Agent can run on ({detail}). \
             Choose another provider in Settings › Providers."
        ),
        ReasonerError::Bug(detail) => format!(
            "PolyWright hit a bug while calling the model ({detail}). Try again; a crash report \
             was saved, and Help > Report a Bug… can include it."
        ),
    }
}

#[cfg(test)]
mod tests;
