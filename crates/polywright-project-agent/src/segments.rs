//! Parts longer than their model makes in one request, made in segments
//! and joined: how a part is held to a model's limit instead of refused.
//!
//! A music model makes 30 s a request; a level's track asks for 90 s. The
//! kind holds (up to [`MOST_SEGMENTS`] segments: the kind's own check), and
//! the agent that makes it is a hookup of a long block, which makes the
//! segments one after another and has PolyWright join them when its run
//! ends ([`crate::run`]). So:
//!
//! - **Over.** A part over one request says how far over it is
//!   ([`over_one_request`]).
//! - **Joined.** A dispatch by an agent that joins the part is not refused
//!   for its length ([`Service::joins_for`]).
//!
//! [`MOST_SEGMENTS`]: polywright_core::kind::contracts::MOST_SEGMENTS

use panel_spec::contract::ContractError;
use polywright_core::capability::limits::{Ceiling, ceiling_of, exceeds, over_limit};
use polywright_core::kind::{Contract, KindDef, PartSlot};
use serde_json::Value;

use crate::service::Service;

/// A part longer than one request makes: the length its kind's spec
/// asks, the most one request makes, and the finding.
pub(crate) type Over = (f64, f64, ContractError);

/// What is over about `slot` of `def`, a sound or clip by its `contract`,
/// when the length its kind's spec asks is more than `ceilings` say one
/// request of any model that could make it makes ([`over_limit`]); `None`
/// within it, or when it asks no length, or nothing is known to be short.
pub(crate) fn over_one_request(
    ceilings: &[Ceiling],
    (def, slot): (&KindDef, &PartSlot),
    contract: Contract,
) -> Option<Over> {
    let seconds = slot.spec.get("seconds").and_then(Value::as_f64)?;
    let limit = ceiling_of(ceilings, def, slot)?;
    exceeds(seconds, limit).then(|| (seconds, limit, over_limit(contract, seconds, limit)))
}

impl Service {
    /// Whether the project agent `agent` joins its part `slot` from
    /// segments: it is a hookup of a long block on that part
    /// ([`crate::run::sets::joins`]).
    pub(crate) fn joins_for(&self, agent: &str, slot: &str) -> bool {
        self.hooked(agent)
            .is_some_and(|hookup| crate::run::sets::joins(&hookup, slot))
    }
}
