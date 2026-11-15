//! What a task is handed to copy from: the `copied` context.
//!
//! A request may be about taking what one item holds somewhere else: into
//! a new item, onto another, of the same kind or another ("make a boss of
//! this slime"). The items it takes from are not what the task changes,
//! so they are not among its `items`: a dispatch names them in `copy`, a
//! panel's agent button in its `copy` param. For that one task they are
//! described in a context of their own, `copied`, each with its fields,
//! its links and its files, and their files are attached.
//!
//! The run places what it carries with `propose_copy`
//! ([`crate::context_mcp`]), the store's one copy
//! ([`polywright_context::Mutation::CopyItem`]): fields, files and links go
//! as they are, the target records what it was copied from, and what the
//! target's kind does not take comes back named, for the agent to make or
//! say. The items copied are outside the run's scope
//! ([`crate::feed`]): it reads them and changes none.
//!
//! Nothing is kept between requests. The context is this task's alone.
//!
//! ```mermaid
//! flowchart LR
//!   button["ctl.invoke copy: $enemy"] --> args["a dispatch's copy"]
//!   chat["dispatch_specialist copy: [enemy/slime]"] --> args
//!   args --> copied["the copied context, and the files attached"]
//!   copied --> run["the run"]
//!   run -->|propose_copy| store["the store's copy: a new item, or onto another"]
//! ```

use std::path::Path;

use polywright_backend::TaskAttachment;
use polywright_backend::tools::DispatchArgs;
use polywright_core::item::ItemKey;
use serde_json::Value;

use crate::service::Service;

/// The input a task's copied items are described in.
pub(crate) const COPIED: &str = "copied";

/// How the `copied` context starts: what it holds is for, and how it is
/// placed.
const LEAD: &str = "Copied for this task: what to place where the task says, never what to \
     change. Place what you carry with propose_copy (its fields, files and links go as they \
     are, and the target records what it was copied from), naming what the target calls \
     differently in `map` and what the task changes on the way in `set`. What the answer says \
     was left out, the target's kind does not take: make it, or say so in your report.";

/// What a dispatch's copied items give its task.
#[derive(Debug, Default)]
pub(crate) struct Copied {
    /// Their files, to attach.
    pub(crate) attachments: Vec<TaskAttachment>,
    /// The `copied` context, when it copies any.
    pub(crate) context: Option<(String, String)>,
}

impl Service {
    /// Why the items `args` copies can't be handed to its specialist, in
    /// words that say what to do: one that is no item of the project's,
    /// or a specialist that works on no items.
    pub(crate) fn check_copied(&self, args: &DispatchArgs) -> Result<(), String> {
        if args.copy.is_empty() {
            return Ok(());
        }
        for text in &args.copy {
            let key = ItemKey::parse(text)?;
            self.item(&key)?
                .ok_or_else(|| format!("There is no item {key} in this project to copy."))?;
        }
        // The item writer is built in for exactly this; a project's own
        // agent places one when it works on items.
        let places = args.specialist == polywright_agents::ITEM_WRITER_ID
            || self
                .project_specialist(&args.specialist)
                .is_some_and(|own| !(own.consumes.is_empty() && own.produces.is_empty()));
        match places {
            true => Ok(()),
            false => Err(format!(
                "The {} specialist works on no items, so it has nothing to place a copy with. \
                 Copy the item yourself with copy_item, or dispatch the item writer \
                 (item-writer), or an agent made for this project that consumes or produces \
                 the kinds involved.",
                args.specialist
            )),
        }
    }

    /// What the items `args` copies give its task, whose graph is `graph`
    /// and whose copy of the project is the folder `copy`: each described
    /// in the `copied` context, and its files attached.
    pub(crate) fn hand_copied(&self, args: &DispatchArgs, graph: &Value, copy: &Path) -> Copied {
        if args.copy.is_empty() {
            return Copied::default();
        }
        let mut text = format!("{LEAD}\n");
        let mut files = Vec::new();
        for key in args.copy.iter().filter_map(|key| ItemKey::parse(key).ok()) {
            self.gather(&key, "- ", &mut text, &mut files);
        }
        let attached = self.attach(&files, graph, copy);
        attached.say_rest(&mut text);
        Copied {
            attachments: attached.files,
            context: Some((COPIED.to_owned(), text.trim_end().to_owned())),
        }
    }
}

#[cfg(test)]
mod tests;
