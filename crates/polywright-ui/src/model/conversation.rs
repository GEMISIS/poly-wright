//! The open conversation: its messages, the turn being streamed, and what the
//! user has sent that the worker has not echoed yet.

use std::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

use polywright_core::conversation::{
    Answer, ConversationKind, Message, MessageContent, Question, Role,
};
use polywright_core::{ConversationId, DecisionId, QuestionId, TaskId, TurnId};

/// The Project Agent's turn in progress.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Turn {
    /// The turn.
    pub(crate) id: TurnId,
    /// The reply streamed so far. Cleared when the final message arrives.
    pub(crate) reply: String,
    /// The reasoning summary streamed so far.
    pub(crate) thinking: String,
}

/// What the shell knows about the open conversation.
#[derive(Debug, Default)]
pub(crate) struct Conversation {
    /// The conversation, once the worker has opened one.
    pub(crate) id: Option<ConversationId>,
    /// Which agent it is with: the Project Agent, or the Project Creator
    /// in one of its modes.
    pub(crate) kind: ConversationKind,
    /// Whether a conversation was asked for and has not opened yet.
    pub(crate) opening: bool,
    /// Its messages, oldest first.
    pub(crate) messages: Vec<Message>,
    /// The turn being streamed, if one is running.
    pub(crate) turn: Option<Turn>,
    /// Messages sent to the worker that it has not echoed back yet, oldest
    /// first.
    pub(crate) outgoing: Vec<String>,
    /// Answers sent that the worker has not echoed back yet.
    pub(crate) answering: BTreeMap<QuestionId, Answer>,
    /// Assumptions the user asked to change.
    pub(crate) changing: BTreeSet<DecisionId>,
    /// Whether the user asked to stop the running turn.
    pub(crate) stopping: bool,
    /// Every question asked, by id, for showing an answer's words.
    pub(crate) questions: BTreeMap<QuestionId, Question>,
    /// Every answer given, by question.
    pub(crate) answers: BTreeMap<QuestionId, Answer>,
    /// When each finished task's result was posted.
    pub(crate) finished: BTreeMap<TaskId, SystemTime>,
    /// Why an answer was refused, by question, until the user answers again.
    pub(crate) answer_refusals: BTreeMap<QuestionId, String>,
    /// Why a change to an assumption was refused, until the user tries again.
    pub(crate) change_refusals: BTreeMap<DecisionId, String>,
    /// Why the last message, stop or conversation command was refused,
    /// until the user sends another. It outlives the conversation, since a
    /// refused start is followed by another conversation opening.
    pub(crate) refusal: Option<String>,
    /// Messages the worker refused, to go back into the composer.
    pub(crate) returned: Vec<String>,
}

impl Conversation {
    /// A conversation opened with `messages` as its history.
    pub(crate) fn opened(
        &mut self,
        id: ConversationId,
        messages: Vec<Message>,
        kind: ConversationKind,
    ) {
        *self = Self {
            id: Some(id),
            kind,
            refusal: self.refusal.take(),
            returned: std::mem::take(&mut self.returned),
            ..Self::default()
        };
        for message in messages {
            self.push(message);
        }
    }

    /// Whether an event about `conversation` is about this one.
    fn is_current(&self, conversation: &ConversationId) -> bool {
        self.id.as_ref() == Some(conversation)
    }

    /// A message was added to `conversation`.
    pub(crate) fn added(&mut self, conversation: &ConversationId, message: Message) {
        if !self.is_current(conversation) {
            return;
        }
        match (&message.role, &message.content) {
            (Role::User, MessageContent::Text { text }) => {
                if let Some(index) = self.outgoing.iter().position(|sent| sent == text) {
                    self.outgoing.remove(index);
                }
            }
            (Role::Agent, MessageContent::Text { .. }) => {
                // The final reply replaces the streamed one.
                if let Some(turn) = self.turn.as_mut() {
                    turn.reply.clear();
                }
            }
            _ => {}
        }
        self.push(message);
    }

