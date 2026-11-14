//! The Project Agent's tool that starts one of the project's jobs: a
//! `command` item, run as its panel's Run button runs it, only when the
//! user asks.

use polywright_backend::ToolSpec;
use polywright_backend::tools::RUN_JOB;
use serde_json::json;

use super::spec;

/// [`RUN_JOB`]: start one `command` item the `commands` context lists.
pub(super) fn run_job() -> ToolSpec {
    spec(
        RUN_JOB,
        "Start one of the project's jobs, a command item the `commands` context lists, as its \
         panel's Run button does: the same checks and the same approvals, so it may wait for \
         the user's approval, which they see in the conversation, and its output, its run and \
         its button's state show on its panel. Use it only when the user's message in this turn \
         asks for that job to be run and exactly one command item matches. When \"build\", \
         \"run\" or \"test\" could mean work rather than the job, or more than one job could \
         be meant, ask first. Never start a job to check your own work, because a task \
         finished, or from a notice. The result says at once whether it started (and on which \
         panel), waits for the user's approval, is running already, or can't run and why; the \
         conversation is told how it ends.",
        json!({
            "type": "object",
            "properties": {
                "command": {
                    "type": "string",
                    "description": "The command item's key, as the `commands` context lists \
                                    it, such as command/test."
                }
            },
            "required": ["command"],
            "additionalProperties": false
        }),
    )
}
