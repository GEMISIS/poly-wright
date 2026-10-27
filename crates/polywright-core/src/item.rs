//! Items: instances of [kinds](crate::kind), kept by `polywright-context`
//! and re-exported here at their old path.
//!
//! What PolyWright already keeps (panels, agents, tasks, decisions,
//! conversations) reads as items of the core kinds through [`projected`],
//! without changing how any of it is stored. The file watcher's renames
//! reach items through [`follow`] and [`follow_in`], which take its
//! [`FileChange`]s.

use pipeui_core::host::{ChangeKind, FileChange};
pub use polywright_context::item::*;

use crate::store::{ItemStore, StoreError};

pub mod projected;

/// The moves among the watcher's `changes`, in order.
fn moves(changes: &[FileChange]) -> Vec<Move> {
    changes
        .iter()
        .filter_map(|change| match &change.kind {
            ChangeKind::Renamed { from } => Some(Move {
                from: from.clone(),
                to: change.path.clone(),
            }),
            _ => None,
        })
        .collect()
}

/// Apply the watcher's `changes` to `items`, in order: a part whose file
/// was renamed, or whose folder was, now names where it went. A deleted
/// file changes nothing in a record; its part is orphaned until the file
/// comes back. The items that changed, each once, in the order they did.
pub fn follow(items: &mut [ItemRecord], changes: &[FileChange]) -> Vec<ItemKey> {
    polywright_context::item::follow(items, &moves(changes))
}

/// [`follow`] the watcher's `changes` in the records `store` keeps, and
/// save the ones that changed. Which items changed.
pub fn follow_in(
    store: &dyn ItemStore,
    changes: &[FileChange],
) -> Result<Vec<ItemKey>, StoreError> {
    polywright_context::item::follow_in(store, &moves(changes))
}

#[cfg(test)]
mod tests;
