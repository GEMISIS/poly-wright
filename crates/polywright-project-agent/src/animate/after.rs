//! What follows a change of an animated part that lands breaking its
//! contract. A repair of a remake asks for the whole part again when no
//! state is short of frames; after a change that would be a new picture in
//! place of the one the user asked to keep, so it is never asked. The
//! frames a short state lacks may still be drawn ([`AnimationAsk::missing`]);
//! otherwise no repair starts, and whoever asked is told why and decides.

use polywright_core::TaskId;
use polywright_core::item::ItemKey;
use polywright_core::kind::AnimationSpec;
use polywright_core::kind::animation::files::Index;
use polywright_core::task::TaskRecord;

use crate::mend::Repair;
use crate::service::Service;

/// What landing says of a part that breaks its contract, its agent sent
/// to repair it.
const REPAIRING: &str = " It doesn't hold to its contract yet, so its agent is repairing it.";

/// What landing says of a change that breaks its contract when no repair
/// will start.
const NOT_REPAIRING: &str = " It doesn't hold to its contract, and no repair was \
    started: one would make the whole part again from nothing.";

/// Whether `record`'s task was a change of what its part has.
fn was_change(record: &TaskRecord) -> bool {
    let landing = record.landing.as_ref();
    let plan = landing.and_then(|landing| landing.items.as_ref());
    let job = plan.and_then(|plan| plan.animation.as_ref());
    job.is_some_and(|job| job.change)
}

impl Service {
    /// Whether `item`'s `slot`, which `record`'s task landed, came from a
    /// change: that task's job, or the task whose repairs it continues,
    /// first on the part's repair ledger.
    pub(crate) fn came_from_change(&self, record: &TaskRecord, item: &ItemKey, slot: &str) -> bool {
        let first = |repair: Repair| repair.failures.first().map(|failure| failure.task.clone());
        let started: Option<TaskId> = self.repairs().get(item, slot).and_then(first);
        let earlier = started.filter(|task| *task != record.id);
        was_change(record)
            || earlier
                .and_then(|task| self.task_record(&task))
                .is_some_and(|task| was_change(&task))
    }

    /// What landing says of `item`'s `slot`, which `record`'s task landed
    /// breaking its contract, `spec` and `index` as it now stands: that its
    /// agent is repairing it, unless it came from a change no repair may
    /// follow ([`Service::repair_ask`]).
    pub(crate) fn repairing_words(
        &self,
        record: &TaskRecord,
        (item, slot): (&ItemKey, &str),
        (spec, index): (&AnimationSpec, Option<&Index>),
        redo: bool,
    ) -> &'static str {
        let short = Self::sprite_ask(spec, index, Vec::new()).missing;
        match short || redo || !self.came_from_change(record, item, slot) {
            true => REPAIRING,
            false => NOT_REPAIRING,
        }
    }
}

#[cfg(test)]
mod tests;
