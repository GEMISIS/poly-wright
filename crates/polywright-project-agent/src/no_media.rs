//! A media task whose model answered, again and again, without the media
//! it was asked for.
//!
//! When a stage that makes a picture, a sound or a video gets replies that
//! hold none of it, Leviath asks no more after three (each reply is a paid
//! generation) and fails the run with a sentence tagged [`NO_MEDIA`]:
//! `[no-media] stage '<stage>' makes <family>, and <n> replies in a row
//! carried none.`, then what the last reply held. The sentence is written
//! for someone at a terminal: it names the stage, and ends with a `lev`
//! command. It also says "on the provider it ran on", which reads as
//! trouble reaching a provider ([`crate::model_hint`]), when the model was
//! reached and answered every time.
//!
//! So a failure carrying Leviath's sentence is told in PolyWright's own
//! words ([`no_media_words`]): which model answered, when PolyWright is
//! sure of it ([`Service::answered_by`]), how many times, with what and
//! without which medium, that it was not asked again because each answer
//! is paid for, and the model's own last words when Leviath quotes them
//! ([`last_reply`]). The tag counts only where Leviath's sentence follows
//! it ([`carries_no_media`]): the same characters in a command's output or
//! a file's name are not it. Nothing is learned from it: one request a
//! model answered with words says nothing of what that model can make, so
//! it is not marked unfit and nothing is routed again. A `lev` built before
//! the tag sends the same sentence without it: that failure goes on as any
//! other ([`Service::failed_as`]).

use polywright_core::capability::medium;
use polywright_core::project_file::MEDIA;
use polywright_core::task::{TaskRecord, TaskStatus};

use crate::model_hint::with_model_hint;
use crate::service::Service;
use crate::tasks::{LiveTask, failed};

/// The tag Leviath opens a media stage's failure with when its model sent
/// none of the media the stage makes, reply after reply. The run's error
/// may have words before it.
pub(crate) const NO_MEDIA: &str = "[no-media]";

/// What follows [`NO_MEDIA`] straight away in Leviath's sentence, before
/// the stage's name.
const STAGE_OPENS: &str = " stage '";

/// What follows the stage's name in Leviath's sentence, before the family
/// it makes.
const STAGE_MAKES: &str = "' makes ";

/// What Leviath's first sentence ends with, after the count.
const NONE_CARRIED: &str = " replies in a row carried none";

/// What Leviath's sentence says just before the model's last reply.
const LAST_HELD: &str = "The last one held ";

/// What Leviath's sentence says of a last reply that held text, before the
/// quote.
const HELD_TEXT: &str = "text: \"";

/// What Leviath's sentence says of a last reply that held nothing.
const HELD_NOTHING: &str = "nothing at all";

/// What the model's last reply held, as Leviath's sentence says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LastReply {
    /// Words, quoted as Leviath quoted them (cut ending `...` when long).
    Said(String),
    /// Parts of another type, as Leviath names them, such as
    /// `application/json (2 bytes)`.
    Held(String),
    /// Parts of another type, and words with them.
    HeldAndSaid(String, String),
    /// Nothing at all.
    Nothing,
    /// The sentence doesn't say in a way PolyWright reads.
    Unknown,
}

/// Whether `message`, a failed task's words, holds Leviath's failure of a
/// media stage whose model sent none of its media: [`NO_MEDIA`] followed
/// by the shape of Leviath's sentence.
pub(crate) fn carries_no_media(message: &str) -> bool {
    tagged(message).is_some()
}

/// Leviath's sentence after the [`NO_MEDIA`] that opens it, or `None`
/// when no tag in `message` is followed by the sentence's shape: the
/// stage, then the count of replies in its first sentence.
fn tagged(message: &str) -> Option<&str> {
    message
        .match_indices(NO_MEDIA)
        .filter_map(|(at, tag)| message.get(at + tag.len()..))
        .find(|rest| {
            let first = rest.split(". ").next().unwrap_or_default();
            rest.starts_with(STAGE_OPENS) && first.contains(NONE_CARRIED)
        })
}

