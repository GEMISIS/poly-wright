//! Named selections: panel-scoped view state that bindings read as
//! `$name`.
//!
//! After every resolve the panel reconciles each declared item selection
//! against the items that feed it (the collection a `ctl.select` or
//! `ctl.navigate` with `into:` is attached to), by key, the way the old
//! selection builtin kept the open record:
//!
//! - a selected key still there stays selected, wherever it moved;
//! - one that is gone follows its tombstone to the survivor when the host
//!   knows one, else drops out of the selection;
//! - an empty selection declared `default: first` takes the first item
//!   there is; `none` and `last_used` stay empty (`last_used` is what the
//!   saved view state restored).
//!
//! It is all local: never a mutation, never logged, never broadcast.

use std::collections::BTreeMap;

use panel_spec::slice::{SelectionValue, ViewState};
use panel_spec::spec::{Cardinality, SelectionDecl, SelectionDefault};

/// The keys of the items that feed each item selection, by selection
/// name; `None` for one whose feed is not known yet (pending, or nothing
/// feeds it), which leaves that selection alone.
pub type Pools = BTreeMap<String, Option<Vec<String>>>;

/// Reconcile every declared item selection in `state` against `pools`.
/// Returns the names whose selection changed.
pub fn reconcile(
    decls: &BTreeMap<String, SelectionDecl>,
    state: &mut ViewState,
    pools: &Pools,
    tombstone: &dyn Fn(&str) -> Option<String>,
) -> Vec<String> {
    let mut changed = Vec::new();
    for (name, decl) in decls.iter().filter(|(_, decl)| !decl.is_region()) {
        let Some(Some(pool)) = pools.get(name) else {
            continue;
        };
        let before: Vec<String> = state.selected(name).to_vec();
        let mut keys: Vec<String> = Vec::new();
        for key in &before {
            let kept = if pool.contains(key) {
                Some(key.clone())
            } else {
                tombstone(key).filter(|survivor| pool.contains(survivor))
            };
            if let Some(key) = kept.filter(|key| !keys.contains(key)) {
                keys.push(key);
            }
        }
        if decl.cardinality == Cardinality::One {
            keys.truncate(1);
        }
        if keys.is_empty()
            && decl.default == SelectionDefault::First
            && let Some(first) = pool.first()
        {
            keys.push(first.clone());
        }
        if keys != before {
            if keys.is_empty() {
                state.selections.remove(name);
            } else {
                state
                    .selections
                    .insert(name.clone(), SelectionValue::Items { items: keys });
            }
            changed.push(name.clone());
        }
    }
    changed
}

#[cfg(test)]
mod tests;
