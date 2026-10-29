//! Files that change outside PolyWright, and what is done about the
//! working copies they leave stale: the watcher's [`Mutation::ExternalEdit`]
//! takes a part's file as it is now, and a stale copy is moved onto it
//! ([`Mutation::RebaseWorkingCopy`]) or kept as a variant item
//! ([`Mutation::ForkWorkingCopy`]); discarding it is
//! [`Mutation::DiscardWorkingCopy`].
//!
//! [`Mutation::ExternalEdit`]: panel_spec::slice::Mutation::ExternalEdit
//! [`Mutation::RebaseWorkingCopy`]: panel_spec::slice::Mutation::RebaseWorkingCopy
//! [`Mutation::ForkWorkingCopy`]: panel_spec::slice::Mutation::ForkWorkingCopy
//! [`Mutation::DiscardWorkingCopy`]: panel_spec::slice::Mutation::DiscardWorkingCopy

use leviath_core::mime::sha256_hex;
use panel_spec::error::ErrorCode;
use panel_spec::path::ProjectPath;
use panel_spec::slice::{Actor, MutationKind};

use super::super::Refusal;
use super::super::commit::{Plan, Write};
use super::Ctx;
use super::working::{PICTURE, copy_of, copy_write, file_bytes, flatten, part_of, rewrite};
use crate::ids::ItemId;
use crate::item::{ItemRecord, ItemRef, PartRef};
use crate::working;

/// Take the file `path` of `item` as it is now, whose SHA-256 the watcher
/// saw as `sha256`, and mark the working copy over the version before
/// stale (or not stale, when the file is back at the copy's version).
/// Nothing to write when the record already names the file as it is (a
/// commit, an undo or our own write explains the change). Refused
/// for anyone but the watcher and PolyWright itself, for a file that is
/// gone (its part is orphaned, not edited), and for one that changed
/// again since the watcher looked.
pub(super) fn external_edit(
    ctx: &Ctx<'_>,
    item: &str,
    path: &str,
    sha256: &str,
) -> Result<Plan, Refusal> {
    if !matches!(ctx.actor, Actor::External | Actor::System) {
        return Err(Refusal::rejected(
            ErrorCode::MutationNotPermitted,
            "only the file watcher records an external edit",
        ));
    }
    let record = ctx.existing(item)?;
    let Some(at) = record.parts.iter().position(|p| p.path.as_str() == path) else {
        return Err(Refusal::rejected(
            ErrorCode::AssetUnavailable,
            format!("{item} has no file at {path}"),
        ));
    };
    let part = record.parts[at].clone();
    let bytes = file_bytes(ctx.backend, &part)?;
    let now = sha256_hex(&bytes);
    if now == part.blob.sha256 {
        return Ok(Plan::default());
    }
    if now != sha256 {
        return Err(Refusal::Failed {
            message: format!("{path} changed again since it was looked at"),
        });
    }
    let mut changed = ctx.touched(&record);
    // A values file's change is taken into the fields when they can take
    // it; else the fields stay, and the watcher flags the drift.
    let taken = super::values::take_values(ctx, &mut changed, &part.slot, &bytes);
    if let Err(why) = taken {
        tracing::info!(
            item,
            path,
            why,
            "a values file changed to what its item can't take"
        );
    }
    changed.parts[at] = PartRef::detect(&part.slot, part.path.clone(), bytes, &ctx.registry()?);
    let key = record.key();
    let mut writes = vec![Write::Item(Box::new(changed))];
    // A copy is stale exactly when the file is not the version it sits
    // on: an edit made stale, or one changed back to it.
    if let Some(mut copy) = ctx.backend.load_working(&key, &part.slot)?
        && copy.stale != (copy.base_sha256 != now)
    {
        copy.stale = !copy.stale;
        writes.push(copy_write(key, &part.slot, Some(copy)));
    }
    Ok(Plan::new(writes))
}

/// Move `item`'s working copy of `slot` onto its file as it is now, its
/// layers unchanged. Nothing to write when it is already there.
pub(super) fn rebase(ctx: &Ctx<'_>, item: &str, slot: &str) -> Result<Plan, Refusal> {
    let record = ctx.changeable(item, MutationKind::RebaseWorkingCopy)?;
    let (_, part) = part_of(ctx.backend, &record, slot, PICTURE)?;
    let mut copy = copy_of(ctx.backend, &record.key(), slot)?;
    let bytes = file_bytes(ctx.backend, &part)?;
    let now = sha256_hex(&bytes);
    if now == copy.base_sha256 && !copy.stale {
        return Ok(Plan::default());
    }
    ctx.backend.put_blob(&now, &bytes)?;
    copy.base_sha256 = now;
    copy.stale = false;
    Ok(rewrite(ctx, &record, slot, Some(copy)))
}

