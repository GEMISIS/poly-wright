//! Working copies: edits staged over an item's asset file, which stays
//! untouched until they are committed.
//!
//! A part's working copy is an ordered stack of edit [`Layer`]s (brush
//! strokes, placed images, masks, transforms), each made by someone, shown
//! or hidden, over the file version it was started on (its base). Panels
//! render the [composite](crate::Store::composite), the base with the
//! visible layers on top; agents read the composite or the
//! [layer stack](crate::Store::layers). [`Mutation::CommitAsset`] flattens
//! the visible layers into a new file version (the old bytes go to the blob
//! cache, so the commit can be undone), resets the base, and keeps the
//! hidden layers. When the file changes under a copy, the copy is stale and
//! a commit is held for the conflict resolver.
//!
//! ```text
//! .polywright/local/working/<kind>/<id>/<slot>/copy.yaml
//! .polywright/local/blobs/<sha256>   each layer's payload (JSON), and
//!                                    every file version a commit replaced
//! ```
//!
//! `copy.yaml` holds the base's SHA-256, the stale flag, a revision that
//! every write bumps (so undo can tell a copy changed since), and the
//! layers in order: id, kind, actor, visible, and the SHA-256 of the
//! layer's payload in the blob cache. Payloads are content addressed, so a
//! log entry's record of a copy is enough to put it back. Working copies
//! belong to this machine (`local/` is not committed).
//!
//! [`Mutation::CommitAsset`]: panel_spec::slice::Mutation::CommitAsset

use std::path::{Path, PathBuf};

use panel_spec::path::ProjectPath;
use panel_spec::slice::{Actor, EditLayer, LayerInfo, LayerKind, WorkingInfo};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::backend::{StoreError, ignore_local, invalid, io, is_record_id};
use crate::files;
use crate::item::ItemKey;

pub mod raster;

/// The working copies' directory in `.polywright/`, on this machine only.
pub const WORKING_DIR: &str = "local/working";
/// A working copy's file in its slot's folder.
pub const COPY_FILE: &str = "copy.yaml";

/// One part's working copy.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkingCopy {
    /// The SHA-256 of the file version the layers sit on.
    pub base_sha256: String,
    /// Whether the file changed under it since.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stale: bool,
    /// One more on every write, so undo can tell it changed since.
    #[serde(default)]
    pub rev: u64,
    /// Its layers, bottom first.
    #[serde(default)]
    pub layers: Vec<Layer>,
}

/// One layer of a working copy, its payload kept in the blob cache.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layer {
    /// Its id, unique within the copy.
    pub id: String,
    /// What sort of layer.
    pub kind: LayerKind,
    /// Who added it.
    pub actor: Actor,
    /// Whether it shows in the composite.
    pub visible: bool,
    /// The SHA-256 of its payload's JSON in the blob cache.
    pub payload_sha256: String,
}

/// A layer with its payload, as an agent reads the stack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StackLayer {
    /// The layer, payload and all.
    pub layer: EditLayer,
    /// Who added it.
    pub actor: Actor,
}

/// What a commit wrote, as its log entry records it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitRecord {
    /// The asset slot.
    pub slot: String,
    /// The file.
    pub path: String,
    /// The SHA-256 of the version it replaced, kept in the blob cache.
    pub old_sha256: String,
    /// The SHA-256 of the version it wrote.
    pub new_sha256: String,
    /// The layers it flattened, bottom first.
    pub layers: Vec<String>,
}

impl WorkingCopy {
    /// A copy with no layers over the file version `base_sha256`.
    pub fn over(base_sha256: &str) -> Self {
        Self {
            base_sha256: base_sha256.to_owned(),
            ..Self::default()
        }
    }

    /// The copy as a view sees it.
    pub fn info(&self) -> WorkingInfo {
        WorkingInfo {
            base_sha256: self.base_sha256.clone(),
            layers: self.layers.iter().map(Layer::info).collect(),
            stale: self.stale,
        }
    }

    /// The position of the layer `id`.
    pub fn position(&self, id: &str) -> Option<usize> {
        self.layers.iter().position(|layer| layer.id == id)
    }
}

impl Layer {
    /// The layer as a view lists it.
    pub fn info(&self) -> LayerInfo {
        LayerInfo {
            id: self.id.clone(),
            kind: self.kind,
            actor: self.actor.clone(),
            visible: self.visible,
        }
    }
}

/// A payload's JSON, as the blob cache keeps it.
pub fn payload_bytes(payload: &Value) -> Vec<u8> {
    serde_json::to_vec(payload).expect("a JSON value always serializes")
}

/// The working copy file of `key`'s `slot` in the project at `root`; the
/// slot must be safe as a file name.
pub fn copy_path(root: &Path, key: &ItemKey, slot: &str) -> Result<PathBuf, StoreError> {
    let dir = root
        .join(crate::MARKER_DIR)
        .join(WORKING_DIR)
        .join(key.kind.as_str())
        .join(&key.id.0);
    match is_record_id(slot) {
        true => Ok(dir.join(slot).join(COPY_FILE)),
        false => Err(StoreError::Invalid {
            path: dir,
            message: format!("{slot:?} can't name a working copy's folder"),
        }),
    }
}

/// The working copy of `key`'s `slot` in the project at `root`; none for
/// a project not on disk.
pub fn load(root: Option<&Path>, key: &ItemKey, slot: &str) -> Result<Option<WorkingCopy>, StoreError> {
    let Some(root) = root else {
        return Ok(None);
    };
    let path = copy_path(root, key, slot)?;
    let Some(text) = files::read_if_exists(&path).map_err(io(&path))? else {
        return Ok(None);
    };
    serde_norway::from_str(&text)
        .map(Some)
        .map_err(|error| invalid(&path, &error))
}

/// Write the working copy of `key`'s `slot` in the project at `root`, or
/// remove it for `None`. A project not on disk keeps none.
pub fn save(
    root: Option<&Path>,
    key: &ItemKey,
    slot: &str,
    copy: Option<&WorkingCopy>,
) -> Result<(), StoreError> {
    let root = root.ok_or(StoreError::NotInitialized)?;
    let path = copy_path(root, key, slot)?;
    let Some(copy) = copy else {
        return match std::fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(io(&path)(error)),
            _ => {
                // The slot's folder goes too, when nothing else is in it.
                let _ignored = std::fs::remove_dir(path.parent().unwrap_or(root));
                Ok(())
            }
        };
    };
    ignore_local(&root.join(crate::MARKER_DIR))?;
    let text = serde_norway::to_string(copy).expect("a working copy always serializes");
    files::write_atomic(&path, text.as_bytes()).map_err(io(&path))
}

/// The bytes of the project file `path` in the project at `root`; `None`
/// when it is not there, or the project is not on disk.
pub fn read_file(root: Option<&Path>, path: &ProjectPath) -> Result<Option<Vec<u8>>, StoreError> {
    let Some(root) = root else {
        return Ok(None);
    };
    let full = root.join(path.as_str());
    match std::fs::read(&full) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(io(&full)(error)),
    }
}

/// Replace the project file `path` in the project at `root` with `bytes`,
/// atomically.
pub fn write_file(root: Option<&Path>, path: &ProjectPath, bytes: &[u8]) -> Result<(), StoreError> {
    let root = root.ok_or(StoreError::NotInitialized)?;
    let full = root.join(path.as_str());
    files::write_atomic(&full, bytes).map_err(io(&full))
}

#[cfg(test)]
mod tests;
