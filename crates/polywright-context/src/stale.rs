//! Stale working copies: layers staged over a version of a file that
//! changed under them (an external edit, a `git pull`).
//!
//! Code settles the safe ones before the conflict resolver is asked
//! ([`Store::settle_stale`]): a copy whose layers are only masks and
//! transforms (which mean the same on any version of the picture), or
//! whose layers change none of the pixels the new version changed, moves
//! onto the new version by itself ([`Mutation::RebaseWorkingCopy`], logged
//! and undoable). Anything else is left open, with what the resolver needs
//! to prepare its choices: rebase (the layers may no longer line up),
//! fork into a `variant_of` item, or discard.
//!
//! [`Mutation::RebaseWorkingCopy`]: panel_spec::slice::Mutation::RebaseWorkingCopy

use std::collections::BTreeMap;
use std::sync::Arc;

use leviath_core::mime::sha256_hex;
use panel_spec::path::ProjectPath;
use panel_spec::raster::{self, Raster, StrokeOp, StrokesPayload};
use panel_spec::slice::{Actor, LayerInfo, LayerKind, Mutation, Origin};
use serde::{Deserialize, Serialize};

use crate::held::Settled;
use crate::item::ItemKey;
use crate::store::{Envelope, Store};
use crate::working::{self, WorkingCopy};

/// A working copy whose file changed under it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StaleWorkingCopy {
    /// The item, `kind/id`.
    pub item: String,
    /// The asset slot.
    pub slot: String,
    /// The file, project-relative.
    pub path: String,
    /// The SHA-256 of the version the layers sit on (kept in the blob
    /// cache when it was started there).
    pub old_base: String,
    /// The SHA-256 of the file now; `None` when it is gone.
    pub new_sha256: Option<String>,
    /// The layers, bottom first.
    pub layers: Vec<LayerInfo>,
}

impl Store {
    /// The stale working copy of `item`'s `slot`, as a conflict; `None`
    /// when it has no copy, or the copy is not stale.
    pub fn stale_conflict(&self, item: &str, slot: &str) -> Option<StaleWorkingCopy> {
        let copy = self.working_copy(item, slot).ok().flatten()?;
        let part = ItemKey::parse(item)
            .ok()
            .and_then(|key| self.backend().load_item(&key).ok().flatten())
            .and_then(|record| {
                let at = record.part_at(slot)?;
                record.parts.into_iter().nth(at)
            })?;
        let new_sha256 = self
            .backend()
            .read_file(&part.path)
            .ok()
            .flatten()
            .map(|bytes| sha256_hex(&bytes));
        let stale = copy.stale || new_sha256.as_deref() != Some(copy.base_sha256.as_str());
        stale.then(|| StaleWorkingCopy {
            item: item.to_owned(),
            slot: slot.to_owned(),
            path: part.path.to_string(),
            old_base: copy.base_sha256.clone(),
            new_sha256,
            layers: copy.layers,
        })
    }

    /// Settle the stale working copy of `item`'s `slot` by code when it
    /// is safe: moved onto the new version by PolyWright itself, logged.
    /// Done when it is not stale (or gone); else open for the resolver.
    pub fn settle_stale(&self, item: &str, slot: &str) -> Settled<StaleWorkingCopy> {
        let Some(conflict) = self.stale_conflict(item, slot) else {
            return Settled::Done;
        };
        let why = match self.rebase_is_safe(&conflict) {
            Err(why) => why,
            Ok(()) => {
                let mutation = Mutation::RebaseWorkingCopy {
                    item: item.to_owned(),
                    slot: slot.to_owned(),
                };
                match self.apply(Envelope::new(mutation, Actor::System, Origin::System)) {
                    Ok(applied) => return Settled::Applied(applied),
                    Err(refusal) => refusal.to_string(),
                }
            }
        };
        Settled::Open { why, conflict }
    }

    /// Why moving `conflict`'s layers onto the new version could lose or
    /// misplace something; `Ok` when it can't.
    fn rebase_is_safe(&self, conflict: &StaleWorkingCopy) -> Result<(), String> {
        if conflict.new_sha256.is_none() {
            return Err("the file is gone".to_owned());
        }
        let anywhere =
            |layer: &LayerInfo| matches!(layer.kind, LayerKind::Mask | LayerKind::TransformOp);
        if conflict.layers.iter().all(anywhere) {
            return Ok(());
        }
        let fills = conflict.layers.iter().any(|layer| {
            layer.kind == LayerKind::TransformOp
                || (layer.kind == LayerKind::Strokes
                    && StrokesPayload::of(&layer.payload)
                        .ops
                        .iter()
                        .any(|op| matches!(op, StrokeOp::Fill { .. })))
        });
        if fills {
            return Err("its layers fill or transform the picture, which the change moves".into());
        }
        let decoded = |bytes: Option<Vec<u8>>| bytes.and_then(|b| working::decode(&b).ok());
        let old = decoded(self.backend().load_blob(&conflict.old_base).ok().flatten());
        let new = ProjectPath::new(&conflict.path)
            .ok()
            .and_then(|path| self.backend().read_file(&path).ok().flatten());
        let (Some(old), Some(new)) = (old, decoded(new)) else {
            return Err("the version its layers sit on is no longer kept".to_owned());
        };
        if (old.width, old.height) != (new.width, new.height) {
            return Err("the picture changed size".to_owned());
        }
        let copy = WorkingCopy {
            base_sha256: conflict.old_base.clone(),
            layers: conflict.layers.clone(),
            ..WorkingCopy::default()
        };
        let drawn = self.drawn_over(&old, &copy);
        let overlaps = old
            .pixels
            .iter()
            .zip(&new.pixels)
            .zip(&drawn.pixels)
            .any(|((was, now), mine)| was != now && was != mine);
        match overlaps {
            true => Err("its layers change pixels the new version changed too".to_owned()),
            false => Ok(()),
        }
    }

    /// `base` with `copy`'s visible layers on top (image layers whose
    /// picture is not kept are skipped).
    fn drawn_over(&self, base: &Raster, copy: &WorkingCopy) -> Raster {
        let info = copy.info();
        let mut pictures: BTreeMap<String, Arc<Raster>> = BTreeMap::new();
        for layer in info.visible().filter(|l| l.kind == LayerKind::Image) {
            if let Ok(picture) = self.layer_picture(layer) {
                pictures.insert(layer.id.clone(), Arc::new(picture));
            }
        }
        raster::composite(base, &info, &|layer| pictures.get(&layer.id).cloned())
    }
}

#[cfg(test)]
mod tests;
