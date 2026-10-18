//! The decision ledger, newest first.

use std::cmp::Reverse;

use polywright_core::DecisionId;
use polywright_core::decision::{DecisionRecord, DecisionStatus};

/// What the shell knows about the ledger.
#[derive(Debug, Default)]
pub(crate) struct Ledger {
    /// The current state of each decision, newest first.
    pub(crate) records: Vec<DecisionRecord>,
    /// Whether the ledger was asked for and has not arrived.
    pub(crate) loading: bool,
}

impl Ledger {
    /// The whole ledger arrived. Of several records with one id, the last
    /// wins.
    pub(crate) fn loaded(&mut self, records: Vec<DecisionRecord>) {
        self.records.clear();
        for record in records {
            self.upsert(record);
        }
        self.loading = false;
        self.sort();
    }

    /// A decision was recorded or changed.
    pub(crate) fn recorded(&mut self, record: DecisionRecord) {
        self.upsert(record);
        self.sort();
    }

    /// Whether the decision `id` has been replaced by a later one.
    pub(crate) fn is_superseded(&self, id: &DecisionId) -> bool {
        self.records
            .iter()
            .any(|record| &record.id == id && record.status == DecisionStatus::Superseded)
    }

    fn upsert(&mut self, record: DecisionRecord) {
        match self.records.iter_mut().find(|old| old.id == record.id) {
            Some(old) => *old = record,
            None => self.records.push(record),
        }
    }

    /// Newest first; records made at the same moment keep their order.
    fn sort(&mut self) {
        self.records.sort_by_key(|record| Reverse(record.at));
    }
}

#[cfg(test)]
mod tests;
