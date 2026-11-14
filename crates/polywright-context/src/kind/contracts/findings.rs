//! Whether an item's parts meet what the item asks of them now: each
//! part's file held to its contract with the item's values as they are
//! ([`files::check_measured`]), in the one pass the gap review, a repair
//! and a part's status share ([`findings`]), so each says the same of the
//! same part.
//!
//! A part's status reads it through [`unmet`]: a file made against values
//! its item has since changed (a length, a size, a list of states) is out
//! of date. Out of date is said of a file, for what that file is: each
//! [`Finding`] carries which file each of its problems is about, so a
//! piece of a set that is missing marks no file (the gap review tells it),
//! and one file that breaks its contract marks none of its siblings. A
//! file that couldn't be measured is not out of date for that: out of date
//! means measured and found not to meet the spec.
//!
//! What a file measured as is kept by its content ([`Kept`]): asked again
//! of files that did not change, nothing is decoded, and the facts are
//! only held to the spec again, which is cheap, so a changed field is
//! answered at once and changing it back reads as before.
//!
//! ```mermaid
//! flowchart LR
//!     F[file's sha256] --> K{kept?}
//!     K -- no --> M[measure once]
//!     K -- yes --> C
//!     M --> C[hold to the spec the item's values give now]
//!     C --> S[made, or out of date with why]
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use leviath_core::mime::sha256_hex;
use panel_spec::contract::{Contract, ContractError, FileFacts, image};

use super::files::{self, Lookup};
use crate::item::{ItemRecord, PartRef};
use crate::kind::KindCatalog;
use crate::kind::animation::files as animation;
use crate::measure::kept::{Kept, Measured};

/// Where a check reads a project's files from.
pub struct Files<'a> {
    /// The project's root.
    pub root: &'a Path,
    /// The facts measured of its files, by content.
    pub kept: &'a Kept,
    /// The SHA-256 of each file the caller hashed already, by its path:
    /// such a file is not read again unless it must be measured.
    pub hashed: &'a BTreeMap<String, String>,
}

impl Files<'_> {
    /// What `part`'s file holds now: its SHA-256, and its bytes when they
    /// were read to hash it. `None` when it can't be read.
    fn content(&self, part: &PartRef) -> Option<(String, Option<Vec<u8>>)> {
        if let Some(sha256) = self.hashed.get(part.path.as_str()) {
            return Some((sha256.clone(), None));
        }
        let bytes = std::fs::read(self.root.join(part.path.as_str())).ok()?;
        Some((sha256_hex(&bytes), Some(bytes)))
    }

    /// What `part`'s file, whose content hashes to `sha256`, measures as:
    /// as kept, else measured from `bytes` (read now when not given).
    /// `None` when its bytes, read now, don't hash to `sha256` (it changed
    /// under the read) or can't be read.
    fn measured(&self, part: &PartRef, sha256: &str, bytes: Option<Vec<u8>>) -> Option<Measured> {
        let read = || bytes.or_else(|| std::fs::read(self.root.join(part.path.as_str())).ok());
        let mime = part.blob.mime_type.as_str();
        self.kept.facts(sha256, mime, Box::new(read))
    }
}

/// What a check of one slot found wrong: its problems, and the file each
/// is about.
#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    /// The slot.
    pub slot: String,
    /// What is wrong.
    pub errors: Vec<ContractError>,
    /// The file each of `errors` is about, by its path, in order; `None`
    /// for one about no file (a piece of a set with no picture, a spec
    /// that isn't complete).
    pub about: Vec<Option<String>>,
    /// Whether the file was measured: `false` when the problems are that
    /// it couldn't be.
    pub measured: bool,
}

/// The sheet each sprite slot of `record`'s index names, by slot, its
/// index read once for the slot.
fn sheets(
    catalog: &KindCatalog,
    record: &ItemRecord,
    root: &Path,
) -> BTreeMap<String, Option<String>> {
    let kind = record.kind.as_str();
    let slots: BTreeSet<&str> = record.parts.iter().map(|part| part.slot.as_str()).collect();
    slots
        .into_iter()
        .filter(|slot| {
            catalog
                .slot(kind, slot)
                .is_some_and(|slot| slot.holds(Contract::SpriteAnimation))
        })
        .map(|slot| {
            let index = animation::load_index(root, record, slot);
            (slot.to_owned(), index.and_then(|(_, index)| index.sheet))
        })
        .collect()
}

