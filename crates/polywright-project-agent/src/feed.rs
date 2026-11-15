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
use std::fmt::Write as _;
use std::path::Path;

use panel_spec::slice::Region;
use polywright_backend::tools::DispatchArgs;
use polywright_context::item::ItemKey;
use polywright_context::registry::FindQuery;
use polywright_context::stage::{Placement, RunDesk, StagedRun};
use polywright_context::{RunScope, Store};
use polywright_core::TaskId;
use polywright_core::specialist::ProjectSpecialist;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::context_mcp::{Access, ContextSite, with_context_tools};
use crate::service::Service;

/// The most items one run is fed.
pub(crate) const MAX_FED: usize = 32;

/// The most items of one consumed kind a run is fed by default.
pub(crate) const PER_KIND: usize = 8;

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

/// The spec a dispatch of `specialist` on `args` is fed by default: what it
/// names, what its task mentions, and the items of the kinds it consumes.
pub(crate) fn default_spec(specialist: &ProjectSpecialist, args: &DispatchArgs) -> ContextSpec {
    let mut ids: Vec<String> = args.items.clone();
    ids.extend(args.target.clone());
    ids.extend(
        crate::selector::mentions(&args.task)
            .into_iter()
            .map(|key| key.to_string()),
    );
    let mut items: Vec<ItemsQuery> = Vec::new();
    for consumed in &specialist.consumes {
        let kind = consumed.kind.to_string();
        if !items.iter().any(|query| query.kind == kind) {
            items.push(ItemsQuery {
                kind,
                limit: Some(PER_KIND),
                ..ItemsQuery::default()
            });
        }
    }
    ContextSpec {
        ids,
        items,
        ..ContextSpec::default()
    }
}

/// What a run of `specialist` fed `fed` may change: create the kinds it
/// produces (and the kinds it registers among them), change the items it
/// was fed.
pub(crate) fn run_scope(specialist: &ProjectSpecialist, fed: &Fed) -> RunScope {
    RunScope {
        create_kinds: specialist
            .produces
            .iter()
            .map(|kind| kind.kind.to_string())
            .collect(),
        mutate_items: fed.items.iter().map(|(key, _)| key.clone()).collect(),
        mutate_kinds: Default::default(),
    }
}

/// The input that fixes a panel button's run to its one item: it says, in
/// words, what the run may change, and only that item is fed and in scope.
pub(crate) const SCOPE: &str = "scope";

/// The one item `args` is fixed to, when `context` has the [`SCOPE`] input
/// and `args` names exactly one item.
pub(crate) fn fixed_item<'a>(
    args: &'a DispatchArgs,
    context: &[(String, String)],
) -> Option<&'a str> {
    let [item] = args.items.as_slice() else {
        return None;
    };
    context
        .iter()
        .any(|(name, _)| name == SCOPE)
        .then_some(item.as_str())
}

/// The items `fed` holds beyond those `named`, in words, for the run's
/// items context; `None` when there are none.
pub(crate) fn fed_text(fed: &Fed, named: &[String]) -> Option<String> {
    let rest: Vec<String> = fed
        .items
        .iter()
        .filter(|(key, _)| !named.contains(key))
        .map(|(key, version)| format!("{key} (version {version})"))
        .collect();
    if rest.is_empty() {
        return None;
    }
    let mut text = String::new();
    let _ = write!(
        text,
        "Also in your context, to read with read_item when the work needs them: {}.",
        rest.join(", ")
    );
    Some(text)
}