/// The stage `message`, Leviath's failure, names: the one that failed.
fn failed_stage(message: &str) -> Option<&str> {
    let named = tagged(message)?.trim_start_matches(STAGE_OPENS);
    named.split_once(STAGE_MAKES).map(|(stage, _)| stage)
}

/// How many replies in a row carried none of the media, as `message`
/// says; `None` when it doesn't say in a way PolyWright reads.
pub(crate) fn replies(message: &str) -> Option<u32> {
    let before = tagged(message)?
        .split(NONE_CARRIED)
        .next()
        .unwrap_or_default();
    before.rsplit(' ').next().unwrap_or_default().parse().ok()
}

/// The medium the stage makes, as `message` names it (`image` in "stage
/// 'edit' makes image, and ..."); `None` when it names none.
fn named_medium(message: &str) -> Option<String> {
    let (_, after) = tagged(message)?.split_once(STAGE_MAKES)?;
    let named = after.split([',', ' ']).next().unwrap_or_default().trim();
    (!named.is_empty()).then(|| named.to_owned())
}

/// What the model's last reply held, read out of `message`, Leviath's
/// failure: the parts it held, its words, both, or nothing. A quote may
/// hold `"` and `(` itself: it ends at the last `" (N characters)` of the
/// sentence, which only Leviath writes after it.
pub(crate) fn last_reply(message: &str) -> LastReply {
    let Some((_, held)) = tagged(message).and_then(|rest| rest.split_once(LAST_HELD)) else {
        return LastReply::Unknown;
    };
    if held.starts_with(HELD_NOTHING) {
        return LastReply::Nothing;
    }
    let (parts, said) = match held.split_once(HELD_TEXT) {
        Some((parts, quoted)) => (parts.trim_end_matches([',', ' ']), quote_in(quoted)),
        None => (held, None),
    };
    // Parts read as `type (size)`, one sentence: never Leviath's own
    // sentences after them.
    let parts = match parts.split_once(").") {
        Some((parts, _)) => format!("{parts})"),
        None => parts.to_owned(),
    };
    let parts = Some(parts).filter(|parts| parts.contains(" (") && !parts.contains(". "));
    match (parts, said) {
        (Some(parts), Some(said)) => LastReply::HeldAndSaid(parts, said.to_owned()),
        (Some(parts), None) => LastReply::Held(parts),
        (None, Some(said)) => LastReply::Said(said.to_owned()),
        (None, None) => LastReply::Unknown,
    }
}

/// The quote at the start of `quoted`, up to the `" (N characters)` that
/// closes it.
fn quote_in(quoted: &str) -> Option<&str> {
    let closes = |(at, close): &(usize, &str)| {
        let after = quoted.get(at + close.len()..).unwrap_or_default();
        let digits = after.trim_start_matches(|c: char| c.is_ascii_digit());
        digits.len() < after.len() && digits.starts_with(" characters)")
    };
    let (at, _) = quoted.match_indices("\" (").filter(closes).last()?;
    quoted.get(..at)
}

/// What one of `medium`'s files is called in a sentence (`picture` for
/// `image`), as the Media editor names its files; `medium` file for one it
/// doesn't show, such as a 3D model, and `media` when none is known.
fn noun(medium_name: &str) -> String {
    let known = MEDIA
        .iter()
        .find(|(_, _, mime)| medium(mime) == medium_name)
        .map(|(_, kind, _)| kind.noun().to_owned());
    match (known, medium_name.is_empty()) {
        (Some(noun), _) => noun,
        (None, true) => "media".to_owned(),
        (None, false) => format!("{medium_name} file"),
    }
}

