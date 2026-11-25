//! Starting an agent for the whole project
//! ([`polywright_core::hookup::Hookup::for_kind`] is `None`): one that
//! reads the project and reports, or one that changes its files.
//!
//! It picks no item, so its dispatch takes a task in words, a focus, and
//! items to read: those are told to it in words, in its `context` input,
//! as the built-in agents are told the items they work on. It lands on no
//! piece: the text block's answer goes to whoever asked, and the code
//! block's changes land as the coder's do, through its copy of the
//! project.

use std::path::Path;

use polywright_backend::tools::DispatchArgs;
use polywright_core::hookup::{HookedRun, Hookup};
use polywright_core::item::ItemKey;

use super::begin::refusal;
use crate::hookup::{Asked, BlueprintShape, Filled, fill_project, request};
use crate::items::Handed;
use crate::service::Service;

/// The arguments of `args` an agent for the whole project takes no part
/// of, by name: it picks no item and lands on no piece.
fn not_taken(args: &DispatchArgs) -> Vec<&'static str> {
    [
        ("target", args.target.is_some()),
        ("slot", args.slot.is_some()),
        ("inputs", !args.inputs.is_empty()),
        ("animation", args.animation.is_some()),
        ("live_view", args.live_view),
        ("count", args.count.is_some()),
        ("missing", args.missing),
        ("file", args.file.is_some()),
        ("copy", !args.copy.is_empty()),
    ]
    .into_iter()
    .filter_map(|(name, given)| given.then_some(name))
    .collect()
}

impl Service {
    /// The items `args` names, in words, for an agent's `context`: a line
    /// each, as the built-in agents are told theirs. Each was found when
    /// the dispatch was checked ([`Service::items_problem`]).
    fn items_told(&self, args: &DispatchArgs) -> Option<String> {
        let mut told = String::new();
        let keys = args
            .items
            .iter()
            .filter_map(|named| ItemKey::parse(named).ok());
        let items = keys.filter_map(|key| self.item(&key).ok().flatten());
        for item in items {
            crate::items::describe(&mut told, &item, "- ");
            told.push('\n');
        }
        (!told.is_empty()).then(|| format!("The items to work on:\n{}", told.trim_end()))
    }

    /// Read the dispatch `args` of `hookup`'s agent, for the whole project,
    /// whose blueprint `shape` describes: what its run is given. The
    /// message says what is wrong and what is valid.
    pub(super) fn prepare_project(
        &self,
        hookup: &Hookup,
        args: &DispatchArgs,
        shape: &BlueprintShape,
    ) -> Result<Filled, String> {
        let not_taken = not_taken(args);
        if !not_taken.is_empty() {
            return Err(format!(
                "\"{}\" works on the project as a whole, so it takes a task in words, a focus \
                 and items to read, not {}.",
                hookup.id,
                not_taken.join(", ")
            ));
        }
        let asked = Asked {
            task: Some(&args.task),
            note: None,
            focus: args.focus.as_deref(),
        };
        let context = self.items_told(args);
        let filled = fill_project(hookup, shape, &asked, context.as_deref());
        filled.map_err(|problems| refusal(hookup, "", &problems))
    }

    /// What `hookup`'s agent, for the whole project, is handed: its typed
    /// inputs (`filled`, for the blueprint `shape` describes) in its copy
    /// of the project at `copy`, and the record of how it was started. It
    /// has no plan: it lands on no piece.
    pub(super) fn hand_project(
        &self,
        hookup: &Hookup,
        shape: &BlueprintShape,
        (filled, copy): (&Filled, &Path),
    ) -> Handed {
        let (inputs, attachments) = request::request(filled, shape, copy, &self.project.root);
        let note = shape.input("note");
        Handed {
            attachments,
            inputs,
            hooked: Some(HookedRun {
                agent: hookup.id.clone(),
                blueprint: hookup.blueprint.clone(),
                note_region: note.and_then(|note| note.region.clone()),
                ..HookedRun::default()
            }),
            ..Handed::default()
        }
    }
}

#[cfg(test)]
mod tests;
