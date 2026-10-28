//! A placement the version guard held: an agent's proposal made against
//! an item that changed while its run went on, kept for the conflict
//! resolver with everything it needs to judge it.

use serde::{Deserialize, Serialize};

use crate::item::ItemRecord;
use crate::store::Envelope;

/// One held placement: the item, the version the run was fed, what the
/// agent proposed (its envelope as staged, guard and all), and the item as
/// it is now (`None` when it is gone).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeldPlacement {
    /// The item, `kind/id`.
    pub key: String,
    /// The version the run was fed.
    pub fed_version: u64,
    /// The proposal, as it was staged.
    pub proposal: Envelope,
    /// The item now.
    pub current: Option<ItemRecord>,
}
