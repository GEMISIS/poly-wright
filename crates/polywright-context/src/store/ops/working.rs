//! The changes to an asset part's working copy (see [`crate::working`]):
//! add, update, remove, show or hide a layer, commit the visible layers to
//! a new file version, and discard the copy; and merging a duplicate's
//! copies into its survivor. Also the reads that go with them: the
//! composite, the layer stack, an image layer's picture, and whether a
//! copy went stale.
//!
//! Every change to a copy also moves its item one version on, so a panel
//! can tell its slice caught up with the edit it sent.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use base64::Engine;
use leviath_core::mime::sha256_hex;
use panel_spec::error::{ErrorCode, PanelError};
use panel_spec::raster::{self, ImagePayload, MaskPayload, Raster, TransformPayload, coverage};
use panel_spec::slice::{Actor, EditLayer, LayerInfo, LayerKind, MutationKind};
use panel_spec::suggest;
use serde_json::Value;

use super::super::Refusal;
use super::super::commit::{Plan, Write};
use super::Ctx;
use crate::backend::{ItemStore, WriteToken};
use crate::item::{ItemKey, ItemRecord, PartRef};
use crate::kind::animation::files::picture_part;
use crate::working::{self, CommitRecord, WorkingCopy, picture_sha256};

/// What a working copy's file is: a picture.
pub(super) const PICTURE: &str = "image/";

/// `record`'s file in `slot` and its place among the parts, kept by
/// `backend`: for a slot that holds many, the one of type `mime`
/// ([`picture_part`]: for a working copy's picture the sheet, not the
/// frame index or the key pose beside it), else the first.
pub(super) fn part_of(
    backend: &dyn ItemStore,
    record: &ItemRecord,
    slot: &str,
    mime: &str,
) -> Result<(usize, PartRef), Refusal> {
    let root = backend.project_root();
    match picture_part(root.as_deref(), record, slot, mime) {
        Some(at) => Ok((at, record.parts[at].clone())),
        None => {
            let slots: Vec<String> = record.parts.iter().map(|p| p.slot.clone()).collect();
            Err(Refusal::Rejected(
                PanelError::new(
                    ErrorCode::AssetUnavailable,
                    format!("{} has no file in {slot:?}", record.key()),
                )
                .suggest(suggest::near_owned(slot, &slots)),
            ))
        }
    }
}

/// The bytes of `part`'s file now, which must be there.
pub(super) fn file_bytes(backend: &dyn ItemStore, part: &PartRef) -> Result<Vec<u8>, Refusal> {
    match backend.read_file(&part.path)? {
        Some(bytes) => Ok(bytes),
        None => Err(Refusal::rejected(
            ErrorCode::AssetUnavailable,
            format!("{} is not there", part.path),
        )),
    }
}

/// The working copy of `key`'s `slot`, which must exist.
pub(super) fn copy_of(
    backend: &dyn ItemStore,
    key: &ItemKey,
    slot: &str,
) -> Result<WorkingCopy, Refusal> {
    match backend.load_working(key, slot)? {
        Some(copy) => Ok(copy),
        None => Err(Refusal::rejected(
            ErrorCode::BindingUnresolvable,
            format!("{key} has no working copy of {slot}"),
        )),
    }
}

/// The place of the layer `id` in `copy`, which must have it.
fn layer_at(copy: &WorkingCopy, key: &ItemKey, slot: &str, id: &str) -> Result<usize, Refusal> {
    copy.position(id).ok_or_else(|| {
        let ids: Vec<String> = copy.layers.iter().map(|l| l.id.clone()).collect();
        Refusal::Rejected(
            PanelError::new(
                ErrorCode::BindingUnresolvable,
                format!("{key}'s working copy of {slot} has no layer {id:?}"),
            )
            .suggest(suggest::near_owned(id, &ids)),
        )
    })
}

