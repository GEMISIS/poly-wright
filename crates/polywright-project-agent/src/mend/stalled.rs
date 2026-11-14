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

use polywright_core::capability::limits::{Landed, landed_at};
use polywright_core::item::ItemRecord;
use polywright_core::kind::PartSlot;
use polywright_core::task::TaskRecord;

use super::{Failure, MAX_REPAIRS, Repair, RepairDiff};
use crate::limits::asked_length;
use crate::pass_over::{said_seconds, started_on};
use crate::service::Service;

/// Why repairing stopped when a repair changed nothing.
pub(crate) const STALLED: &str = "the last repair came back with the same shortfall as the \
    attempt before it, on the same model, so it changed nothing and another was not sent";

/// What the report adds when `model` had landed `take` at the length its
/// last repair missed: it made this length before and missed this time.
pub(crate) fn made_before(model: &str, take: &Landed) -> String {
    format!(
        "{model} made this length before ({} s when asked for {} s) and missed it this time",
        said_seconds(take.made),
        said_seconds(take.asked)
    )
}

/// Whether `failure` missed its part's length: one of its problems is a
/// measured length off one way or the other ([`RepairDiff::off`], which
/// only a sound's or clip's length check sets).
pub(crate) fn missed_length(failure: &Failure) -> bool {
    failure.diffs.iter().any(|diff| diff.off.is_some())
}

/// Why repairing `repair`'s part stopped when a repair changed nothing:
/// [`STALLED`], and when its last failure missed the part's length
/// ([`missed_length`]) and the model it ran on had landed a take at that
/// length (`landed`, the model and the take), that it made this length
/// before and missed it this time ([`made_before`]).
pub(crate) fn stalled_reason(repair: &Repair, landed: Option<(String, Landed)>) -> String {
    let missed = repair.failures.last().is_some_and(missed_length);
    match landed.filter(|_| missed) {
        Some((model, take)) => format!("{STALLED}; {}", made_before(&model, &take)),
        None => STALLED.to_owned(),
    }
}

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

/// Whether `models`, the attempt's and then the last's, are the same; one
/// not known counts as the same.
fn same_model(models: (Option<String>, Option<String>)) -> bool {
    match models {
        (Some(before), Some(last)) => before == last,
        _ => true,
    }
}

/// Whether `repair`'s last failure, a repair's, came back with the same
/// shortfall as the attempt that repair followed ([`could_stall`]), made on
/// the same model ([`same_model`]): `models` are that attempt's, then the
/// last's.
pub(crate) fn stalled(repair: &Repair, models: (Option<String>, Option<String>)) -> bool {
    could_stall(repair).is_some() && same_model(models)
}

impl Service {
    /// The bare name of the model the task `record` made `repair`'s part
    /// on, by the best evidence there is: the one its stage that writes a
    /// type the part takes ([`Service::making_stage`]) certainly ran on
    /// ([`Service::ran_on`]); when that is not certain, the one it was
    /// started on, else the first its stage lists, which is what this
    /// compared before the run's record was read. That fallback is for this
    /// comparison alone: ending a loop is a judgment, not a record against
    /// a model, and nothing recorded against one may use it. `None` for a
    /// part no stage makes, which [`stalled`] counts as the same model.
    fn part_made_on(&self, record: &TaskRecord, repair: &Repair) -> Option<String> {
        let kinds = self.kinds().ok();
        let kind = repair.item.kind.as_str();
        let slot = kinds
            .as_ref()
            .and_then(|(catalog, _)| catalog.slot(kind, &repair.slot));
        let stage = slot
            .into_iter()
            .flat_map(|slot| &slot.accepts)
            .find_map(|mime| self.making_stage(record, mime))?;
        self.ran_on(record, &stage)
            .or_else(|| started_on(record, &stage))
            .or_else(|| self.listed(record, &stage).into_iter().next())
    }

    /// Why repairing `repair`'s part stops before another repair is sent,
    /// now that `record`'s landing found its last failure: the repair
    /// changed nothing ([`stalled`]). `None` to carry on. The models are
    /// read only when the rest says it could have changed nothing.
    ///
    /// When the last failure missed the part's length and the model the
    /// last repair certainly ran on had landed a take at that length
    /// ([`Landed`]), the reason says so ([`stalled_reason`]).
    pub(crate) fn stalled(&self, record: &TaskRecord, repair: &Repair) -> Option<String> {
        let before = could_stall(repair)?;
        let earlier = self.task_record(&before.task);
        let before = earlier.and_then(|earlier| self.part_made_on(&earlier, repair));
        let models = (before, self.part_made_on(record, repair));
        if !stalled(repair, models) {
            return None;
        }
        Some(stalled_reason(repair, self.landed_before(record, repair)))
    }

    /// The model the task `record` certainly made `repair`'s part on
    /// ([`Service::made_on`]), with the take it landed before at the
    /// length the part asks, when it did.
    fn landed_before(&self, record: &TaskRecord, repair: &Repair) -> Option<(String, Landed)> {
        let kinds = self.kinds().ok();
        let catalog = kinds.as_ref().map(|(catalog, _)| catalog);
        let slot =
            catalog.and_then(|catalog| catalog.slot(repair.item.kind.as_str(), &repair.slot));
        let made_on =
            |slot: &PartSlot| (slot.accepts.iter()).find_map(|mime| self.made_on(record, mime));
        let model = slot.and_then(made_on);
        // An item not saved yet asks its kind's own length.
        let item = self.item(&repair.item).ok().flatten();
        let item = item
            .unwrap_or_else(|| ItemRecord::new(repair.item.kind.clone(), repair.item.id.clone()));
        let asked = catalog.and_then(|catalog| asked_length(catalog, &item, &repair.slot));
        let asked = asked.map(|(_, asked)| asked);
        let limits = self.user_settings().limits;
        let take = (model.as_deref().zip(asked))
            .and_then(|(model, asked)| landed_at(&limits, model, asked).cloned());
        model.zip(take)
    }
}

#[cfg(test)]
mod tests;
