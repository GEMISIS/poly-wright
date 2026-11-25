//! Feeding a run: what of the model it is given, at which versions, and
//! what it may change.
//!
//! A [`ContextSpec`] says what a run is fed, in the binding queries' terms:
//! items by key (`ids`), the items of a kind that match a filter
//! (`items(kind, filter)`), what an item links to (`linked(item, ref)`), and
//! registry searches. [`feed`] resolves it against the store now, and the
//! versions it finds are pinned: what the run proposes about an item is
//! held if the item changes before it is placed.
//!
//! A dispatch's spec defaults from what it names and what its agent takes
//! in ([`default_spec`]): the items it was handed and its target, the items
//! its task mentions by key ([`crate::selector::mentions`]), and the items
//! of each kind the agent's blueprint consumes. The named items' files go
//! to the task as before, into the graph's item regions
//! ([`crate::items`]); the rest are listed there, to read through the
//! run's context tools. Its scope defaults from the blueprint too
//! ([`run_scope`]): it may create the kinds it produces and change the
//! items it was fed. The desk ([`RunDesk`]) holds all of it, beside where
//! its proposals go: where it says when the dispatch named items or a
//! target, the user's inbox when it named none.

use std::collections::BTreeMap;

use polywright_context::Store;
use polywright_context::item::ItemKey;
use polywright_context::registry::FindQuery;
use polywright_context::stage::{RunDesk, StagedRun};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::context_mcp::{Access, ContextSite, with_context_tools};
use crate::service::Service;

/// The most items one run is fed.
pub(crate) const MAX_FED: usize = 32;

/// `items(kind, filter)`: the items of a kind whose fields match.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct ItemsQuery {
    /// The kind.
    pub(crate) kind: String,
    /// Field values they must have.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub(crate) filter: Map<String, Value>,
    /// At most this many.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) limit: Option<usize>,
}

/// `linked(item, ref)`: what an item links to, through one ref or all.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct LinkedQuery {
    /// The item.
    pub(crate) item: String,
    /// The ref; every one when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) link: Option<String>,
}

/// What a run is fed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct ContextSpec {
    /// Items by key.
    #[serde(default)]
    pub(crate) ids: Vec<String>,
    /// Items of a kind.
    #[serde(default)]
    pub(crate) items: Vec<ItemsQuery>,
    /// Items linked from one.
    #[serde(default)]
    pub(crate) linked: Vec<LinkedQuery>,
    /// Registry searches.
    #[serde(default)]
    pub(crate) search: Vec<FindQuery>,
}

/// What a spec fed: the items, in order, at their versions now.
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

/// `spec` resolved in `store` now: the items it names that exist, at most
/// [`MAX_FED`] of them. What can't be read feeds nothing.
pub(crate) fn feed(store: &Store, spec: &ContextSpec) -> Fed {
    let mut fed = Fed::default();
    let load = |key: &str| {
        ItemKey::parse(key)
            .ok()
            .and_then(|key| store.backend().load_item(&key).ok().flatten())
    };
    for key in &spec.ids {
        if let Some(record) = load(key) {
            fed.push(record.key().to_string(), record.version);
        }
    }
    for query in &spec.items {
        let find = FindQuery {
            kind: Some(query.kind.clone()),
            identity: (!query.filter.is_empty()).then(|| query.filter.clone()),
            limit: query.limit,
            ..FindQuery::default()
        };
        for found in store.find_items(&find).unwrap_or_default() {
            fed.push(found.key, found.version);
        }
    }
    for query in &spec.linked {
        let Some(record) = load(&query.item) else {
            continue;
        };
        let links = record
            .refs
            .iter()
            .filter(|link| query.link.as_ref().is_none_or(|name| *name == link.name));
        for link in links {
            if let Some(to) = load(&link.key().to_string()) {
                fed.push(to.key().to_string(), to.version);
            }
        }
    }
    for query in &spec.search {
        for found in store.find_items(query).unwrap_or_default() {
            fed.push(found.key, found.version);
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
