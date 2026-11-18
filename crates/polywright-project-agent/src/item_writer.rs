//! The item writer's desk: what a built-in agent that makes and changes
//! items may do in the store.
//!
//! A project's own agents get a desk from the kinds they consume and
//! produce ([`crate::feed`]). The item writer
//! ([`polywright_agents::ITEM_WRITER_ID`]) is built in and names no kinds:
//! it is the agent a button or a dispatch names when a project has designed
//! none for the job, to turn an item into one of another kind, or fill an
//! item's fields and links from words. Its desk is made from the task
//! alone:
//!
//! - it may **change** the items the task names (`items`, and `target`),
//!   and no other;
//! - it may **create** items of any of the project's own kinds;
//! - what the task copies from (`copy`) is read at the version the task
//!   started on, and is outside what it may change unless the task names
//!   it too ([`crate::copied`]);
//! - with no item named, what it makes waits for the user's review, as any
//!   run's does; with one, it is placed when the run ends.
//!
//! It proposes through the context tools ([`crate::context_mcp`]), which
//! its graph names stage by stage, so it is given no tool beyond those.

use std::path::Path;

use polywright_backend::tools::DispatchArgs;
use polywright_context::RunScope;
use polywright_context::stage::{Placement, RunDesk};
use polywright_core::TaskId;
use serde_json::Value;

use crate::context_mcp::Access;
use crate::feed::{ContextSpec, feed};
use crate::service::Service;

impl Service {
    /// Give the item writer's task `task` on `args`, working in `copy`, its
    /// desk, and declare the context tools on `graph`. Nothing fails the
    /// task: a desk that can't be written is logged, and the run works
    /// without the tools.
    pub(crate) fn writer_desk(
        &self,
        task: &TaskId,
        args: &DispatchArgs,
        copy: &Path,
        graph: &mut Value,
    ) {
        let named: Vec<String> = args.items.iter().chain(&args.target).cloned().collect();
        let ids = named.iter().chain(&args.copy).cloned().collect();
        let spec = ContextSpec {
            ids,
            ..ContextSpec::default()
        };
        let fed = feed(self.model(), &spec);
        let kinds = self.store.load_kinds().unwrap_or_default();
        let scope = RunScope {
            create_kinds: kinds.iter().map(|kind| kind.id.to_string()).collect(),
            mutate_items: named.iter().cloned().collect(),
            mutate_kinds: Default::default(),
        };
        let placement = match named.is_empty() {
            true => Placement::Review,
            false => Placement::Direct,
        };
        let desk = RunDesk {
            run: task.0.clone(),
            agent: polywright_agents::ITEM_WRITER_ID.to_owned(),
            scope,
            fed: fed.versions(),
            placement,
            workspace: Some(copy.to_path_buf()),
            ..RunDesk::default()
        };
        if let Err(error) = self.open_desk(&desk, graph, Access::Propose) {
            tracing::warn!(%error, task = %task.0, "the item writer's desk could not be written");
        }
    }
}

#[cfg(test)]
mod tests;
