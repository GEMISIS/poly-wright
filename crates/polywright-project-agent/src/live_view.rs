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

use polywright_backend::SpecialistDefinition;
use polywright_backend::tools::DispatchArgs;

/// The input that carries the protocol, in the graphs that take it (the
/// coder's).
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

/// Give `args`' task the protocol when it concerns a live view: as the
/// [`LIVE_VIEW_PROTOCOL`] input when `definition`'s graph takes one, else
/// appended to the task itself, so a project specialist gets it too.
pub(crate) fn give(
    args: &mut DispatchArgs,
    definition: &SpecialistDefinition,
    program: Option<&Path>,
) -> Option<(String, String)> {
    if !args.live_view {
        return None;
    }
    let text = protocol(program);
    let takes = definition.graph["inputs"].as_array().is_some_and(|inputs| {
        inputs
            .iter()
            .any(|input| input["name"] == LIVE_VIEW_PROTOCOL)
    });
    if takes {
        return Some((LIVE_VIEW_PROTOCOL.to_owned(), text));
    }
    args.task = format!("{}\n\n# The live view protocol\n\n{text}", args.task);
    None
}

#[cfg(test)]
mod tests;
