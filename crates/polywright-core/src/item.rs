//! Items: instances of [kinds](crate::kind), kept by `polywright-context`
//! and re-exported here at their old path.
//!
//! What PolyWright already keeps (panels, agents, tasks, decisions,
//! conversations) reads as items of the core kinds through [`projected`],
//! without changing how any of it is stored. Renames reach items through
//! `polywright-context`'s file watch ([`follow`], [`follow_in`]).

pub use polywright_context::item::*;

pub mod files;
pub mod projected;
