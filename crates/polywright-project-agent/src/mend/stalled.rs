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

use polywright_core::task::TaskRecord;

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

/// Whether `repair`'s last failure, a repair's, came back with the same
/// shortfall as the attempt that repair followed ([`last_two`]), made on the
/// same model: `models` are that attempt's, then the last's, and one not
/// known counts as the same. Never at the cap, which says why it stopped
/// itself.
pub(crate) fn stalled(repair: &Repair, models: (Option<String>, Option<String>)) -> bool {
    let Some((before, last)) = last_two(repair) else {
        return false;
    };
    let same_model = match models {
        (Some(before), Some(last)) => before == last,
        _ => true,
    };
    let capped = repair.repairs.len() as u32 >= MAX_REPAIRS;
    !capped && same_model && same_shortfall(before, last)
}

impl Service {
    /// The bare name of the model the task `record` made `repair`'s part
    /// on, as [`Service::made_on`] says for a type the part takes.
    fn part_made_on(&self, record: &TaskRecord, repair: &Repair) -> Option<String> {
        let kinds = self.kinds().ok();
        let kind = repair.item.kind.as_str();
        let slot = kinds
            .as_ref()
            .and_then(|(catalog, _)| catalog.slot(kind, &repair.slot));
        slot.into_iter()
            .flat_map(|slot| &slot.accepts)
            .find_map(|mime| self.made_on(record, mime))
    }

    /// Why repairing `repair`'s part stops before another repair is sent,
    /// now that `record`'s landing found its last failure: the repair
    /// changed nothing ([`stalled`]). `None` to carry on.
    pub(crate) fn stalled(&self, record: &TaskRecord, repair: &Repair) -> Option<String> {
        let (before, _) = last_two(repair)?;
        let earlier = self.task_record(&before.task);
        let before = earlier.and_then(|earlier| self.part_made_on(&earlier, repair));
        let models = (before, self.part_made_on(record, repair));
        stalled(repair, models).then(|| STALLED.to_owned())
    }
}

#[cfg(test)]
mod tests;
