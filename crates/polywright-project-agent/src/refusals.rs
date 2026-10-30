//! Leviath's words for a run that ended without its final output, said
//! plainly: the run did not "never call submit_output", it ran out of
//! replies before submitting ([`plain`], [`reword`]).

use std::collections::BTreeSet;

use polywright_core::TaskId;
use polywright_core::task::TaskStatus;
use serde_json::Value;

use crate::service::Service;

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

/// What a task's refused `submit_output` calls showed of the arguments they
/// sent, and the property names its output stage's schema declares: the
/// evidence for [`FIELDS_AS_ARGUMENTS`]. Names only; the values of an
/// argument can be large.
#[derive(Debug, Clone, Default)]
pub(crate) struct Refused {
    /// The property names of the schema its output stage declares.
    fields: BTreeSet<String>,
    /// The argument names every refused call sent, together.
    keys: BTreeSet<String>,
}

impl Refused {
    /// Take in the property names of the schema `graph`'s output stage
    /// declares.
    pub(crate) fn declare(&mut self, graph: &Value) {
        let stages = graph["stages"].as_array().into_iter().flatten();
        let declared = stages
            .filter(|stage| stage["mode"] == "output")
            .filter_map(|stage| stage["output"]["schema"]["properties"].as_object())
            .flat_map(|properties| properties.keys().cloned());
        self.fields.extend(declared);
    }

    /// Take in the argument names of one refused call.
    pub(crate) fn refuse(&mut self, keys: Vec<String>) {
        self.keys.extend(keys);
    }

    /// Whether a refused call sent an argument the schema declares: the
    /// answer's fields passed as the tool's arguments.
    fn sent_fields(&self) -> bool {
        self.keys.intersection(&self.fields).next().is_some()
    }
}

/// `message`, with [`FIELDS_AS_ARGUMENTS`] added when it says every
/// submission was refused and the last refusal was [`NOT_JSON`], and the
/// refused calls sent arguments the schema declares (`refused`). Any other
/// message is returned as it is: Leviath's words already say that every
/// submission was refused and show the last refusal.
pub(crate) fn with_fix(message: &str, refused: &Refused) -> String {
    let said = message.contains(EVERY_REFUSED) && message.contains(NOT_JSON);
    match said && refused.sent_fields() {
        true => format!("{message}; {FIELDS_AS_ARGUMENTS}"),
        false => message.to_string(),
    }
}

/// `status`, a finished task's, with Leviath's words for a run that ended
/// without its final output said plainly ([`RUN_ENDED`]), and the fix named
/// when every submission was refused as not JSON ([`with_fix`]).
pub(crate) fn plain(status: TaskStatus, refused: &Refused) -> TaskStatus {
    match status {
        TaskStatus::Failed { message } => TaskStatus::Failed {
            message: with_fix(&reword(&message, RUN_ENDED), refused),
        },
        other => other,
    }
}

impl Service {
    /// Keep the argument names of a refused `submit_output` call of the
    /// live task `task`.
    pub(crate) fn note_refusal(&self, task: &TaskId, keys: Vec<String>) {
        let mut state = self.state();
        let live = state.tasks.get_mut(task);
        let live = live.expect("a watched task stays live until it finishes");
        live.refused.refuse(keys);
    }

    /// Keep the property names the output stage of `graph`, the one just
    /// dispatched as the live task `task`, declares.
    pub(crate) fn note_output(&self, task: &TaskId, graph: &Value) {
        let mut state = self.state();
        let live = state.tasks.get_mut(task);
        let live = live.expect("the task was just made live");
        live.refused.declare(graph);
    }
}

#[cfg(test)]
mod tests;
