//! Whether a record is still as an entry left it, when its version or
//! revision has moved on since: every later change to it was undone (or
//! left it the same), so undoing the entry loses nothing.
//!
//! What the entry left is the record the next entry to touch it found:
//! its prior, when that prior is the version the entry left. An undo
//! writes a prior back one version on, so after undoing every later
//! change the record holds what the entry left at a newer version.
//! Anything still in effect since (a newer change, a redo) reads as a
//! different record and holds the undo.

use super::Refusal;
use crate::item::ItemRecord;
use crate::log::{Entry, Log, MutationEntry, Prior};
use crate::working::WorkingCopy;

/// The log after one entry, read once when first needed.
pub(super) struct Since<'a> {
    /// The log.
    log: &'a Log,
    /// The entry.
    seq: u64,
    /// Its later changes, oldest first, once read.
    later: Option<Vec<MutationEntry>>,
}

impl<'a> Since<'a> {
    /// The log after the entry `seq`.
    pub fn new(log: &'a Log, seq: u64) -> Self {
        Self {
            log,
            seq,
            later: None,
        }
    }

    /// The first prior a later change kept that `pick` finds, as the
    /// record the entry left.
    fn next_prior<T>(&mut self, pick: impl Fn(&Prior) -> Option<T>) -> Result<Option<T>, Refusal> {
        if self.later.is_none() {
            let seq = self.seq;
            let later = self
                .log
                .entries()?
                .into_iter()
                .filter_map(|entry| match entry {
                    Entry::Mutation(entry) if entry.seq > seq => Some(*entry),
                    _ => None,
                });
            self.later = Some(later.collect());
        }
        let later = self.later.as_deref().unwrap_or_default();
        Ok(later.iter().flat_map(|e| &e.inverse).find_map(pick))
    }

    /// Whether the item `key`, `now`, holds what the entry left it at
    /// (version `after`; `None`: removed), whatever its version.
    pub fn item_as_left(
        &mut self,
        key: &str,
        after: Option<u64>,
        now: Option<&ItemRecord>,
    ) -> Result<bool, Refusal> {
        let left = self.next_prior(|prior| match prior {
            Prior::Item { key: own, record } if own == key => Some(record.clone()),
            _ => None,
        })?;
        let Some(left) = left else {
            return Ok(false);
        };
        let unversioned = |record: Option<&ItemRecord>| {
            record.map(|record| ItemRecord {
                version: 0,
                ..record.clone()
            })
        };
        Ok(left.as_ref().map(|record| record.version) == after
            && unversioned(left.as_deref()) == unversioned(now))
    }

    /// Whether `key`'s working copy of `slot`, `now`, holds what the
    /// entry left it at (revision `after`; `None`: removed), whatever its
    /// revision and stale flag (the watcher sets that, unlogged).
    pub fn copy_as_left(
        &mut self,
        key: &str,
        slot: &str,
        after: Option<u64>,
        now: Option<&WorkingCopy>,
    ) -> Result<bool, Refusal> {
        let left = self.next_prior(|prior| match prior {
            Prior::Working {
                key: own,
                slot: its,
                copy,
                ..
            } if own == key && its == slot => Some(copy.clone()),
            _ => None,
        })?;
        let Some(left) = left else {
            return Ok(false);
        };
        let bare = |copy: Option<&WorkingCopy>| {
            copy.map(|copy| WorkingCopy {
                rev: 0,
                stale: false,
                ..copy.clone()
            })
        };
        Ok(left.as_ref().map(|copy| copy.rev) == after && bare(left.as_deref()) == bare(now))
    }
}
