//! PolyWright's model store: the project's context.
//!
//! A project's model is its [kinds](kind) (what things are) and its
//! [items](item) (the things), kept as YAML in `.polywright/kinds/` and
//! `.polywright/items/<kind>/`. Everything that changes them (people
//! through panels, agents through their proposals, placement, transforms,
//! the file watcher) does it with a typed [`Mutation`]
//! through one door, [`Store::apply`], which:
//!
//! 1. checks it: the kind's schema, the kind's edit policy, the run's
//!    scope, the version the writer last saw, and that links point at
//!    items that exist;
//! 2. applies it, bumping the item's version;
//! 3. appends it to the [mutation log](log) with its inverse, so it can be
//!    undone;
//! 4. announces it on the [change bus](bus), so open panels re-resolve
//!    the [bindings](query) it touched.
//!
//! The [registry] describes the model to agents, finds items, and keeps
//! duplicates out (or merges them).

pub mod backend;
pub mod bound;
pub mod bus;
pub mod clock;
pub mod files;
pub mod fresh;
pub mod held;
pub mod ids;
pub mod item;
pub mod join;
pub mod kind;
pub mod log;
pub mod measure;
pub mod query;
pub mod registry;
pub mod stage;
pub mod stale;
pub mod store;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
pub mod transforms;
pub mod walk;
pub mod working;

#[cfg(test)]
mod faulty_tests;
#[cfg(test)]
mod fixture_tests;

pub use backend::{FsItems, ItemStore, MemoryItems, StoreError, WriteToken};
pub use held::{HeldPlacement, Settled};
/// The change types every writer names, from `panel-spec`.
pub use panel_spec::slice::{Actor, Mutation, MutationKind, Origin};
pub use stale::StaleWorkingCopy;
pub use store::{Applied, Envelope, Refusal, RunScope, Store};

/// The directory at a project's root that holds PolyWright's state.
pub const MARKER_DIR: &str = ".polywright";