/// The picture an image layer names, from the blob cache, decoded.
pub(crate) fn picture(backend: &dyn ItemStore, layer: &LayerInfo) -> Result<Raster, Refusal> {
    let unavailable = |message: String| Refusal::rejected(ErrorCode::AssetUnavailable, message);
    let sha = picture_sha256(layer)
        .ok_or_else(|| unavailable(format!("image layer {} names no picture", layer.id)))?;
    let bytes = backend.load_blob(sha)?.ok_or_else(|| {
        unavailable(format!(
            "the blob cache has no {sha}, layer {}'s picture",
            layer.id
        ))
    })?;
    working::decode(&bytes).map_err(unavailable)
}

/// `payload` as a layer of `kind` keeps it, or why it can't be one: an
/// image given as `base64` is moved to the blob cache and named by
/// `blob`.
fn checked_payload(
    ctx: &Ctx<'_>,
    id: &str,
    kind: LayerKind,
    payload: &Value,
) -> Result<Value, Refusal> {
    let mut payload = payload.clone();
    let wrong = |message: String| Refusal::rejected(ErrorCode::SchemaViolation, message);
    let fits = |what: &str, ok: bool| match ok {
        true => Ok(()),
        false => Err(wrong(format!("layer {id}'s payload is not {what}"))),
    };
    match kind {
        LayerKind::Strokes => fits(
            "a strokes payload, {\"ops\": [..]}",
            payload.get("ops").is_some_and(Value::is_array),
        )?,
        LayerKind::Image => {
            if let Some(text) = payload.get("base64").and_then(Value::as_str) {
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(text.trim())
                    .map_err(|error| {
                        wrong(format!("layer {id}'s base64 doesn't decode: {error}"))
                    })?;
                let sha = sha256_hex(&bytes);
                ctx.backend.put_blob(&sha, &bytes)?;
                payload["blob"] = Value::String(sha);
                payload
                    .as_object_mut()
                    .map(|object| object.remove("base64"));
            }
            fits(
                "an image payload, {\"blob\", \"x\", \"y\", \"region\"}",
                serde_json::from_value::<ImagePayload>(payload.clone()).is_ok(),
            )?;
            let layer = LayerInfo {
                id: id.to_owned(),
                kind,
                actor: Actor::User,
                visible: true,
                payload: payload.clone(),
            };
            picture(ctx.backend, &layer)?;
        }
        LayerKind::Mask => fits(
            "a mask payload over an area, {\"region\": ..}",
            serde_json::from_value::<MaskPayload>(payload.clone())
                .is_ok_and(|mask| coverage(&mask.region, 1, 1).is_some()),
        )?,
        LayerKind::TransformOp => fits(
            "a transform payload, {\"op\": \"flip_h\" | \"flip_v\"}",
            serde_json::from_value::<TransformPayload>(payload.clone())
                .is_ok_and(|op| matches!(op.op.as_str(), "flip_h" | "flip_v")),
        )?,
    }
    Ok(payload)
}

/// The write that sets `key`'s working copy of `slot` to `copy` (one
/// revision on), or removes it for `None`.
pub(super) fn copy_write(key: ItemKey, slot: &str, copy: Option<WorkingCopy>) -> Write {
    let copy = copy.map(|mut copy| {
        copy.rev += 1;
        Box::new(copy)
    });
    Write::Working {
        key,
        slot: slot.to_owned(),
        copy,
    }
}

/// A plan that moves `record` one version on and writes `copy` as its
/// working copy of `slot` (see [`copy_write`]).
pub(super) fn rewrite(
    ctx: &Ctx<'_>,
    record: &ItemRecord,
    slot: &str,
    copy: Option<WorkingCopy>,
) -> Plan {
    Plan::new(vec![
        Write::Item(Box::new(ctx.touched(record))),
        copy_write(record.key(), slot, copy),
    ])
}

