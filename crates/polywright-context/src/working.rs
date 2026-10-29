//! Working copies: edits staged over an item's asset file, which stays
//! untouched until they are committed.
//!
//! A part's working copy is an ordered stack of edit layers (brush
//! strokes, placed images, masks, transforms; see [`panel_spec::raster`]
//! for what each holds and does), each made by someone, shown or hidden,
//! over the file version it was started on (its base). Panels render the
//! [composite](crate::Store::composite), the base with the visible layers
//! on top, computed by [`panel_spec::raster::composite`], the same function
//! the canvas uses, so a commit saves exactly what the canvas showed.
//! Agents read the composite or the [layer stack](crate::Store::layers).
//! [`Mutation::CommitAsset`] flattens the visible layers into a new file
//! version (the old bytes go to the blob cache, so the commit can be
//! undone), resets the base, and keeps the hidden layers. When the file
//! changes under a copy, the copy is stale and a commit is held for the
//! conflict resolver.
//!
//! ```text
//! .polywright/local/working/<kind>/<id>/<slot>/copy.yaml
//! .polywright/local/blobs/<sha256>   each image layer's picture, and
//!                                    every file version a commit replaced
//! ```
//!
//! `copy.yaml` holds the base's SHA-256, the stale flag, a revision that
//! every write bumps (so undo can tell a copy changed since), and the
//! layers in order: id, kind, actor, visible and payload. An image layer's
//! payload names its picture by SHA-256 (`{"blob": .., "x", "y",
//! "region"}`); a writer may give the picture as `{"base64": ..}`
//! instead, which the store moves to the blob cache. Working copies belong
//! to this machine (`local/` is not committed).
//!
//! [`Mutation::CommitAsset`]: panel_spec::slice::Mutation::CommitAsset

use std::path::{Path, PathBuf};

use panel_spec::path::ProjectPath;
use panel_spec::raster::Raster;
use panel_spec::slice::{LayerInfo, WorkingInfo};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::backend::{StoreError, ignore_local, invalid, io, is_record_id};
use crate::files;
use crate::item::{ItemKey, ItemRecord, PartRef};

/// The working copies' directory in `.polywright/`, on this machine only.
pub const WORKING_DIR: &str = "local/working";
/// A working copy's file in its slot's folder.
pub const COPY_FILE: &str = "copy.yaml";

/// One part's working copy.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkingCopy {
    /// The SHA-256 of the file version the layers sit on.
    pub base_sha256: String,
    /// Whether the file changed under it since.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stale: bool,
    /// One more on every write, so undo can tell it changed since.
    #[serde(default)]
    pub rev: u64,
    /// Its layers, bottom first, payloads and all.
    #[serde(default)]
    pub layers: Vec<LayerInfo>,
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
            base_sha256: Some(self.base_sha256.clone()),
            layers: self.layers.clone(),
            stale: self.stale,
        }
    }

    /// The position of the layer `id`.
    pub fn position(&self, id: &str) -> Option<usize> {
        self.layers.iter().position(|layer| layer.id == id)
    }
}

/// The SHA-256 an image layer's payload names its picture by.
pub fn picture_sha256(layer: &LayerInfo) -> Option<&str> {
    layer.payload.get("blob").and_then(Value::as_str)
}

/// The file a working copy of `record`'s `slot` sits on: its picture, as
/// a commit finds it ([`crate::kind::animation::files::picture_part`]),
/// so a slot whose first file is a frame index (live run 9's sprites) is
/// judged by its sheet, never the index. `root` is the project's.
pub fn copy_file(root: Option<&Path>, record: &ItemRecord, slot: &str) -> Option<PartRef> {
    let at = crate::kind::animation::files::picture_part(root, record, slot, "image/")?;
    record.parts.get(at).cloned()
}