/// Keep `item`'s working copy of `slot` as a new item, `id` or one the
/// store picks: a `variant_of` `item` with its fields, whose file in
/// `slot` is the version the copy sat on with its visible layers on top,
/// written next to the original. The copy is dropped from `item`.
pub(super) fn fork(
    ctx: &Ctx<'_>,
    item: &str,
    slot: &str,
    id: Option<&str>,
) -> Result<Plan, Refusal> {
    let record = ctx.changeable(item, MutationKind::ForkWorkingCopy)?;
    let (_, part) = part_of(ctx.backend, &record, slot, PICTURE)?;
    let key = record.key();
    let copy = copy_of(ctx.backend, &key, slot)?;
    let Some(base) = ctx.backend.load_blob(&copy.base_sha256)? else {
        return Err(Refusal::rejected(
            ErrorCode::AssetUnavailable,
            format!(
                "the version {key}'s edits sat on is no longer kept, so they can only be moved \
                 onto the new file or discarded"
            ),
        ));
    };
    let (new_id, path) = variant_names(ctx, &record, &part, id)?;
    let bytes = working::encode(&flatten(ctx.backend, &base, &copy)?, &base);
    let mut variant = ItemRecord::new(record.kind.clone(), ItemId(new_id));
    variant.fields = record.fields.clone();
    variant.created = Some(ctx.now);
    variant.updated = Some(ctx.now);
    variant.parts = vec![PartRef::detect(
        slot,
        path.clone(),
        bytes.clone(),
        &ctx.registry()?,
    )];
    variant.refs = vec![ItemRef {
        name: "variant_of".to_owned(),
        kind: record.kind.clone(),
        id: record.id.clone(),
    }];
    let provenance = variant.provenance_mut();
    provenance.from = vec![key.clone()];
    provenance.created_by = Some(ctx.actor.clone());
    ctx.fits(&variant)?;
    let created = variant.key().to_string();
    let mut plan = rewrite(ctx, &record, slot, None);
    plan.writes.insert(0, Write::File { path, bytes });
    plan.writes.push(Write::Item(Box::new(variant)));
    plan.applied.created = Some(created);
    Ok(plan)
}

/// The variant's id and its file's path: `id` when given (which must be
/// free), else `<id>-variant`, `<id>-variant-2` and on until both the id
/// and the file next to `part`'s, named the same way, are free.
fn variant_names(
    ctx: &Ctx<'_>,
    record: &ItemRecord,
    part: &PartRef,
    id: Option<&str>,
) -> Result<(String, ProjectPath), Refusal> {
    let (dir, stem, ext) = split_path(part.path.as_str());
    let taken = |new_id: &str, path: &ProjectPath| -> Result<bool, Refusal> {
        let key = ctx.key(&format!("{}/{new_id}", record.kind))?;
        Ok(ctx.backend.load_item(&key)?.is_some() || ctx.backend.read_file(path)?.is_some())
    };
    let named = |suffix: &str| {
        ProjectPath::new(&format!("{dir}{stem}-{suffix}{ext}"))
            .map_err(|message| Refusal::rejected(ErrorCode::AssetUnavailable, message))
    };
    let mut n = 1;
    loop {
        // A given id is tried once, as it is; otherwise the next free
        // `<id>-variant-<n>`.
        let (new_id, suffix) = match (id, n) {
            (Some(id), _) => (id.to_owned(), id.to_owned()),
            (None, 1) => (format!("{}-variant", record.id.0), "variant".to_owned()),
            (None, n) => (
                format!("{}-variant-{n}", record.id.0),
                format!("variant-{n}"),
            ),
        };
        let path = named(&suffix)?;
        if !taken(&new_id, &path)? {
            return Ok((new_id, path));
        }
        if id.is_some() {
            return Err(Refusal::rejected(
                ErrorCode::SchemaViolation,
                format!("{}/{new_id} or its file {path} is taken", record.kind),
            ));
        }
        n += 1;
    }
}

/// `path` as its folder (with its trailing `/`, or empty), its stem and its
/// extension (with its leading `.`, or empty).
fn split_path(path: &str) -> (&str, &str, &str) {
    let (dir, name) = match path.rfind('/') {
        Some(at) => path.split_at(at + 1),
        None => ("", path),
    };
    match name.rfind('.') {
        Some(at) if at > 0 => {
            let (stem, ext) = name.split_at(at);
            (dir, stem, ext)
        }
        _ => (dir, name, ""),
    }
}

#[cfg(test)]
mod tests;
