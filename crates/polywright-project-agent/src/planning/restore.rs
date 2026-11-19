//! A plan asked before PolyWright restarted, waiting again.
//!
//! A waiting plan is a tool call with no result yet and the question it
//! asked, held in memory with the proposal the call made. PolyWright
//! closing forgets it, though everything it was made from is saved: the
//! `propose_project` call and its arguments among the transcript's model
//! items, and the question among its messages. Read back without it, the
//! interview showed the question with no parts to leave out, refused an
//! accept that left any out, and took a plain accept as words given late,
//! which cost a model turn to propose the same plan again.
//!
//! So an interview read back from its transcript has its plan wait as it
//! did ([`waiting_plan`]). Nothing runs for it: the conversation only
//! holds the call and its question again, and the user's answer does what
//! it would have done in the session that asked. The call is outstanding
//! once more, so its result is the answer's, and it is never closed as
//! interrupted when the next turn runs ([`crate::turn::INTERRUPTED`]).

use polywright_backend::TurnItem;
use polywright_backend::tools::{PROPOSE_PROJECT, ProposeProjectArgs};
use polywright_core::conversation::{ConversationKind, MessageContent, Question};
use polywright_core::store::TranscriptRecord;

use crate::context;
use crate::conversation::{Asked, Outstanding, Purpose};
use crate::creator::Proposal;

/// The plan the interview of `kind` saved as `records` still waits on: its
/// `propose_project` call, the question it asked and the proposal it made,
/// as they stood when it was asked.
///
/// `None` when it waits on no plan, and whenever what is saved does not
/// say plainly which plan waits: another call is open beside it (the next
/// turn closes those as interrupted, and would close the plan's with
/// them), its question was answered or never shown, or its arguments no
/// longer read as a proposal, which is logged. The interview then reads
/// back as it always did, with nothing waiting.
pub(crate) fn waiting_plan(
    kind: ConversationKind,
    records: &[TranscriptRecord],
) -> Option<Outstanding> {
    let ConversationKind::Creator(mode) = kind else {
        return None;
    };
    let open = context::dangling_calls(&context::history(records));
    let [call] = open.as_slice() else {
        return None;
    };
    let (at, arguments) = proposed(records, call)?;
    let question = asked_after(&records[at..])?;
    let args = serde_json::from_value::<ProposeProjectArgs>(arguments)
        .map_err(|error| tracing::warn!(%error, "a waiting plan could not be read back"))
        .ok()?;
    Some(Outstanding {
        call: call.clone(),
        asked: Some(Box::new(Asked {
            question,
            purpose: Purpose::Create(Proposal::new(args, mode)),
            from: context::asked_from(records),
        })),
    })
}

/// Where among `records` the model called `propose_project` as `call`,
/// and the arguments it gave; `None` when `call` is another tool's.
fn proposed(records: &[TranscriptRecord], call: &str) -> Option<(usize, serde_json::Value)> {
    records.iter().enumerate().find_map(|(at, record)| {
        let items = context::history(std::slice::from_ref(record));
        items.into_iter().find_map(|item| match item {
            TurnItem::ToolCall {
                id,
                name,
                arguments,
                ..
            } if id == call && name == PROPOSE_PROJECT => Some((at, arguments)),
            _ => None,
        })
    })
}

/// The one question asked among `records`, which follow a plan's call,
/// that has no answer; `None` when there is none, or more than one, so
/// which is the plan's can't be told.
fn asked_after(records: &[TranscriptRecord]) -> Option<Question> {
    let messages = context::messages(records);
    let answered = |question: &Question| {
        messages.iter().any(|message| {
            matches!(&message.content,
                MessageContent::Answer { question: id, .. } if *id == question.id)
        })
    };
    let mut waiting = messages
        .iter()
        .filter_map(|message| match &message.content {
            MessageContent::Question(question) if !answered(question) => Some(question.clone()),
            _ => None,
        });
    let question = waiting.next()?;
    waiting.next().is_none().then_some(question)
}
