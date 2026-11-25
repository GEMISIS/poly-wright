//! The Project Agent's `run` ([`RunArgs`]): one of the project's own
//! agents on one or more of its items, and the runs that follow.
//!
//! A run is a dispatch in fewer words. Each step becomes the
//! `dispatch_specialist` call it stands for ([`DispatchCall`]): the agent,
//! its items as the targets it fills, its piece as the slot, and the note
//! as the task in words. From there it is started exactly as a dispatch
//! is, so a hooked-up agent runs ([`crate::run`]), one saved in the old
//! format is refused before anything is asked ([`crate::agent_convert`]),
//! several items are asked about once and run side by side, and `then` is
//! a plan in order ([`crate::chains`]).

use std::sync::Arc;

use polywright_backend::tools::{DispatchArgs, DispatchCall, DispatchStep, RunArgs, RunStep};
use polywright_core::ConversationId;

use crate::service::Service;

/// What a run that names no piece and no note asks of its agent.
const MAKE_IT: &str = "Make what you make for the item you are given, from its pieces and the \
    items it links to, as your instructions say.";

impl Service {
    /// run, from the call `call` in the conversation `id`: each step as
    /// the dispatch it stands for, started as `dispatch_specialist` starts
    /// one. The message says why it can't start: an agent that isn't one
    /// of the project's own, or a step with no item.
    pub(crate) fn run_agents(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        args: RunArgs,
    ) -> Result<Option<String>, String> {
        let first = self.as_dispatch(&args.first())?;
        let mut then = Vec::new();
        for step in &args.then {
            let DispatchCall { args, targets, .. } = self.as_dispatch(step)?;
            then.push(DispatchStep { args, targets });
        }
        self.dispatch_call(id, call, DispatchCall { then, ..first })
    }

    /// The dispatch `step` stands for.
    fn as_dispatch(&self, step: &RunStep) -> Result<DispatchCall, String> {
        let agent = &step.agent;
        let Some(made) = self.maker(agent) else {
            return Err(self.not_ours(agent));
        };
        if step.items.is_empty() {
            return Err(format!(
                "run names no item for \"{agent}\": give the items it fills, each as kind/id"
            ));
        }
        let title = match &step.piece {
            Some(piece) => format!("{}: {piece}", made.name),
            None => format!("Run {}", made.name),
        };
        let note = step
            .note
            .as_deref()
            .map(str::trim)
            .filter(|note| !note.is_empty());
        let task = match (note, &step.piece) {
            (Some(note), _) => note.to_owned(),
            (None, Some(piece)) => format!(
                "Make the `{piece}` of the item you are given, from its pieces and the items it \
                 links to, as your instructions say."
            ),
            (None, None) => MAKE_IT.to_owned(),
        };
        // One item is the target; several are a target each.
        let (target, targets) = match step.items.as_slice() {
            [one] => (Some(one.clone()), Vec::new()),
            many => (None, many.to_vec()),
        };
        Ok(DispatchCall {
            args: DispatchArgs {
                specialist: agent.clone(),
                title,
                task,
                constraints: Vec::new(),
                acceptance: Vec::new(),
                live_view: false,
                items: Vec::new(),
                target,
                focus: None,
                ambiguous: false,
                animation: None,
                slot: step.piece.clone(),
                count: None,
                missing: false,
                file: None,
                inputs: Default::default(),
                copy: Vec::new(),
                repairing: None,
            },
            targets,
            then: Vec::new(),
        })
    }

    /// Why `agent` can't be run: it is a built-in agent, which
    /// dispatch_specialist hands work to, or none of the project's.
    fn not_ours(&self, agent: &str) -> String {
        if self.catalog.specialist(agent).is_some() {
            return format!(
                "\"{agent}\" is a built-in agent, which run doesn't start: hand it work with \
                 dispatch_specialist"
            );
        }
        let ours: Vec<String> = self.makers().into_iter().map(|maker| maker.id).collect();
        format!(
            "this project has no agent \"{agent}\"; its own agents are {}",
            crate::hookup::listing(&ours, "none yet")
        )
    }
}