/// Append `layer` to `item`'s working copy of `slot`, starting one over
/// the file as it is now when there is none.
pub(super) fn add_layer(
    ctx: &Ctx<'_>,
    item: &str,
    slot: &str,
    layer: &EditLayer,
) -> Result<Plan, Refusal> {
    let record = ctx.changeable(item, MutationKind::AddEditLayer)?;
    let (_, part) = part_of(ctx.backend, &record, slot, PICTURE)?;
    let key = record.key();
    let mut copy = match ctx.backend.load_working(&key, slot)? {
        Some(copy) => copy,
        None => {
            // The base is kept, so a copy that goes stale can still be
            // forked from it, or its change found.
            let bytes = file_bytes(ctx.backend, &part)?;
            let sha = sha256_hex(&bytes);
            ctx.backend.put_blob(&sha, &bytes)?;
            WorkingCopy::over(&sha)
        }
    };
    if layer.id.is_empty() || copy.position(&layer.id).is_some() {
        return Err(Refusal::rejected(
            ErrorCode::SchemaViolation,
            format!(
                "a layer needs an id of its own in the working copy: {:?} is empty or taken",
                layer.id
            ),
        ));
    }
    let payload = checked_payload(ctx, &layer.id, layer.kind, &layer.payload)?;
    copy.layers.push(LayerInfo {
        id: layer.id.clone(),
        kind: layer.kind,
        actor: ctx.actor.clone(),
        visible: layer.visible,
        payload,
    });
    Ok(rewrite(ctx, &record, slot, Some(copy)))
}

/// The item, its working copy of `slot`, and the place of its layer `id`,
/// checked for a change of kind `op`.
fn layer_target(
    ctx: &Ctx<'_>,
    item: &str,
    slot: &str,
    id: &str,
    op: MutationKind,
) -> Result<(ItemRecord, WorkingCopy, usize), Refusal> {
    let record = ctx.changeable(item, op)?;
    let key = record.key();
    let copy = copy_of(ctx.backend, &key, slot)?;
    let at = layer_at(&copy, &key, slot, id)?;
    Ok((record, copy, at))
}

/// Replace the payload of `item`'s layer `id` in its working copy of
/// `slot`.
pub(super) fn update_layer(
    ctx: &Ctx<'_>,
    item: &str,
    slot: &str,
    id: &str,
    payload: &Value,
) -> Result<Plan, Refusal> {
    let (record, mut copy, at) = layer_target(ctx, item, slot, id, MutationKind::UpdateLayer)?;
    copy.layers[at].payload = checked_payload(ctx, id, copy.layers[at].kind, payload)?;
    Ok(rewrite(ctx, &record, slot, Some(copy)))
}

/// Remove `item`'s layer `id` from its working copy of `slot`.
pub(super) fn remove_layer(
    ctx: &Ctx<'_>,
    item: &str,
    slot: &str,
    id: &str,
) -> Result<Plan, Refusal> {
    let (record, mut copy, at) = layer_target(ctx, item, slot, id, MutationKind::RemoveLayer)?;
    copy.layers.remove(at);
    Ok(rewrite(ctx, &record, slot, Some(copy)))
}

/// Show or hide `item`'s layer `id` in its working copy of `slot`.
pub(super) fn set_visibility(
    ctx: &Ctx<'_>,
    item: &str,
    slot: &str,
    id: &str,
    visible: bool,
) -> Result<Plan, Refusal> {
    let (record, mut copy, at) =
        layer_target(ctx, item, slot, id, MutationKind::SetLayerVisibility)?;
    copy.layers[at].visible = visible;
    Ok(rewrite(ctx, &record, slot, Some(copy)))
}

/// Drop `item`'s working copy of `slot`, hidden layers and all; nothing
/// to write when it has none.
pub(super) fn discard(ctx: &Ctx<'_>, item: &str, slot: &str) -> Result<Plan, Refusal> {
    let record = ctx.changeable(item, MutationKind::DiscardWorkingCopy)?;
    match ctx.backend.load_working(&record.key(), slot)? {
        Some(_) => Ok(rewrite(ctx, &record, slot, None)),
        None => Ok(Plan::default()),
    }
}

