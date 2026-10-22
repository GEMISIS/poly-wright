//! Live app views, for the tasks that add or fix the client an app uses to
//! render into a panel's `live_view`.
//!
//! PolyWright ships no client library: the specialist writes the client in
//! the app's own language from the protocol text ([`pipeui_surface::PROTOCOL`]).
//! Only a task the Project Agent marks as concerning a live view (the
//! `live_view` flag on `dispatch_specialist` and `follow_up_task`) gets it,
//! so no other task pays for 13 KB of context it doesn't need. An explicit
//! flag, rather than guessing from the task's words, keeps that decision
//! with the agent that talked to the user, and testable.
//!
//! The text starts with how to run its check, `surface-test`, naming this
//! PolyWright's own program: the app a user opened is rarely on `PATH`.

use std::path::Path;

use polywright_backend::tools::DispatchArgs;

/// The input that carries the protocol: the coder, investigator, scaffolder
/// and panel planner declare it, and a project agent's graph gets it
/// declared when a task sends it.
pub(crate) const LIVE_VIEW_PROTOCOL: &str = "live_view_protocol";

/// The protocol, after how to run its check with `program`, PolyWright's
/// own program when it is known.
pub(crate) fn protocol(program: Option<&Path>) -> String {
    let check = match program {
        Some(program) => format!(
            "Check the client with `\"{}\" surface-test -- <the app's run command>`: that \
             is the PolyWright running this task, so it works whether or not `polywright` \
             is on PATH.",
            program.display()
        ),
        None => {
            "Check the client with `polywright surface-test -- <the app's run command>`.".to_owned()
        }
    };
    format!("{check}\n\n{}", pipeui_surface::PROTOCOL)
}

/// The [`LIVE_VIEW_PROTOCOL`] input for `args`, when the task concerns a
/// live view: a named input of its own, never text added to the task, so
/// the task's record and card stay what the user asked.
pub(crate) fn give(args: &DispatchArgs, program: Option<&Path>) -> Option<(String, String)> {
    args.live_view
        .then(|| (LIVE_VIEW_PROTOCOL.to_owned(), protocol(program)))
}

#[cfg(test)]
mod tests;
