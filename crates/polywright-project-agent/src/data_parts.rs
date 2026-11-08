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
//! The check runs where a data part is made and where it is reviewed:
//!
//! - **save_item** ([`crate::item_tools`]): such a text part is refused,
//!   with each problem.
//! - **The gap review** ([`crate::gaps`]): a part that breaks its contract
//!   is a gap, every part of every contract in one pass, media measured
//!   ([`problems_of`], [`Service::layout_gaps`]).

use std::collections::BTreeSet;
use std::path::Path;

use panel_spec::contract::{Contract, ContractError, FileFacts};
use polywright_context::measure;
use polywright_core::item::{ItemKey, ItemRecord, PartRef};
use polywright_core::kind::KindCatalog;
use polywright_core::kind::animation::files as animation;
use polywright_core::kind::contracts::files;
use serde_json::Value;

use crate::service::Service;

/// The problems of `record`'s parts (those of `only`, or every slot) as
/// its files are at `root`: one pass over every part holding each to its
/// contract with the one check ([`files::check_file`]), so a picture of
/// the wrong size, a sheet that isn't its grid, a sound or clip of the
/// wrong length, a map naming a tile its set lacks, a values file with a
/// field its kind lacks, and an index missing a state or a frame are each
/// a line, said after the part. A sprite's pictures are placed by its
/// index: the sheet it names is held to the grid and gives the index its
/// size, and the key pose and frame files beside it are the index's to
/// place. A part whose file can't be read is not checked: the gap review
/// says when a part has no file.
pub(crate) fn problems_of(
    root: &Path,
    catalog: &KindCatalog,
    record: &ItemRecord,
    only: Option<&str>,
    load: files::Lookup<'_>,
) -> Vec<String> {
    let key = record.key();
    findings_of(root, catalog, record, only, load)
        .iter()
        .map(|(slot, errors)| said(&format!("{key}'s {slot}"), errors))
        .collect()
}

/// [`problems_of`], with each problem as the check found it: each slot of
/// `record` (those of `only`, or every slot) whose files break their
/// contract, with its errors, in the order the parts are held (a set of
/// pictures short of a piece after them, once per slot). What the repair
/// of a part is told, exactly.
pub(crate) fn findings_of(
    root: &Path,
    catalog: &KindCatalog,
    record: &ItemRecord,
    only: Option<&str>,
    load: files::Lookup<'_>,
) -> Vec<(String, Vec<ContractError>)> {
    let kind = record.kind.as_str();
    let mut found: Vec<(String, Vec<ContractError>)> = Vec::new();
    for part in &record.parts {
        if only.is_some_and(|slot| slot != part.slot) {
            continue;
        }
        let slot = &part.slot;
        let sprite = catalog
            .slot(kind, slot)
            .is_some_and(|slot| slot.holds(Contract::SpriteAnimation));
        let picture = part.blob.mime_type.kind() == "image";
        let named = sprite
            .then(|| animation::load_index(root, record, slot))
            .flatten()
            .and_then(|(_, index)| index.sheet);
        let is_sheet = |part: &PartRef| Some(part.path.file_name()) == named.as_deref();
        if sprite && picture && !is_sheet(part) {
            continue;
        }
        let Ok(bytes) = std::fs::read(root.join(part.path.as_str())) else {
            continue;
        };
        let sheet = (sprite && !picture)
            .then(|| {
                let sheet = record.parts.iter().find(|part| is_sheet(part))?;
                let bytes = std::fs::read(root.join(sheet.path.as_str())).ok()?;
                match measure::facts(&bytes, sheet.blob.mime_type.as_str()) {
                    Ok(FileFacts::Image { width, height, .. }) => Some((width, height)),
                    _ => None,
                }
            })
            .flatten();
        let mime = part.blob.mime_type.as_str();
        let checked = files::check_file(catalog, record, slot, (&bytes, mime), sheet, load);
        if let Some(Err(errors)) = checked {
            found.push((slot.clone(), errors));
        }
    }
    // A set of pictures is held to the pieces its spec names, once: a
    // missing or extra piece is a finding of the slot (a spec problem the
    // files said already is not said again).
    let slots: BTreeSet<&str> = record.parts.iter().map(|part| part.slot.as_str()).collect();
    for slot in slots
        .into_iter()
        .filter(|slot| only.is_none_or(|only| only == *slot))
    {
        if let Some(Err(errors)) = files::check_pieces(catalog, record, slot, &[]) {
            let finding = (slot.to_owned(), errors);
            if !found.contains(&finding) {
                found.push(finding);
            }
        }
    }
    found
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

    /// The problems of `record`'s parts, read from the project
    /// ([`problems_of`]): a line each, said after the part.
    pub(crate) fn part_problems(&self, catalog: &KindCatalog, record: &ItemRecord) -> Vec<String> {
        problems_of(&self.project.root, catalog, record, None, &|key| {
            self.lookup(key)
        })
    }

    /// The gaps in the project's parts, a line each: every part of an
    /// item of its own kinds that breaks its contract.
    pub(crate) fn layout_gaps(&self) -> Vec<String> {
        let Ok((catalog, _)) = self.kinds() else {
            return Vec::new();
        };
        let own = self.seen().kinds;
        let items = self.store.load_all_items().unwrap_or_default();
        items
            .into_iter()
            .filter(|item| item.tombstone.is_none() && own.contains(&item.kind.to_string()))
            .flat_map(|item| self.part_problems(&catalog, &item))
            .collect()
    }
}

#[cfg(test)]
mod tests;
