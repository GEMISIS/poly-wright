//! Ending a repair loop that is not getting anywhere.
//!
//! A repair that comes back with the same shortfall as the attempt before
//! it, on the same model, changed nothing, and a further repair would be
//! paid for to the same end (live run 10: a music model answered a 45 s
//! ask with 55 to 63 s on every take). So the loop ends there with the
//! report ([`STALLED`]) rather than at the cap. A repair that fixed part of
//! it, or failed differently, carries on.
//!
//! "The same shortfall" is the one comparison the report's pattern reads
//! too ([`same_shortfall`]): the same checks, each with the same expected
//! and found; for a measured value (a sound's length), off the same way,
//! whatever each measured.
//!
//! A model that misses a length it landed before keeps being tried
//! ([`polywright_core::capability::limits::reach`]), so this is where such
//! variance is bounded; the report then says the model made this length
//! before and missed it this time ([`made_before`]).

use super::{Failure, MAX_REPAIRS, Repair, RepairDiff};
use crate::service::Service;

/// Why repairing stopped when a repair changed nothing.
pub(crate) const STALLED: &str = "the last repair came back with the same shortfall as the \
    attempt before it, on the same model, so it changed nothing and another was not sent";

/// Whether `a` and `b` tell the same problem: the same check, expecting
/// the same, and having found the same, or, for what was measured, off the
/// same way. The file's name and the hint don't make it different.
pub(crate) fn same_diff(a: &RepairDiff, b: &RepairDiff) -> bool {
    let found = match (a.off, b.off) {
        (Some(a), Some(b)) => a == b,
        (None, None) => a.found == b.found,
        _ => false,
    };
    a.check == b.check && a.expected == b.expected && found
}

/// Whether failures `a` and `b` came back with the same shortfall: the
/// same problems, in the same order ([`same_diff`]).
pub(crate) fn same_shortfall(a: &Failure, b: &Failure) -> bool {
    a.diffs.len() == b.diffs.len() && a.diffs.iter().zip(&b.diffs).all(|(a, b)| same_diff(a, b))
}

/// `repair`'s last failure, when it is a repair's, with the attempt that
/// repair followed: the repair sent before it, else the first ask. A
/// failure that landed while another repair was out ([`Failure::late`])
/// was followed by none, so it is passed over.
fn last_two(repair: &Repair) -> Option<(&Failure, &Failure)> {
    let (last, earlier) = repair.failures.split_last()?;
    let before = earlier.iter().rev().find(|failure| !failure.late);
    before
        .filter(|_| repair.sent(&last.task))
        .map(|before| (before, last))
}

/// The attempt `repair`'s last failure followed ([`last_two`]), when that
/// failure could be one that changed nothing: a repair's, under the cap
/// (which says why it stopped itself), with the same shortfall. What it is
/// worth reading the models for.
fn could_stall(repair: &Repair) -> Option<&Failure> {
    let (before, last) = last_two(repair)?;
    let capped = repair.repairs.len() as u32 >= MAX_REPAIRS;
    (!capped && same_shortfall(before, last)).then_some(before)
}

impl Service {
    /// Why repairing `repair`'s part stops before another repair is sent:
    /// its last repair came back with the same shortfall as the attempt
    /// before it ([`could_stall`]), so it changed nothing ([`STALLED`]).
    /// `None` to carry on.
    pub(crate) fn stalled(&self, repair: &Repair) -> Option<String> {
        could_stall(repair).map(|_| STALLED.to_owned())
    }
}

#[cfg(test)]
mod tests;