/// The failure of a media task whose `model` (when known) answered
/// without the `medium` it makes, in PolyWright's words, from Leviath's
/// `message`: who answered, how many times and with what, why it was not
/// asked again, and what its last answer held and said when Leviath says.
/// Never a `lev` command, and never the stage's name.
pub(crate) fn no_media_words(model: Option<&str>, medium_name: &str, message: &str) -> String {
    let who = model.unwrap_or("The model");
    let what = noun(medium_name);
    let times = match replies(message) {
        Some(1) => "once".to_owned(),
        Some(count) => format!("{count} times in a row"),
        None => "again and again".to_owned(),
    };
    let last = last_reply(message);
    let with = match last {
        LastReply::Said(_) | LastReply::HeldAndSaid(..) => format!("with words and no {what}"),
        _ => format!("with no {what}"),
    };
    let lead = format!(
        "{who} answered {times} {with}, so PolyWright didn't ask it again: each answer is paid \
         for."
    );
    let quoted = |said: &str| format!("It said: \u{201c}{said}\u{201d}");
    match last {
        LastReply::Said(said) => format!("{lead} {}", quoted(&said)),
        LastReply::Held(parts) => format!("{lead} Its last answer held only {parts}."),
        LastReply::HeldAndSaid(parts, said) => {
            format!("{lead} Its last answer held {parts}. {}", quoted(&said))
        }
        LastReply::Nothing => format!("{lead} Its last answer was empty."),
        LastReply::Unknown => lead,
    }
}

impl Service {
    /// `status`, the failure of the finished `live` task as it stands once
    /// its models were checked ([`Service::gone_models`]), in the words the
    /// task ends with: Leviath's no-media failure in PolyWright's own
    /// ([`no_media_words`]), with no hint about keys or the connection and
    /// nothing learned; any other with the hint where it is owed
    /// ([`with_model_hint`]), after learning from a provider's refusal
    /// ([`Service::media_refusal`]), noting on `live` when that
    /// opened a request for a model ([`LiveTask::asked`]).
    pub(crate) fn failed_as(&self, live: &mut LiveTask, status: TaskStatus) -> TaskStatus {
        match &status {
            TaskStatus::Failed { message } if carries_no_media(message) => {
                let made = made_medium(&live.record, message);
                let model = self.answered_by(&live.record, failed_stage(message));
                failed(no_media_words(model.as_deref(), &made, message))
            }
            _ => {
                let stage = live.doing.stage.as_deref();
                let hinted = with_model_hint(status);
                let (status, asked) = self.media_refusal((&live.record, stage), hinted);
                live.asked |= asked;
                status
            }
        }
    }

    /// The bare name of the model that answered in `record`'s stage
    /// `stage`, the one that failed, when PolyWright is sure of it
    /// ([`Service::ran_on`]): the one model the run's record says answered
    /// it (a reply that held none of the media is an answer there); when
    /// the record says nothing, the one model the stage lists, a project
    /// agent's or the Media editor's. Never a model of another stage, nor
    /// one when the record names several or the stage lists several; `None`
    /// then, and the words say "The model".
    pub(crate) fn answered_by(&self, record: &TaskRecord, stage: Option<&str>) -> Option<String> {
        stage.and_then(|stage| self.ran_on(record, stage))
    }
}

/// The medium `record`'s task makes, by what it was started on: the type
/// of the file the Media editor changes, else the one medium its plan
/// makes, else the one Leviath's `message` names; empty when none says.
fn made_medium(record: &TaskRecord, message: &str) -> String {
    let landing = record.landing.as_ref();
    let edited = landing
        .and_then(|landing| landing.edit.as_ref())
        .map(|edit| medium(&edit.mime));
    let planned = landing
        .and_then(|landing| landing.items.as_ref())
        .and_then(|plan| match plan.makes.as_slice() {
            [one] => Some(medium(one)),
            _ => None,
        });
    edited
        .or(planned)
        .or_else(|| named_medium(message))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;