/// `bytes`, decoded as a picture.
pub fn decode(bytes: &[u8]) -> Result<Raster, String> {
    let picture = image::load_from_memory(bytes)
        .map_err(|error| format!("not a picture the store reads: {error}"))?
        .to_rgba8();
    let (width, height) = picture.dimensions();
    Ok(Raster::from_rgba(width, height, picture.as_raw())
        .expect("a decoded picture's bytes fit it"))
}

/// `picture` encoded as `like` was (PNG when `like` is not a picture the
/// store writes): what a commit writes to the file.
pub fn encode(picture: &Raster, like: &[u8]) -> Vec<u8> {
    let format = image::guess_format(like).unwrap_or(image::ImageFormat::Png);
    let pixels = image::RgbaImage::from_raw(picture.width, picture.height, picture.rgba())
        .expect("a raster's bytes fit it");
    let whole = image::DynamicImage::ImageRgba8(pixels);
    let written = match format {
        image::ImageFormat::Jpeg => image::DynamicImage::ImageRgb8(whole.to_rgb8()),
        _ => whole,
    };
    let mut out = std::io::Cursor::new(Vec::new());
    if written.write_to(&mut out, format).is_err() {
        out = std::io::Cursor::new(Vec::new());
        written
            .write_to(&mut out, image::ImageFormat::Png)
            .expect("a picture always encodes as PNG in memory");
    }
    out.into_inner()
}

/// The working copy file of `key`'s `slot` in the project at `root`; the
/// slot must be safe as a file name.
pub fn copy_path(root: &Path, key: &ItemKey, slot: &str) -> Result<PathBuf, StoreError> {
    let dir = root
        .join(crate::MARKER_DIR)
        .join(WORKING_DIR)
        .join(key.kind.as_str())
        .join(&key.id.0);
    // The `n`th file of a slot that holds many has its copy in a folder
    // of its own inside the slot's.
    let (named, place) = panel_spec::slice::split_slot(slot);
    let folder = match place {
        Some(n) => dir.join(named).join(n.to_string()),
        None => dir.join(slot),
    };
    match is_record_id(named) {
        true => Ok(folder.join(COPY_FILE)),
        false => Err(StoreError::Invalid {
            path: dir,
            message: format!("{slot:?} can't name a working copy's folder"),
        }),
    }
}

/// The working copy of `key`'s `slot` in the project at `root`; none for
/// a project not on disk.
pub fn load(
    root: Option<&Path>,
    key: &ItemKey,
    slot: &str,
) -> Result<Option<WorkingCopy>, StoreError> {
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
                let _ignored = std::fs::remove_dir(path.with_file_name(""));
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
    let full = inside(root, path)?;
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
    let full = inside(root, path)?;
    files::write_atomic(&full, bytes).map_err(io(&full))
}

/// Remove the project file `path` in the project at `root`; one that is
/// not there is not an error.
pub fn remove_file(root: Option<&Path>, path: &ProjectPath) -> Result<(), StoreError> {
    let root = root.ok_or(StoreError::NotInitialized)?;
    let full = inside(root, path)?;
    match std::fs::remove_file(&full) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(io(&full)(error)),
        _ => Ok(()),
    }
}

/// The project file `path` in the project at `root`, refused when a link
/// on the way (a folder or the file itself) leads outside the project: a
/// [`ProjectPath`] is checked by its spelling only.
pub fn inside(root: &Path, path: &ProjectPath) -> Result<PathBuf, StoreError> {
    let full = root.join(path.as_str());
    let base = std::fs::canonicalize(root).map_err(io(root))?;
    // The deepest part of the path that is there, links followed.
    let reached = full
        .ancestors()
        .find_map(|at| std::fs::canonicalize(at).ok());
    match reached.is_some_and(|at| at.starts_with(&base)) {
        true => Ok(full),
        false => Err(StoreError::Invalid {
            message: format!("{path} leads outside the project"),
            path: full,
        }),
    }
}

#[cfg(test)]
pub(crate) mod tests;
