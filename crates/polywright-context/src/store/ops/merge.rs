//! Merging a duplicate into its survivor: the survivor takes what the
//! duplicate had that it lacks (its own values win, and fields both had
//! differently are returned as conflicts, never dropped), every link to
//! the duplicate is pointed at the survivor, and the duplicate becomes a
//! tombstone that names it. The duplicate's working copies go to the
//! survivor where they sit on the survivor's file (see
//! [`super::working::merge_copies`]).

use panel_spec::error::ErrorCode;
use panel_spec::slice::MutationKind;
use serde_json::Value;

use super::super::commit::{Plan, Write};
use super::super::{FieldConflict, Refusal};
use super::Ctx;
use crate::item::{ItemKey, ItemRecord, ItemRef};

/// Merge `duplicate` into `survivor`.
pub(super) fn merge(ctx: &Ctx<'_>, survivor: &str, duplicate: &str) -> Result<Plan, Refusal> {
    let kept = ctx.changeable(survivor, MutationKind::MergeItems)?;
    let dup = ctx.existing(duplicate)?;
    ctx.in_scope(&dup)?;
    ctx.permits(&dup, MutationKind::MergeItems)?;
    let (kept_key, dup_key) = (kept.key(), dup.key());
    if kept_key == dup_key {
        return Err(Refusal::rejected(
            ErrorCode::SchemaViolation,
            "an item can't be merged into itself",
        ));
    }
    let (a, b) = (kept.kind.as_str(), dup.kind.as_str());
    if !ctx.catalog.is_a(a, b) && !ctx.catalog.is_a(b, a) {
        return Err(Refusal::rejected(
            ErrorCode::SchemaViolation,
            format!("{dup_key} is a {b} and {kept_key} a {a}: only items of one kind merge"),
        ));
    }
    let mut merged = ctx.touched(&kept);
    let conflicts = union_fields(&mut merged, &dup);
    union_parts(ctx, &mut merged, &dup);
    union_refs(ctx, &mut merged, &dup, &dup_key);
    merged.annotations.extend(dup.annotations.iter().cloned());
    let provenance = merged.provenance_mut();
    provenance.from.push(dup_key.clone());
    if provenance.duplicate_of.as_ref() == Some(&dup_key) {
        provenance.duplicate_of = None;
    }
    ctx.fits(&merged)?;
    let mut tomb = ctx.touched(&dup);
    tomb.tombstone = Some(kept_key.clone());
    let (copies, kept_working) = super::working::merge_copies(ctx, &merged, &dup)?;
    let mut writes = vec![Write::Item(Box::new(merged)), Write::Item(Box::new(tomb))];
    writes.extend(copies);
    for other in ctx.backend.load_all_items()? {
        let key = other.key();
        if key == kept_key || key == dup_key {
            continue;
        }
        // Links, tombstones and duplicate marks that name the duplicate
        // name the survivor now, so none leads to a dead item.
        let linked = other.refs.iter().any(|r| r.key() == dup_key);
        let buried = other.tombstone.as_ref() == Some(&dup_key);
        let marked = other
            .provenance
            .as_ref()
            .and_then(|p| p.duplicate_of.as_ref())
            == Some(&dup_key);
        if !(linked || buried || marked) {
            continue;
        }
        let mut moved = ctx.touched(&other);
        moved.refs = repointed(&other.refs, &dup_key, &kept_key);
        if buried {
            moved.tombstone = Some(kept_key.clone());
        }
        if marked {
            moved.provenance_mut().duplicate_of = Some(kept_key.clone());
        }
        writes.push(Write::Item(Box::new(moved)));
    }
    let mut plan = Plan::new(writes);
    plan.applied.conflicts = conflicts;
    plan.applied.kept_working = kept_working;
    Ok(plan)
}

/// Give `merged` the fields only `dup` has; the fields both have
/// differently, as conflicts (the survivor's value kept).
fn union_fields(merged: &mut ItemRecord, dup: &ItemRecord) -> Vec<FieldConflict> {
    let mut conflicts = Vec::new();
    for (name, theirs) in &dup.fields {
        match merged.fields.get(name) {
            None | Some(Value::Null) => {
                merged.fields.insert(name.clone(), theirs.clone());
            }
            Some(ours) if ours != theirs && !theirs.is_null() => conflicts.push(FieldConflict {
                field: name.clone(),
                survivor: ours.clone(),
                duplicate: theirs.clone(),
            }),
            Some(_) => {}
        }
    }
    conflicts
}

/// Give `merged` the files `dup` has that it lacks: every one in a slot
/// that holds many, and the one in a slot that holds one when `merged`
/// has none there.
fn union_parts(ctx: &Ctx<'_>, merged: &mut ItemRecord, dup: &ItemRecord) {
    let kind = merged.kind.to_string();
    for part in &dup.parts {
        if merged.parts.iter().any(|own| own.path == part.path) {
            continue;
        }
        let many = ctx
            .catalog
            .slot(&kind, &part.slot)
            .is_some_and(|slot| slot.many || slot.animation().is_some());
        let empty = !merged.parts.iter().any(|own| own.slot == part.slot);
        if many || empty {
            merged.parts.push(part.clone());
        }
    }
}

/// Give `merged` the links `dup` has that it lacks, leaving out links to
/// either of the two and, for a link that takes one item, the duplicate's
/// when the survivor has one.
fn union_refs(ctx: &Ctx<'_>, merged: &mut ItemRecord, dup: &ItemRecord, dup_key: &ItemKey) {
    let kept_key = merged.key();
    let kind = merged.kind.to_string();
    // The survivor's own links to the duplicate would link it to itself.
    merged.refs.retain(|own| own.key() != *dup_key);
    for link in &dup.refs {
        let to = link.key();
        if to == kept_key || to == *dup_key || merged.refs.contains(link) {
            continue;
        }
        let single = ctx
            .catalog
            .reference(&kind, &link.name)
            .is_some_and(|def| !def.many);
        if single && merged.refs.iter().any(|own| own.name == link.name) {
            continue;
        }
        merged.refs.push(link.clone());
    }
}

/// `refs` with every link to `from` pointed at `to`, each link once.
fn repointed(refs: &[ItemRef], from: &ItemKey, to: &ItemKey) -> Vec<ItemRef> {
    let mut out: Vec<ItemRef> = Vec::new();
    for link in refs {
        let mut link = link.clone();
        if link.key() == *from {
            link.kind = to.kind.clone();
            link.id = to.id.clone();
        }
        if !out.contains(&link) {
            out.push(link);
        }
    }
    out
}