    /// Record `message` and index what it says.
    fn push(&mut self, message: Message) {
        match &message.content {
            MessageContent::Question(question) => {
                self.questions.insert(question.id.clone(), question.clone());
            }
            MessageContent::Answer { question, answer } => {
                self.answering.remove(question);
                self.answers.insert(question.clone(), answer.clone());
            }
            MessageContent::TaskFinished { task, .. } => {
                self.finished.insert(task.clone(), message.at.into());
            }
            _ => {}
        }
        self.messages.push(message);
    }

    /// A turn started in `conversation`.
    pub(crate) fn turn_started(&mut self, conversation: &ConversationId, turn: TurnId) {
        if self.is_current(conversation) {
            self.stopping = false;
            self.turn = Some(Turn {
                id: turn,
                reply: String::new(),
                thinking: String::new(),
            });
        }
    }

    /// The turn `turn` of `conversation`, started now if the shell missed its
    /// start.
    fn turn_mut(&mut self, conversation: &ConversationId, turn: TurnId) -> Option<&mut Turn> {
        if !self.is_current(conversation) {
            return None;
        }
        if self.turn.as_ref().is_none_or(|current| current.id != turn) {
            self.turn = Some(Turn {
                id: turn,
                reply: String::new(),
                thinking: String::new(),
            });
        }
        self.turn.as_mut()
    }

    /// More of the reply arrived.
    pub(crate) fn reply_delta(&mut self, conversation: &ConversationId, turn: TurnId, text: &str) {
        if let Some(turn) = self.turn_mut(conversation, turn) {
            turn.reply.push_str(text);
        }
    }

    /// More of the reasoning summary arrived.
    pub(crate) fn thinking_delta(
        &mut self,
        conversation: &ConversationId,
        turn: TurnId,
        text: &str,
    ) {
        if let Some(turn) = self.turn_mut(conversation, turn) {
            turn.thinking.push_str(text);
        }
    }

    /// The turn `turn` ended.
    pub(crate) fn turn_finished(&mut self, conversation: &ConversationId, turn: &TurnId) {
        if self.is_current(conversation) && self.turn.as_ref().is_some_and(|t| &t.id == turn) {
            self.turn = None;
            self.stopping = false;
        }
    }

    /// The answer to `question`, given or on its way.
    pub(crate) fn answer_to(&self, question: &QuestionId) -> Option<(&Answer, bool)> {
        match self.answers.get(question) {
            Some(answer) => Some((answer, false)),
            None => self.answering.get(question).map(|answer| (answer, true)),
        }
    }

    /// The words of `answer` to `question`: the option's label, or the text.
    pub(crate) fn answer_text(&self, question: &QuestionId, answer: &Answer) -> String {
        match answer {
            Answer::Text(text) => text.clone(),
            Answer::Option(index) => self
                .questions
                .get(question)
                .and_then(|question| question.options.get(*index))
                .map_or_else(
                    || format!("Option {}", index + 1),
                    |option| option.label.clone(),
                ),
        }
    }

    /// The answer to `question` was refused: the question is open again,
    /// with the reason.
    pub(crate) fn answer_refused(&mut self, question: QuestionId, message: String) {
        self.answering.remove(&question);
        self.answer_refusals.insert(question, message);
    }

    /// The change to the assumption `decision` was refused: it can be
    /// changed again, and the reason shows.
    pub(crate) fn change_refused(&mut self, decision: DecisionId, message: String) {
        self.changing.remove(&decision);
        self.change_refusals.insert(decision, message);
    }

    /// A message, stop or conversation command about `conversation` was
    /// refused. Opening one stops waiting. In the open conversation, a
    /// pending Stop is what was refused if there is one; otherwise the
    /// messages not yet shown were, and they go back to the composer.
    pub(crate) fn refused(&mut self, conversation: &ConversationId, message: String) {
        self.opening = false;
        if self.is_current(conversation) {
            if self.stopping {
                self.stopping = false;
            } else {
                self.returned.append(&mut self.outgoing);
            }
        }
        self.refusal = Some(message);
    }

    /// Forget everything waiting on the worker, which has stopped.
    pub(crate) fn worker_stopped(&mut self) {
        self.opening = false;
        self.stopping = false;
        self.answering.clear();
        self.changing.clear();
    }
}

#[cfg(test)]
mod tests;
