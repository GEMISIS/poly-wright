//! Data parts: the JSON an item keeps as one of its parts, such as a
//! level's tile map or its values file, holds to its part's contract
//! ([`panel_spec::contract`]), and nothing else.
//!
//! A JSON part is checked by its contract and the item's spec, never by
//! guesses at its members ([`files::check_json`]): a `tile_map@1` is read as the
//! one shape the contract says, its size the spec's and its cells tiles of
//! the tile set it links to (that set's own spec); a `values@1` holds only
//! the item's fields, each as its schema takes it. A problem is a
//! [`ContractError`] (where, what was expected, what was there, how to fix
//! it), said after the part: `level/pond-hop's tilemap at /grid/3/7:
//! expected null or one of the tile set's tiles ...`.
//!
//! The check runs where a data part is made: save_item
//! ([`crate::item_tools`]) refuses such a text part, with each problem;
//! and where a part is repaired ([`findings_of`]).

use std::collections::BTreeMap;
use std::path::Path;

use panel_spec::contract::ContractError;
use panel_spec::slice::{PartStatus, SliceItem};
use polywright_context::measure::kept::Kept;
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::KindCatalog;
use polywright_core::kind::contracts::files;
use polywright_core::kind::contracts::findings::{self, Files};
use serde_json::Value;

use crate::service::Service;

/// [`problems_of`], with each problem as the check found it: each slot of
/// `record` (those of `only`, or every slot) whose files break their
/// contract, with its errors, in the order the parts are held (a set of
/// pictures short of a piece after them, once per slot). What the repair
/// of a part is told, exactly. It is the very pass a part's status reads
/// ([`findings::findings`]), so the two say the same of the same part;
/// each file is read and measured anew, as `root` may be a run's copy.
pub(crate) fn findings_of(
    root: &Path,
    catalog: &KindCatalog,
    record: &ItemRecord,
    only: Option<&str>,
    load: files::Lookup<'_>,
) -> Vec<(String, Vec<ContractError>)> {
    let kept = Kept::default();
    let hashed = BTreeMap::new();
    let files = Files {
        root,
        kept: &kept,
        hashed: &hashed,
    };
    let only = |slot: &str| only.is_none_or(|only| only == slot);
    let found = findings::findings(catalog, record, &only, load, &files);
    found
        .into_iter()
        .map(|finding| (finding.slot, finding.errors))
        .collect()
}

/// What an agent is told of `item`'s parts that read out of date because
/// their files no longer meet what the item asks of them now
/// ([`panel_spec::slice::SliceSpec::unmet`], worked out where a panel's
/// status is): a phrase each, `its music is out of date: at the whole:
/// expected ..., found ...; at ...`.
pub(crate) fn out_of_date(item: &SliceItem) -> Vec<String> {
    let stale = |slot: &str| {
        item.parts
            .iter()
            .any(|part| part.slot == slot && part.status == PartStatus::Stale)
    };
    item.specs
        .iter()
        .filter(|(slot, spec)| !spec.unmet.is_empty() && stale(slot))
        .map(|(slot, spec)| {
            let why: Vec<String> = spec.unmet.iter().map(ToString::to_string).collect();
            format!("its {slot} is out of date: {}", why.join("; "))
        })
        .collect()
}

/// `errors` said after the part `named` (`level/a's tilemap`), a line each.
pub(crate) fn said(named: &str, errors: &[ContractError]) -> String {
    errors
        .iter()
        .map(|error| format!("{named} {error}"))
        .collect::<Vec<_>>()
        .join("\n")
}

impl Service {
    /// The item of `key`, as the store has it.
    fn lookup(&self, key: &ItemKey) -> Option<ItemRecord> {
        self.store.load_item(key).ok().flatten()
    }

    /// `bytes` as `record`'s part `slot`, checked by its contract and its
    /// spec ([`files::check_part`]); `None` when that is no JSON part.
    pub(crate) fn check_part(
        &self,
        catalog: &KindCatalog,
        record: &ItemRecord,
        slot: &str,
        bytes: &[u8],
    ) -> Option<Result<String, Vec<ContractError>>> {
        files::check_part(catalog, record, slot, bytes, &|key| self.lookup(key))
    }

    /// What whoever writes `record`'s part `slot` is told of it, as one
    /// JSON object ([`files::part_context`]); `None` when the part names no
    /// contract or its spec isn't complete.
    pub(crate) fn part_context(&self, record: &ItemRecord, slot: &str) -> Option<Value> {
        let (catalog, _) = self.kinds().ok()?;
        files::part_context(&catalog, record, slot, &|key| self.lookup(key))?.ok()
    }
}

#[cfg(test)]
mod tests;
