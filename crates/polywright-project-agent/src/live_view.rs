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
//!
//! A live view the user approved while setting up a new project waits for
//! its slice: two coders in one project at once change the same files
//! (the app's entry point, its build file), and their changes collide. The
//! slice's code task adds the client as one more goal ([`Service::fold_live_view`]);
//! a slice with no code, or none at all, starts the client's own coder
//! once it is built ([`Service::start_live_view`]).

use std::path::Path;
use std::sync::Arc;

use polywright_backend::tools::DispatchArgs;
use polywright_core::ConversationId;
use polywright_core::conversation::CreatorMode;
use polywright_core::creation::CreationRecord;
use polywright_core::worker::CreationStep;

use crate::service::Service;

/// The coder, which adds an app's live view client.
pub(crate) const CODER: &str = "coder";

/// The call the coder that wires an accepted live view runs under: nothing
/// waits for it.
pub(crate) const LIVE_VIEW_CALL: &str = "live_view";

/// The input that carries the protocol: the coder, investigator, scaffolder
/// and panel designer declare it, and a project agent's graph gets it
/// declared when a task sends it.
pub(crate) const LIVE_VIEW_PROTOCOL: &str = "live_view_protocol";

/// What the client's coder must keep: normal runs, and the project's
/// dependencies.
const CLIENT_CONSTRAINTS: [&str; 2] = [
    "The client only runs when `PIPEUI_VIEW` is set, so normal runs are unchanged.",
    "No new dependency.",
];

/// What shows the client works.
const CLIENT_ACCEPTANCE: &str = "`surface-test -- <the app's run command>` passes, and the \
    project's own tests still pass.";

/// The client's task, for the live view the user approved, `wanted`.
fn client_task(wanted: &str) -> String {
    format!(
        "The user approved a live view of this project's app in a panel: {wanted}. Add the \
         app's small client, in its own language, from the live view protocol."
    )
}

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

impl Service {
    /// Start the coder that adds the live view client the accepted proposal
    /// asked for, in the Project Agent's conversation `agent`, now that the
    /// starting setup has landed. The request is made once.
    ///
    /// It is queued rather than only offered in the closing notice: the
    /// user approved it by accepting a proposal that said so, so asking
    /// again would be a second question about the same thing, and an offer
    /// nobody takes up leaves the panel the plan notes needing a client it
    /// never gets. The coder is an ordinary task: it works in its own
    /// copy, lands like the rest with undo, and its report reaches the
    /// Project Agent, which builds the panel from it.
    ///
    /// While the project's slice is still to be built it waits, and the
    /// request is kept: the slice's code task takes it up
    /// ([`Service::fold_live_view`]), or setting up starts it once the
    /// slice is built.
    pub(crate) fn start_live_view(self: &Arc<Self>, agent: &ConversationId) {
        if self
            .creation_record()
            .is_some_and(|record| self.slice_to_build(&record))
        {
            return;
        }
        let mut wanted = None;
        self.change_record(&mut |record| wanted = record.live_view.take());
        let Some(wanted) = wanted else {
            return;
        };
        let args = DispatchArgs {
            specialist: CODER.to_string(),
            title: "Add the live view client".to_string(),
            task: client_task(&wanted),
            constraints: CLIENT_CONSTRAINTS.map(str::to_string).to_vec(),
            acceptance: vec![CLIENT_ACCEPTANCE.to_string()],
            live_view: true,
            items: Vec::new(),
            target: None,
            new_panels: Vec::new(),
            focus: None,
            ambiguous: false,
            animation: None,
            slot: None,
            count: None,
            missing: false,
        };
        let started = match self.dispatch_problem(CODER) {
            Some(problem) => Err(problem),
            None => self.begin_task(agent, LIVE_VIEW_CALL, args, None).map(drop),
        };
        if let Err(problem) = started {
            self.warn(format!(
                "The live view's client couldn't be started: {problem} Ask the Project Agent to \
                 add it when you're ready."
            ));
        }
    }

    /// Whether setting up as `record` says has a slice still to build: a
    /// new project's, set up slice first.
    pub(crate) fn slice_to_build(&self, record: &CreationRecord) -> bool {
        record.slice_first
            && self.slices()
            && record.mode == CreatorMode::NewProject
            && !record.settled(CreationStep::SliceBuild)
    }

    /// Add the live view the user approved, when it still waits, to `args`,
    /// the slice's code task, as its last goal, with the protocol: one coder
    /// writes the app and its client, so nothing collides. The request is
    /// taken: no coder of its own follows.
    pub(crate) fn fold_live_view(&self, args: &mut DispatchArgs) {
        let mut wanted = None;
        self.change_record(&mut |record| wanted = record.live_view.take());
        let Some(wanted) = wanted else {
            return;
        };
        args.task.push_str(&format!(
            "\n\nLast, the live view: {}",
            client_task(&wanted)
        ));
        args.constraints
            .extend(CLIENT_CONSTRAINTS.map(str::to_string));
        args.acceptance.push(CLIENT_ACCEPTANCE.to_string());
        args.live_view = true;
    }
}

#[cfg(test)]
mod tests;