/// Each slot of `record` that `only` takes whose files break their
/// contract under the item's values now, a [`Finding`] each, in the order
/// the parts are held (a set of pictures short of a piece after them, once
/// per slot). A sprite's pictures are placed by its index: the sheet it
/// names is held to the grid and gives the index its size, and the key
/// pose and frame files beside it are the index's to place. A part whose
/// file can't be read, or changed while it was read, or that names no
/// contract, is not checked. Linked items are found with `load`.
pub fn findings(
    catalog: &KindCatalog,
    record: &ItemRecord,
    only: &dyn Fn(&str) -> bool,
    load: Lookup<'_>,
    files: &Files<'_>,
) -> Vec<Finding> {
    let kind = record.kind.as_str();
    let sheets = sheets(catalog, record, files.root);
    let mut found: Vec<Finding> = Vec::new();
    for part in &record.parts {
        let slot = &part.slot;
        if !only(slot) || catalog.part_spec(kind, slot, &record.fields).is_none() {
            continue;
        }
        let named = sheets.get(slot.as_str());
        let sprite = named.is_some();
        let picture = part.blob.mime_type.kind() == "image";
        let is_sheet =
            |part: &PartRef| Some(part.path.file_name()) == named.cloned().flatten().as_deref();
        if sprite && picture && !is_sheet(part) {
            continue;
        }
        let Some((sha256, bytes)) = files.content(part) else {
            continue;
        };
        let sheet = (sprite && !picture)
            .then(|| {
                let sheet = record.parts.iter().find(|part| is_sheet(part))?;
                let (sha256, bytes) = files.content(sheet)?;
                match files.measured(sheet, &sha256, bytes) {
                    Some(Ok(FileFacts::Image { width, height, .. })) => Some((width, height)),
                    _ => None,
                }
            })
            .flatten();
        let (mut changed, mut unmeasured) = (false, false);
        let measure = || match files.measured(part, &sha256, bytes) {
            None => {
                changed = true;
                Err("it changed while it was read".to_owned())
            }
            Some(measured) => {
                unmeasured = measured.is_err();
                measured
            }
        };
        let checked = files::check_measured(catalog, record, slot, measure, sheet, load);
        if let (false, Some(Err(errors))) = (changed, checked) {
            found.push(Finding {
                slot: slot.clone(),
                about: vec![Some(part.path.to_string()); errors.len()],
                errors,
                measured: !unmeasured,
            });
        }
    }
    // A set of pictures is held to the pieces its spec names, once: a
    // missing or extra piece is a finding of the slot (a spec problem the
    // files said already is not said again).
    let slots: BTreeSet<&str> = record.parts.iter().map(|part| part.slot.as_str()).collect();
    for slot in slots.into_iter().filter(|slot| only(slot)) {
        if let Some(Err(errors)) = files::check_pieces(catalog, record, slot, &[]) {
            let finding = Finding {
                slot: slot.to_owned(),
                about: pieces_about(catalog, record, slot, &errors),
                errors,
                measured: true,
            };
            let said = found
                .iter()
                .any(|had| had.slot == finding.slot && had.errors == finding.errors);
            if !said {
                found.push(finding);
            }
        }
    }
    found
}

/// The file each of `errors`, the set check of `record`'s pictures of
/// `slot`, is about: a picture of no piece (or of one already there) is
/// about that picture; a piece with no picture, or anything about the
/// spec, is about no file.
fn pieces_about(
    catalog: &KindCatalog,
    record: &ItemRecord,
    slot: &str,
    errors: &[ContractError],
) -> Vec<Option<String>> {
    let spec = catalog.part_spec(record.kind.as_str(), slot, &record.fields);
    let wanted: Vec<String> = match spec {
        Some(Ok(spec)) => image::pieces_of(&spec.spec)
            .into_iter()
            .map(|piece| piece.name)
            .collect(),
        _ => Vec::new(),
    };
    // The pictures of no piece, in the order the check says them.
    let mut seen = BTreeSet::new();
    let extras: Vec<String> = record
        .parts
        .iter()
        .filter(|part| part.slot == slot)
        .filter(|part| {
            let name = image::piece_name(&record.id.0, part.path.as_str());
            !(seen.insert(name.clone()) && wanted.contains(&name))
        })
        .map(|part| part.path.to_string())
        .collect();
    errors
        .iter()
        .map(|error| {
            let at = error.pointer.strip_prefix("/pieces/");
            let at = at.and_then(|at| at.parse::<usize>().ok());
            let extra = at.and_then(|at| at.checked_sub(wanted.len()));
            extra.and_then(|extra| extras.get(extra).cloned())
        })
        .collect()
}

/// What `record`'s files no longer meet of what the item asks of them now
/// ([`unmet`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Unmet {
    /// Why, by slot: only the problems that marked a file.
    pub slots: BTreeMap<String, Vec<ContractError>>,
    /// The files out of date, by path.
    pub files: BTreeSet<String>,
}

/// What `record`'s files no longer meet of what the item asks of them now
/// ([`findings`]): the files out of date, and why, by slot. Only a slot
/// whose spec is complete and every one of whose files is there as
/// recorded (hashed, in `files`) is held to it: a file changed or gone
/// reads so already, and a spec that isn't complete can't be held to, so
/// it reads as before. A file that couldn't be measured, and a piece of a
/// set with no picture, mark nothing.
pub fn unmet(
    catalog: &KindCatalog,
    record: &ItemRecord,
    load: Lookup<'_>,
    files: &Files<'_>,
) -> Unmet {
    let kind = record.kind.as_str();
    let held = |slot: &str| {
        let complete = matches!(catalog.part_spec(kind, slot, &record.fields), Some(Ok(_)));
        let mut parts = record.parts.iter().filter(|part| part.slot == slot);
        complete && parts.all(|part| files.hashed.contains_key(part.path.as_str()))
    };
    let mut unmet = Unmet::default();
    let found = findings(catalog, record, &held, load, files);
    for finding in found.into_iter().filter(|finding| finding.measured) {
        for (error, about) in finding.errors.into_iter().zip(finding.about) {
            let Some(path) = about else {
                continue;
            };
            unmet.files.insert(path);
            unmet
                .slots
                .entry(finding.slot.clone())
                .or_default()
                .push(error);
        }
    }
    unmet
}

#[cfg(test)]
mod tests;
