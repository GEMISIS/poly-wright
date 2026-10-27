//! An item's record, merged by what it holds rather than line by line.
//!
//! Two tasks on one item (its icon drawn by one, its effect by another)
//! each write the item's record, `.polywright/items/<kind>/<id>.yaml`, with
//! their own part added. As lines, both changes land at the record's end,
//! and do not merge; as a record, they touch different slots, and do. A
//! slot, a link or a field one side changed and the other left as it was
//! takes the change; one both changed alike is that change; a slot both
//! only added parts to, each at a path of its own (two layers of a level's
//! background, drawn side by side into a slot that holds many), keeps what
//! it had and both sides' new parts; one both changed otherwise can't
//! merge, and the record is a conflict as before. A slot that keeps one
//! file has it at the one path its layout gives, so two tasks filling it
//! still conflict. What made the item ([`Provenance`]) is the landing side's, the
//! later; it was made when first made, and changed when last changed.

use std::collections::BTreeSet;

use polywright_core::item::{Annotation, ItemRecord, ItemRef, PartRef, Provenance};
use polywright_core::project::MARKER_DIR;
use polywright_core::store::ITEMS_DIR;
use serde_json::{Map, Value};

/// Whether `path` is an item's record: `.polywright/items/<kind>/<id>.yaml`.
pub(crate) fn is_record(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    matches!(
        parts.as_slice(),
        [marker, items, kind, file]
            if *marker == MARKER_DIR
                && *items == ITEMS_DIR
                && !kind.is_empty()
                && file.len() > ".yaml".len()
                && file.ends_with(".yaml")
    )
}

/// The record `base` became as `ours` (the project's) and `theirs` (the
/// landing side's), merged by what it holds; `None` when a version doesn't
/// read as a record, they are different items, or both changed one slot,
/// link or field differently.
pub(crate) fn merged(base: Option<&[u8]>, ours: &[u8], theirs: &[u8]) -> Option<Vec<u8>> {
    let read = |bytes: &[u8]| {
        let text = std::str::from_utf8(bytes).ok()?;
        panel_spec::yaml::from_yaml::<ItemRecord>(text).ok()
    };
    let (ours, theirs) = (read(ours)?, read(theirs)?);
    if (&ours.kind, &ours.id) != (&theirs.kind, &theirs.id) {
        return None;
    }
    // A record both sides added merges against an empty one.
    let base = match base {
        Some(bytes) => read(bytes)?,
        None => ItemRecord::new(ours.kind.clone(), ours.id.clone()),
    };
    let item = ItemRecord {
        created: [ours.created, theirs.created].into_iter().flatten().min(),
        updated: [ours.updated, theirs.updated].into_iter().flatten().max(),
        fields: fields(&base.fields, &ours.fields, &theirs.fields)?,
        parts: grouped(
            (&base.parts, &ours.parts, &theirs.parts),
            |part| part.slot.clone(),
            Some(|one: &PartRef, other: &PartRef| one.path == other.path),
        )?,
        refs: grouped(
            (&base.refs, &ours.refs, &theirs.refs),
            |link| link.name.clone(),
            None::<fn(&ItemRef, &ItemRef) -> bool>,
        )?,
        provenance: provenance(&base.provenance, &ours.provenance, &theirs.provenance),
        // Both sides changed it from the base: it is past either.
        version: ours.version.max(theirs.version),
        annotations: notes(&ours.annotations, &theirs.annotations),
        ..ours
    };
    Some(panel_spec::yaml::to_yaml(&item).into_bytes())
}

/// `ours` and `theirs` of one thing `base` was: the side that changed it,
/// either when both made the same change; `None` when both changed it
/// differently.
fn pick<T: PartialEq + Clone>(base: &T, ours: &T, theirs: &T) -> Option<T> {
    if ours == theirs || theirs == base {
        Some(ours.clone())
    } else if ours == base {
        Some(theirs.clone())
    } else {
        None
    }
}

/// The record's field values, merged a field at a time.
fn fields(
    base: &Map<String, Value>,
    ours: &Map<String, Value>,
    theirs: &Map<String, Value>,
) -> Option<Map<String, Value>> {
    let names: BTreeSet<&String> = base
        .keys()
        .chain(ours.keys())
        .chain(theirs.keys())
        .collect();
    let mut merged = Map::new();
    for name in names {
        let value = pick(&base.get(name), &ours.get(name), &theirs.get(name))?;
        if let Some(value) = value {
            merged.insert(name.clone(), value.clone());
        }
    }
    Some(merged)
}

/// `ours` and `theirs` of `base`'s entries, merged a group at a time (a
/// slot's parts, a link's items), as `group` names each: ours in their
/// order, then the groups only theirs has. A group both sides changed
/// merges when both only added to it ([`added_both`]) and entries that
/// `clash` (two parts at one path) aren't among what they added; with no
/// `clash`, such a group doesn't merge.
fn grouped<T: PartialEq + Clone>(
    (base, ours, theirs): (&[T], &[T], &[T]),
    group: impl Fn(&T) -> String,
    clash: Option<impl Fn(&T, &T) -> bool>,
) -> Option<Vec<T>> {
    let mut names: Vec<String> = Vec::new();
    for entry in ours.iter().chain(theirs).chain(base) {
        let name = group(entry);
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let of = |entries: &[T], name: &str| -> Vec<T> {
        let entries = entries.iter().filter(|entry| group(entry) == name);
        entries.cloned().collect()
    };
    let mut merged = Vec::new();
    for name in &names {
        let (base, ours, theirs) = (of(base, name), of(ours, name), of(theirs, name));
        let both = || added_both(&base, &ours, &theirs, clash.as_ref()?);
        merged.extend(pick(&base, &ours, &theirs).or_else(both)?);
    }
    Some(merged)
}

/// `ours` then what `theirs` added that ours hasn't, when each side kept
/// every entry of `base` and added only entries that don't `clash` with
/// one of the other side's; `None` otherwise.
fn added_both<T: PartialEq + Clone>(
    base: &[T],
    ours: &[T],
    theirs: &[T],
    clash: impl Fn(&T, &T) -> bool,
) -> Option<Vec<T>> {
    let kept = |side: &[T]| base.iter().all(|entry| side.contains(entry));
    if !kept(ours) || !kept(theirs) {
        return None;
    }
    let new = |e: &&T| !base.contains(e) && !ours.contains(e);
    let theirs_added: Vec<&T> = theirs.iter().filter(new).collect();
    let ours_added = ours.iter().filter(|e| !base.contains(e));
    let clashing = ours_added
        .flat_map(|one| theirs_added.iter().map(move |other| (one, *other)))
        .any(|(one, other)| clash(one, other));
    if clashing {
        return None;
    }
    let mut merged = ours.to_vec();
    merged.extend(theirs_added.into_iter().cloned());
    Some(merged)
}

/// Both sides' notes: ours, then those only theirs has. A note is only
/// ever added, so neither side's is lost.
fn notes(ours: &[Annotation], theirs: &[Annotation]) -> Vec<Annotation> {
    let mut merged = ours.to_vec();
    merged.extend(theirs.iter().filter(|note| !ours.contains(note)).cloned());
    merged
}

/// What made the item: the side that changed it, and the landing side's
/// when both did, as it is the later.
fn provenance(
    base: &Option<Provenance>,
    ours: &Option<Provenance>,
    theirs: &Option<Provenance>,
) -> Option<Provenance> {
    pick(base, ours, theirs).unwrap_or_else(|| theirs.clone())
}

#[cfg(test)]
mod tests;