impl Service {
    /// Give `task`, a run of `specialist` on `args` working in `copy`, its
    /// context: feed it, write its desk, and declare the context tools on
    /// `graph`. A `selection` input (a region and its halo) on a single
    /// item makes it a slice run ([`crate::slice_dispatch`]). The items it
    /// is fed beyond those handed go in its `items` context, and a sound's
    /// or clip's length goes to the stage that makes it, from its target's
    /// spec ([`Service::send_length`]). Nothing fails the task: a desk that
    /// can't be written is logged, and the run works without the tools.
    pub(crate) fn give_context(
        &self,
        task: &TaskId,
        (specialist, args): (&ProjectSpecialist, &DispatchArgs),
        copy: &Path,
        context: &mut Vec<(String, String)>,
        graph: &mut Value,
    ) {
        // Only an agent that works on items works through the store.
        if specialist.consumes.is_empty() && specialist.produces.is_empty() {
            return;
        }
        self.send_length(args, graph);
        let store = self.model();
        // A button with a fixed context feeds its one item, and it may
        // change only that.
        let fixed = fixed_item(args, context);
        let spec = match fixed {
            Some(item) => ContextSpec {
                ids: vec![item.to_owned()],
                ..ContextSpec::default()
            },
            None => default_spec(specialist, args),
        };
        let fed = feed(store, &spec);
        let slice = self.slice_of(store, args, context);
        let (scope, access) = match (&slice, specialist.read_only) {
            (_, false) if fixed.is_some() && slice.is_none() => {
                let only = RunScope {
                    mutate_items: fed.items.iter().map(|(key, _)| key.clone()).collect(),
                    ..RunScope::default()
                };
                (only, Access::Propose)
            }
            (Some(slice), _) => {
                let only = RunScope {
                    mutate_items: [slice.item.clone()].into(),
                    ..RunScope::default()
                };
                (only, Access::Slice)
            }
            (None, true) => (RunScope::default(), Access::Read),
            (None, false) => (run_scope(specialist, &fed), Access::Propose),
        };
        // What it was handed to copy from is read, never changed, unless
        // the task names it as what it works on too.
        let mut scope = scope;
        let worked = |key: &String| args.items.contains(key) || args.target.as_ref() == Some(key);
        scope
            .mutate_items
            .retain(|key| !args.copy.contains(key) || worked(key));
        let placement = match args.items.is_empty() && args.target.is_none() {
            true => Placement::Review,
            false => Placement::Direct,
        };
        let desk = RunDesk {
            run: task.0.clone(),
            agent: specialist.id.clone(),
            scope,
            fed: fed.versions(),
            placement,
            workspace: Some(copy.to_path_buf()),
            slice,
            ..RunDesk::default()
        };
        if let Err(error) = self.open_desk(&desk, graph, access) {
            return tracing::warn!(%error, task = %task.0, "a run's context desk could not be written");
        }
        let Some(text) = fed_text(&fed, &args.items) else {
            return;
        };
        match context
            .iter_mut()
            .find(|(name, _)| name == crate::items::ITEMS)
        {
            Some((_, items)) => {
                items.push_str("\n\n");
                items.push_str(&text);
            }
            None => context.push((crate::items::ITEMS.to_string(), text)),
        }
    }

    /// Write `desk` for its run and declare the context tools on `graph`
    /// for a run with `access`. What the panel designer's runs use too,
    /// with their panels on the desk.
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

    /// The slice `context`'s `selection` input names on `args`'s one item,
    /// when it names a region of a part the item has.
    fn slice_of(
        &self,
        store: &Store,
        args: &DispatchArgs,
        context: &[(String, String)],
    ) -> Option<polywright_context::stage::SliceScope> {
        let [item] = args.items.as_slice() else {
            return None;
        };
        let (_, input) = context
            .iter()
            .find(|(name, _)| name == crate::panel_host::SELECTION)?;
        let input: Value = serde_json::from_str(input).ok()?;
        let region: Region = serde_json::from_value(input["region"].clone()).ok()?;
        let record = ItemKey::parse(item)
            .ok()
            .and_then(|key| store.backend().load_item(&key).ok().flatten())?;
        store.catalog().ok().and_then(|catalog| {
            crate::slice_dispatch::slice_scope(&record, &catalog, &region, input["halo"].as_f64())
        })
    }
}

#[cfg(test)]
mod tests;
