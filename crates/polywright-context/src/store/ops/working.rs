//! The changes to an asset part's working copy (see [`crate::working`]):
//! add, update, remove, show or hide a layer, commit the visible layers to
//! a new file version, and discard the copy; and merging a duplicate's
//! copies into its survivor. Also the reads that go with them: the
//! composite, the layer stack, and whether a copy went stale.

use std::collections::BTreeSet;

use image::RgbaImage;
use leviath_core::mime::sha256_hex;
use panel_spec::error::{ErrorCode, PanelError};
use panel_spec::slice::{Actor, EditLayer, LayerKind, MutationKind};
use panel_spec::suggest;
use serde_json::Value;

use super::super::Refusal;
use super::super::commit::{Plan, Write};
use super::Ctx;
use crate::backend::{ItemStore, WriteToken};
use crate::item::{ItemKey, ItemRecord, PartRef};
use crate::working::raster::{self, Paint};
use crate::working::{CommitRecord, Layer, StackLayer, WorkingCopy, payload_bytes};

/// `record`'s file in `slot` (the first, for a slot that holds many) and
/// its place among the parts.
fn part_of(record: &ItemRecord, slot: &str) -> Result<(usize, PartRef), Refusal> {
    match record.parts.iter().position(|part| part.slot == slot) {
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
fn file_bytes(backend: &dyn ItemStore, part: &PartRef) -> Result<Vec<u8>, Refusal> {
    match backend.read_file(&part.path)? {
        Some(bytes) => Ok(bytes),
        None => Err(Refusal::rejected(
            ErrorCode::AssetUnavailable,
            format!("{} is not there", part.path),
        )),
    }
}

/// The working copy of `key`'s `slot`, which must exist.
fn copy_of(backend: &dyn ItemStore, key: &ItemKey, slot: &str) -> Result<WorkingCopy, Refusal> {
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

/// Read pictures from `backend`'s blob cache, for [`raster::paint`].
fn blobs(backend: &dyn ItemStore) -> impl Fn(&str) -> Result<Option<Vec<u8>>, String> + '_ {
    move |sha| backend.load_blob(sha).map_err(|error| error.to_string())
}

/// Keep `payload`, which must read as a layer of `kind`, in the blob
/// cache; its SHA-256 there.
fn keep_payload(ctx: &Ctx<'_>, kind: LayerKind, payload: &Value) -> Result<String, Refusal> {
    raster::paint(kind, payload, &blobs(ctx.backend))
        .map_err(|message| Refusal::rejected(ErrorCode::SchemaViolation, message))?;
    let bytes = payload_bytes(payload);
    let sha = sha256_hex(&bytes);
    ctx.backend.put_blob(&sha, &bytes)?;
    Ok(sha)
}

/// The payload of `layer`, from the blob cache.
fn payload(backend: &dyn ItemStore, layer: &Layer) -> Result<Value, Refusal> {
    let missing = || {
        Refusal::rejected(
            ErrorCode::AssetUnavailable,
            format!(
                "layer {}'s payload {} is not in the blob cache",
                layer.id, layer.payload_sha256
            ),
        )
    };
    let bytes = backend.load_blob(&layer.payload_sha256)?.ok_or_else(missing)?;
    serde_json::from_slice(&bytes).map_err(|_| missing())
}

/// A plan that writes `copy` as `key`'s working copy of `slot` (one
/// revision on), or removes it for `None`.
fn rewrite(key: ItemKey, slot: &str, copy: Option<WorkingCopy>) -> Plan {
    let copy = copy.map(|mut copy| {
        copy.rev += 1;
        Box::new(copy)
    });
    Plan::new(vec![Write::Working {
        key,
        slot: slot.to_owned(),
        copy,
    }])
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
    let (_, part) = part_of(&record, slot)?;
    let key = record.key();
    let mut copy = match ctx.backend.load_working(&key, slot)? {
        Some(copy) => copy,
        None => WorkingCopy::over(&sha256_hex(&file_bytes(ctx.backend, &part)?)),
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
    let payload_sha256 = keep_payload(ctx, layer.kind, &layer.payload)?;
    copy.layers.push(Layer {
        id: layer.id.clone(),
        kind: layer.kind,
        actor: ctx.actor.clone(),
        visible: layer.visible,
        payload_sha256,
    });
    Ok(rewrite(key, slot, Some(copy)))
}

/// The item, its working copy of `slot`, and the place of its layer `id`,
/// checked for a change of kind `op`.
fn layer_target(
    ctx: &Ctx<'_>,
    item: &str,
    slot: &str,
    id: &str,
    op: MutationKind,
) -> Result<(ItemKey, WorkingCopy, usize), Refusal> {
    let key = ctx.changeable(item, op)?.key();
    let copy = copy_of(ctx.backend, &key, slot)?;
    let at = layer_at(&copy, &key, slot, id)?;
    Ok((key, copy, at))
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
    let (key, mut copy, at) = layer_target(ctx, item, slot, id, MutationKind::UpdateLayer)?;
    copy.layers[at].payload_sha256 = keep_payload(ctx, copy.layers[at].kind, payload)?;
    Ok(rewrite(key, slot, Some(copy)))
}

/// Remove `item`'s layer `id` from its working copy of `slot`.
pub(super) fn remove_layer(
    ctx: &Ctx<'_>,
    item: &str,
    slot: &str,
    id: &str,
) -> Result<Plan, Refusal> {
    let (key, mut copy, at) = layer_target(ctx, item, slot, id, MutationKind::RemoveLayer)?;
    copy.layers.remove(at);
    Ok(rewrite(key, slot, Some(copy)))
}

/// Show or hide `item`'s layer `id` in its working copy of `slot`.
pub(super) fn set_visibility(
    ctx: &Ctx<'_>,
    item: &str,
    slot: &str,
    id: &str,
    visible: bool,
) -> Result<Plan, Refusal> {
    let (key, mut copy, at) =
        layer_target(ctx, item, slot, id, MutationKind::SetLayerVisibility)?;
    copy.layers[at].visible = visible;
    Ok(rewrite(key, slot, Some(copy)))
}

/// Drop `item`'s working copy of `slot`, hidden layers and all; nothing
/// to write when it has none.
pub(super) fn discard(ctx: &Ctx<'_>, item: &str, slot: &str) -> Result<Plan, Refusal> {
    let key = ctx.changeable(item, MutationKind::DiscardWorkingCopy)?.key();
    match ctx.backend.load_working(&key, slot)? {
        Some(_) => Ok(rewrite(key, slot, None)),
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
    let (at, part) = part_of(&record, slot)?;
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
    let (shown, hidden): (Vec<Layer>, Vec<Layer>) =
        copy.layers.iter().cloned().partition(|layer| layer.visible);
    if shown.is_empty() {
        return Ok(Plan::default());
    }
    let after = raster::encode(&flatten(ctx.backend, &before, &shown)?, &before);
    let new_sha256 = sha256_hex(&after);
    let mut changed = ctx.touched(&record);
    changed.parts[at] = PartRef::detect(slot, part.path.clone(), after.clone(), &ctx.registry()?);
    copy.base_sha256 = new_sha256.clone();
    copy.stale = false;
    copy.layers = hidden;
    let kept = (!copy.layers.is_empty()).then_some(copy);
    let mut plan = Plan::new(vec![
        Write::File {
            path: part.path.clone(),
            bytes: after,
        },
        Write::Item(Box::new(changed)),
    ]);
    plan.writes.extend(rewrite(key, slot, kept).writes);
    plan.commit = Some(CommitRecord {
        slot: slot.to_owned(),
        path: part.path.to_string(),
        old_sha256,
        new_sha256,
        layers: shown.into_iter().map(|layer| layer.id).collect(),
    });
    Ok(plan)
}

/// The picture `base` with the visible ones of `layers` on top.
fn flatten(backend: &dyn ItemStore, base: &[u8], layers: &[Layer]) -> Result<RgbaImage, Refusal> {
    let unavailable = |message: String| Refusal::rejected(ErrorCode::AssetUnavailable, message);
    let picture = raster::decode(base).map_err(unavailable)?.to_rgba8();
    let read = blobs(backend);
    let mut paints: Vec<Paint> = Vec::new();
    for layer in layers.iter().filter(|layer| layer.visible) {
        let value = payload(backend, layer)?;
        paints.push(raster::paint(layer.kind, &value, &read).map_err(unavailable)?);
    }
    Ok(raster::composite(picture, &paints))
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
        writes.extend(rewrite(kept_key.clone(), slot, Some(ours)).writes);
        writes.extend(rewrite(dup_key.clone(), slot, None).writes);
    }
    Ok((writes, kept))
}

/// `item`'s file in `slot` with the visible layers of its working copy
/// on top: what a panel renders.
pub(crate) fn composite(
    backend: &dyn ItemStore,
    item: &str,
    slot: &str,
) -> Result<RgbaImage, Refusal> {
    let ctx = Ctx::new(backend, &Actor::System, None)?;
    let record = ctx.existing(item)?;
    let (_, part) = part_of(&record, slot)?;
    let bytes = file_bytes(backend, &part)?;
    let copy = backend.load_working(&record.key(), slot)?.unwrap_or_default();
    flatten(backend, &bytes, &copy.layers)
}

/// The layers of `item`'s working copy of `slot`, bottom first, payloads
/// and all; none when it has no copy.
pub(crate) fn stack(
    backend: &dyn ItemStore,
    item: &str,
    slot: &str,
) -> Result<Vec<StackLayer>, Refusal> {
    let ctx = Ctx::new(backend, &Actor::System, None)?;
    let key = ctx.existing(item)?.key();
    let copy = backend.load_working(&key, slot)?.unwrap_or_default();
    copy.layers
        .iter()
        .map(|layer| {
            Ok(StackLayer {
                layer: EditLayer {
                    id: layer.id.clone(),
                    kind: layer.kind,
                    payload: payload(backend, layer)?,
                    visible: layer.visible,
                },
                actor: layer.actor.clone(),
            })
        })
        .collect()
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
    let key =
        ItemKey::parse(item).map_err(|message| Refusal::rejected(ErrorCode::BindingUnresolvable, message))?;
    let Some(mut copy) = backend.load_working(&key, slot)? else {
        return Ok((false, false));
    };
    let part = backend
        .load_item(&key)?
        .and_then(|record| record.parts.into_iter().find(|part| part.slot == slot));
    let now = match part {
        Some(part) => backend.read_file(&part.path)?.map(|bytes| sha256_hex(&bytes)),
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