/// Flatten the visible layers of `item`'s working copy of `slot` into a
/// new version of its file: refused as stale (and the copy marked so)
/// when the file is no longer the one the copy sits on. The old version
/// goes to the blob cache as the file is written (see
/// [`super::super::commit`]); the copy keeps its hidden layers over the
/// new version. Nothing to write when no layer shows.
pub(super) fn commit_asset(ctx: &Ctx<'_>, item: &str, slot: &str) -> Result<Plan, Refusal> {
    let record = ctx.changeable(item, MutationKind::CommitAsset)?;
    let (at, part) = part_of(ctx.backend, &record, slot, PICTURE)?;
    let key = record.key();
    let mut copy = copy_of(ctx.backend, &key, slot)?;
    let before = file_bytes(ctx.backend, &part)?;
    let old_sha256 = sha256_hex(&before);
    if old_sha256 != copy.base_sha256 {
        let base = copy.base_sha256.clone();
        copy.stale = true;
        let _ignored = ctx
            .backend
            .write_working(&key, slot, Some(&copy), WriteToken::new());
        return Err(Refusal::Rejected(
            PanelError::new(
                ErrorCode::StaleWorkingCopy,
                format!(
                    "{key}'s {slot} file changed since its working copy was started, so the commit is held"
                ),
            )
            .expected(format!("sha256 {base}"))
            .actual(format!("sha256 {old_sha256}")),
        ));
    }
    let (shown, hidden): (Vec<LayerInfo>, Vec<LayerInfo>) =
        copy.layers.iter().cloned().partition(|layer| layer.visible);
    if shown.is_empty() {
        return Ok(Plan::default());
    }
    let after = working::encode(&flatten(ctx.backend, &before, &copy)?, &before);
    let new_sha256 = sha256_hex(&after);
    let mut changed = ctx.touched(&record);
    changed.parts[at] = PartRef::detect(
        &part.slot,
        part.path.clone(),
        after.clone(),
        &ctx.registry()?,
    );
    copy.base_sha256 = new_sha256.clone();
    copy.stale = false;
    copy.layers = hidden;
    let kept = (!copy.layers.is_empty()).then_some(copy);
    if kept.is_some() {
        // The hidden layers' new base is kept too (see `add_layer`).
        ctx.backend.put_blob(&new_sha256, &after)?;
    }
    let mut plan = Plan::new(vec![
        Write::File {
            path: part.path.clone(),
            bytes: after,
        },
        Write::Item(Box::new(changed)),
        copy_write(key, slot, kept),
    ]);
    plan.commit = Some(CommitRecord {
        slot: slot.to_owned(),
        path: part.path.to_string(),
        old_sha256,
        new_sha256,
        layers: shown.into_iter().map(|layer| layer.id).collect(),
    });
    Ok(plan)
}

/// The picture `base` with the visible layers of `copy` on top, by
/// [`raster::composite`], the canvas's own function.
pub(super) fn flatten(
    backend: &dyn ItemStore,
    base: &[u8],
    copy: &WorkingCopy,
) -> Result<Raster, Refusal> {
    let base = working::decode(base)
        .map_err(|message| Refusal::rejected(ErrorCode::AssetUnavailable, message))?;
    let info = copy.info();
    let mut pictures: BTreeMap<String, Arc<Raster>> = BTreeMap::new();
    for layer in info
        .visible()
        .filter(|layer| layer.kind == LayerKind::Image)
    {
        pictures.insert(layer.id.clone(), Arc::new(picture(backend, layer)?));
    }
    Ok(raster::composite(&base, &info, &|layer| {
        pictures.get(&layer.id).cloned()
    }))
}

