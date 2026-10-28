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

/// `status`, a finished task's, with Leviath's words for a run that ended
/// without its final output said plainly ([`RUN_ENDED`]).
pub(crate) fn plain(status: TaskStatus) -> TaskStatus {
    match status {
        TaskStatus::Failed { message } => TaskStatus::Failed {
            message: reword(&message, RUN_ENDED),
        },
        other => other,
    }
}

#[cfg(test)]
mod tests;
