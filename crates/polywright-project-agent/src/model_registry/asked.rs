//! The user's own answer to a registration: the question PolyWright words
//! for a row, and the answers to it PolyWright saw on their way to the
//! agent creator.
//!
//! The question is PolyWright's, not the agent's, so a yes is to one exact
//! row: it names the type, its family, whether it is text and its
//! extensions, and a registration with other values has another question.
//! The agent passes it on with `ask_user_confirm`; the user's answer comes
//! back through [`Service::answer_task`], which keeps it on the task
//! ([`Service::keep_answer`]) before it is sent, numbered in the order it
//! came, so the latest counts even when the backend's reply to it is lost.

use leviath_core::mime::registry::MimeRow;
use polywright_backend::{Interaction, InteractionAnswer, InteractionKind};
use polywright_core::{ConversationId, TaskId};

use crate::service::Service;

/// Leviath's word for the answer that says yes to a yes-or-no question.
pub(crate) const CONFIRM_YES: &str = "yes";

/// A yes-or-no question a task asked the user, and the answer the user gave
/// it through PolyWright.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Confirmed {
    /// The question, as the task asked it.
    pub(crate) question: String,
    /// Whether the user said yes.
    pub(crate) yes: bool,
    /// Its place among the answers kept this session: the latest is the
    /// highest.
    pub(crate) number: u64,
}

/// The question the user answers before `row`, for the type `mime`, is
/// added under a setting that asks: what is added, that the list is every
/// project's on this computer, and that it can be undone. It depends on the
/// row alone, so the same row always asks the same, and another row asks
/// another question.
pub(crate) fn question_for(mime: &str, row: &MimeRow) -> String {
    let text = match row.text {
        Some(true) => "read as text",
        _ => "not read as text",
    };
    let extensions: Vec<String> = row
        .extensions
        .iter()
        .flatten()
        .map(|ext| format!(".{ext}"))
        .collect();
    let files = match extensions.is_empty() {
        true => String::new(),
        false => format!(", files {}", extensions.join(", ")),
    };
    let family = row.family.as_deref().unwrap_or_default();
    format!(
        "Add the file type {mime} (family {family}, {text}{files}) to Leviath's list of file \
         types? The list is shared by every project on this computer, and the type can be \
         taken out again."
    )
}

/// `text` with its whitespace trimmed and each run of it made one space.
fn plain(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What `answer` says to `asked`, a yes-or-no question: yes for Approve or
/// the answer the question lists as its yes, no for a refusal or another
/// answer it lists, and `None` for anything else (words, a pick, an answer
/// it doesn't list), which answers neither way. The one place that says
/// whether an answer to a yes-or-no question is a yes.
pub(crate) fn says_yes(asked: &Interaction, answer: &InteractionAnswer) -> Option<bool> {
    match answer {
        InteractionAnswer::Approve => Some(true),
        InteractionAnswer::Deny { .. } => Some(false),
        InteractionAnswer::Option { id, .. } if asked.offers(id) => Some(id == CONFIRM_YES),
        _ => None,
    }
}

impl Service {
    /// Keep the user's `answer` to `asked` on `task` when `asked` is a
    /// yes-or-no question the answer says yes or no to, numbered after
    /// every answer kept before it.
    pub(crate) fn keep_answer(
        &self,
        task: &TaskId,
        asked: Option<&Interaction>,
        answer: &InteractionAnswer,
    ) {
        let asked = asked.filter(|asked| asked.kind == InteractionKind::Confirm);
        let Some((asked, yes)) = asked.and_then(|asked| Some((asked, says_yes(asked, answer)?)))
        else {
            return;
        };
        let mut state = self.state();
        state.answers_kept += 1;
        let number = state.answers_kept;
        let kept = Confirmed {
            question: asked.prompt.clone(),
            yes,
            number,
        };
        state
            .tasks
            .get_mut(task)
            .into_iter()
            .for_each(|live| live.confirmed.push(kept.clone()));
    }

    /// The user's latest answer, as PolyWright saw it, to `question` asked
    /// by an agent creator task working for the conversation `id`; `None`
    /// when none was seen. Answers go with their task, so a finished run's
    /// are forgotten.
    pub(crate) fn seen_answer(&self, id: &ConversationId, question: &str) -> Option<bool> {
        let question = plain(question);
        let creator = &self.catalog.agent_creator.id;
        let state = self.state();
        state
            .tasks
            .values()
            .filter(|live| live.record.specialist == *creator)
            .filter(|live| live.record.conversation.as_ref() == Some(id))
            .flat_map(|live| &live.confirmed)
            .filter(|seen| plain(&seen.question) == question)
            .max_by_key(|seen| seen.number)
            .map(|seen| seen.yes)
    }

    /// Forget every answer to `question` kept on any task: a yes is used
    /// once.
    pub(crate) fn forget_answers(&self, question: &str) {
        let question = plain(question);
        let mut state = self.state();
        for live in state.tasks.values_mut() {
            live.confirmed
                .retain(|seen| plain(&seen.question) != question);
        }
    }
}
