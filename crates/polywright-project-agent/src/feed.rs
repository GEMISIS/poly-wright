//! Feeding a built-in agent's run on the context server: the items it is
//! given, at which versions, and its desk.
//!
//! The item writer is fed the items its dispatch names by key ([`feed`]),
//! at their versions now: what it proposes about an item is held if the
//! item changes before it is placed. The desk ([`RunDesk`]) holds that,
//! beside its scope and where its proposals go, and the run's graph is
//! given the context tools ([`Service::open_desk`]).

use std::collections::BTreeMap;

use polywright_context::Store;
use polywright_context::item::ItemKey;
use polywright_context::stage::{RunDesk, StagedRun};
use serde_json::Value;

use crate::context_mcp::{Access, ContextSite, with_context_tools};
use crate::service::Service;

/// The most items one run is fed.
pub(crate) const MAX_FED: usize = 32;

/// What a run was fed: the items, in order, at their versions now.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Fed {
    /// Each item's key, at its version, in the order fed.
    pub(crate) items: Vec<(String, u64)>,
}

impl Fed {
    /// Each item's version, by key.
    pub(crate) fn versions(&self) -> BTreeMap<String, u64> {
        self.items.iter().cloned().collect()
    }

    /// Add `key` at `version`, unless it is fed already or the feed is
    /// full.
    fn push(&mut self, key: String, version: u64) {
        if self.items.len() < MAX_FED && !self.items.iter().any(|(fed, _)| *fed == key) {
            self.items.push((key, version));
        }
    }
}

/// The items `ids` names that exist in `store` now, at their versions, at
/// most [`MAX_FED`] of them. What can't be read feeds nothing.
pub(crate) fn feed(store: &Store, ids: &[String]) -> Fed {
    let mut fed = Fed::default();
    for key in ids {
        let parsed = ItemKey::parse(key).ok();
        let record = parsed.and_then(|key| store.backend().load_item(&key).ok().flatten());
        if let Some(record) = record {
            fed.push(record.key().to_string(), record.version);
        }
    }
    fed
}

/// The input that fixes a panel button's run to its one item: it says, in
/// words, what the run may change, and only that item is fed and in scope.
pub(crate) const SCOPE: &str = "scope";

impl Service {
    /// Write `desk` for its run and declare the context tools on `graph`
    /// for a run with `access`.
    pub(crate) fn open_desk(
        &self,
        desk: &RunDesk,
        graph: &mut Value,
        access: Access,
    ) -> Result<(), String> {
        let root = &self.project.root;
        let staged = StagedRun::new(root, &desk.run);
        staged.write_desk(desk).map_err(|error| error.to_string())?;
        let site = ContextSite {
            project: root.clone(),
            run: desk.run.clone(),
        };
        let program = crate::context_mcp::own_program();
        with_context_tools(graph, &program, &site, access);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