/// Give `merged` (the survivor, as the merge leaves it) the working
/// copies of `dup`: where the survivor's file in a slot is the version a
/// copy of the duplicate's sits on, its layers go on top of the
/// survivor's copy (or become it), renamed when an id is taken. A copy
/// over another version stays on the duplicate, and its `kind/id#slot` is
/// returned so the conflict resolver can offer a rebase.
pub(super) fn merge_copies(
    ctx: &Ctx<'_>,
    merged: &ItemRecord,
    dup: &ItemRecord,
) -> Result<(Vec<Write>, Vec<String>), Refusal> {
    let (kept_key, dup_key) = (merged.key(), dup.key());
    let slots: BTreeSet<&str> = dup.parts.iter().map(|part| part.slot.as_str()).collect();
    let mut writes = Vec::new();
    let mut kept = Vec::new();
    for slot in slots {
        let Some(theirs) = ctx.backend.load_working(&dup_key, slot)? else {
            continue;
        };
        let matches = merged
            .parts
            .iter()
            .any(|part| part.slot == slot && part.blob.sha256 == theirs.base_sha256);
        if !matches {
            kept.push(format!("{dup_key}#{slot}"));
            continue;
        }
        let mut ours = ctx
            .backend
            .load_working(&kept_key, slot)?
            .unwrap_or_else(|| WorkingCopy::over(&theirs.base_sha256));
        for mut layer in theirs.layers {
            while ours.position(&layer.id).is_some() {
                layer.id = format!("{}-{}", layer.id, dup_key.id.0);
            }
            ours.layers.push(layer);
        }
        writes.push(copy_write(kept_key.clone(), slot, Some(ours)));
        writes.push(copy_write(dup_key.clone(), slot, None));
    }
    Ok((writes, kept))
}

/// `item`'s file in `slot` with the visible layers of its working copy
/// on top: what a panel renders.
pub(crate) fn composite(
    backend: &dyn ItemStore,
    item: &str,
    slot: &str,
) -> Result<Raster, Refusal> {
    let ctx = Ctx::new(backend, &Actor::System, None)?;
    let record = ctx.existing(item)?;
    let (_, part) = part_of(ctx.backend, &record, slot, PICTURE)?;
    let bytes = file_bytes(backend, &part)?;
    let copy = backend
        .load_working(&record.key(), slot)?
        .unwrap_or_default();
    flatten(backend, &bytes, &copy)
}

/// `item`'s working copy of `slot`; `None` when it has none.
pub(crate) fn copy(
    backend: &dyn ItemStore,
    item: &str,
    slot: &str,
) -> Result<Option<WorkingCopy>, Refusal> {
    let ctx = Ctx::new(backend, &Actor::System, None)?;
    let key = ctx.existing(item)?.key();
    Ok(backend.load_working(&key, slot)?)
}

/// Mark `item`'s working copy of `slot` stale when its file is no longer
/// the version the copy sits on (changed, gone, or the item gone), and not
/// stale when it is again. Whether it is stale now, and whether that
/// changed (so it was written).
pub(crate) fn sync_stale(
    backend: &dyn ItemStore,
    item: &str,
    slot: &str,
) -> Result<(bool, bool), Refusal> {
    let key = ItemKey::parse(item)
        .map_err(|message| Refusal::rejected(ErrorCode::BindingUnresolvable, message))?;
    let Some(mut copy) = backend.load_working(&key, slot)? else {
        return Ok((false, false));
    };
    let root = backend.project_root();
    let part = backend
        .load_item(&key)?
        .and_then(|record| working::copy_file(root.as_deref(), &record, slot));
    let now = match part {
        Some(part) => backend
            .read_file(&part.path)?
            .map(|bytes| sha256_hex(&bytes)),
        None => None,
    };
    let stale = now.as_deref() != Some(copy.base_sha256.as_str());
    if stale == copy.stale {
        return Ok((stale, false));
    }
    copy.stale = stale;
    backend.write_working(&key, slot, Some(&copy), WriteToken::new())?;
    Ok((stale, true))
}

#[cfg(test)]
mod tests;
