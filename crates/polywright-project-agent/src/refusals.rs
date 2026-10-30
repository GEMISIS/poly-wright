//! Leviath's words for a run that ended without its final output, said
//! plainly: the run did not "never call submit_output", it ran out of
//! replies before submitting ([`plain`], [`reword`]).

use polywright_core::task::TaskStatus;

/// Leviath's words for a stage that ended without its output, which is
/// misleading when every submission was refused.
pub(crate) const STAGE_NEVER_SUBMITTED: &str = "the stage that owes one never called submit_output";

/// What Leviath's whole message for a run that ended without its output
/// starts with.
pub(crate) const RUN_WITHOUT_OUTPUT: &str = "the run finished without the final output it requires";

/// Leviath's words for a fan-out worker that ended without its output.
pub(crate) const WORKER_WITHOUT_OUTPUT: &str =
    "worker finished without the final output its stage requires";

/// `message` with Leviath's words for a stage or worker that ended without
/// its output replaced by `explained`, what really happened. A message
/// without them is returned as it is.
pub(crate) fn reword(message: &str, explained: &str) -> String {
    let run = format!("{RUN_WITHOUT_OUTPUT}; {STAGE_NEVER_SUBMITTED}");
    for words in [run.as_str(), STAGE_NEVER_SUBMITTED, WORKER_WITHOUT_OUTPUT] {
        if message.contains(words) {
            return message.replace(words, explained);
        }
    }
    message.to_string()
}

/// What a task whose run ended without its final output is told instead of
/// Leviath's words: no stage of its own counts refusals, so it ran out.
pub(crate) const RUN_ENDED: &str =
    "the run ended without its final output: its last stage ran out of replies before submitting";

/// Leviath's words in a message for a stage whose every submission was
/// refused, with the last refusal after them.
pub(crate) const EVERY_REFUSED: &str = "every submission was refused";

/// Leviath's refusal of a submission whose `content` is not JSON.
pub(crate) const NOT_JSON: &str = "the final output is not valid json";

/// The one line a task whose every submission was refused as not JSON
/// gets, naming the fix: live run 15's coder filled the schema's fields as
/// `submit_output`'s own arguments, with prose as `content`, nine times
/// ([`polywright_core::report::WHOLE_IN_CONTENT`] now says so up front).
pub(crate) const FIELDS_AS_ARGUMENTS: &str = "the answer's fields were passed as the tool's \
    arguments; the whole JSON object goes in `content`";

/// `message`, with [`FIELDS_AS_ARGUMENTS`] added when it says every
/// submission was refused and the last refusal was [`NOT_JSON`]: the shape
/// of a schema'd answer handed in as arguments, since the refusal reads
/// the `content` alone. A message that says otherwise is returned as it
/// is.
pub(crate) fn with_fix(message: &str) -> String {
    match message.contains(EVERY_REFUSED) && message.contains(NOT_JSON) {
        true => format!("{message}; {FIELDS_AS_ARGUMENTS}"),
        false => message.to_string(),
    }
}

/// `status`, a finished task's, with Leviath's words for a run that ended
/// without its final output said plainly ([`RUN_ENDED`]), and the fix named
/// when every submission was refused as not JSON ([`with_fix`]).
pub(crate) fn plain(status: TaskStatus) -> TaskStatus {
    match status {
        TaskStatus::Failed { message } => TaskStatus::Failed {
            message: with_fix(&reword(&message, RUN_ENDED)),
        },
        other => other,
    }
}

#[cfg(test)]
mod tests;
