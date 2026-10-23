//! Items read in place: the items of a kind whose layout adopts what the
//! project already keeps (see [`crate::kind::adopt`]).
//!
//! Each is found where it is, every time it is read, so it is never out
//! of date with the files, and only the item asked for is looked for. A
//! file's bytes are hashed once per size and modification time, so reading
//! a crate again reads none of its unchanged sources. Its saved record, if
//! it has one, keeps its fields, links and history, and the parts recorded
//! for it whose files are still there besides the ones its globs find.
//! The files are the user's: removing such an item is refused.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

use leviath_core::mime::{BlobRef, MimeRegistry};
use pipeui_core::path::ProjectPath;

use super::{FsStateStore, ItemStore, StoreError};
use crate::ItemId;
use crate::item::{ItemRecord, PartRef};
use crate::kind::adopt::Adopted;
use crate::kind::{KindDef, KindId, Layout, project_registry};

/// The most bytes a file adopted in place may have to be read as a part:
/// a larger one (a long take, say) stays a project file the item does not
/// list, so reading the items never reads gigabytes.
pub const MAX_ADOPTED_BYTES: u64 = 16 * 1024 * 1024;

/// How many files' hashes are remembered before they are all forgotten.
const MAX_REMEMBERED: usize = 50_000;

/// A file as it was hashed: where, its size, when it last changed, and the
/// project's mime rows it was typed by.
type Stamp = (PathBuf, u64, Option<SystemTime>, String);

/// What each file hashed so far was found to be.
fn remembered() -> &'static Mutex<HashMap<Stamp, BlobRef>> {
    static HASHES: OnceLock<Mutex<HashMap<Stamp, BlobRef>>> = OnceLock::new();
    HASHES.get_or_init(Mutex::default)
}

/// A kind whose layout adopts items, ready to read them.
pub(super) struct Adopting {
    /// The project's root.
    root: PathBuf,
    /// The kind.
    kind: KindDef,
    /// Its layout, which adopts.
    layout: Layout,
    /// The file types it reads its files by.
    registry: MimeRegistry,
    /// The project's own mime rows, as text, so a change to them reads
    /// each file's type again.
    rows: String,
}

impl FsStateStore {
    /// `kind`, when it is one of the project's and its layout adopts
    /// items; `None` otherwise, before anything else is read.
    pub(super) fn adopting(&self, kind: &KindId) -> Result<Option<Adopting>, StoreError> {
        let def = self.load_kinds()?.into_iter().find(|def| def.id == *kind);
        let Some((kind, layout)) = def.and_then(|def| {
            let layout = def.layout.clone().filter(Layout::adopts)?;
            Some((def, layout))
        }) else {
            return Ok(None);
        };
        let rows = self.load_mime_rows()?;
        let builtin = MimeRegistry::builtin();
        let registry = project_registry(&builtin, &rows).unwrap_or(builtin);
        Ok(Some(Adopting {
            root: self.root.clone(),
            kind,
            layout,
            registry,
            rows: rows.to_string(),
        }))
    }
}

impl Adopting {
    /// Every item it adopts, with its files.
    pub(super) fn all(&self) -> Vec<ItemRecord> {
        let found = self.layout.discover_items(&self.root);
        found.into_iter().map(|found| self.record(found)).collect()
    }

    /// The item `id` it adopts, with its files; `None` when there is none.
    pub(super) fn one(&self, id: &ItemId) -> Option<ItemRecord> {
        let found = self.layout.discover_item(&self.root, &id.0)?;
        Some(self.record(found))
    }

    /// `found` as an item: each of its files of at most
    /// [`MAX_ADOPTED_BYTES`] that its slot takes.
    fn record(&self, found: Adopted) -> ItemRecord {
        let mut item = ItemRecord::new(self.kind.id.clone(), ItemId(found.id));
        for (slot, path) in found.parts {
            let accepts = self.kind.parts.iter().find(|own| own.name == slot);
            let part = self.part(&slot, path);
            let fits = |part: &PartRef| {
                accepts.is_none_or(|own| part.blob.mime_type.matches_any(&own.accepts))
            };
            item.parts.extend(part.filter(fits));
        }
        item
    }

    /// The part of `slot` whose file is `path`, hashed only when it changed
    /// since it last was; `None` when it is too big or can't be read.
    fn part(&self, slot: &str, path: ProjectPath) -> Option<PartRef> {
        let file = self.root.join(path.as_str());
        let meta = std::fs::metadata(&file)
            .ok()
            .filter(|meta| meta.len() <= MAX_ADOPTED_BYTES)?;
        let stamp = (file, meta.len(), meta.modified().ok(), self.rows.clone());
        let known = lock().get(&stamp).cloned();
        if let Some(blob) = known {
            return Some(PartRef {
                slot: slot.to_owned(),
                path,
                blob,
            });
        }
        let bytes = std::fs::read(&stamp.0).ok()?;
        let part = PartRef::detect(slot, path, bytes, &self.registry);
        remember(&mut lock(), MAX_REMEMBERED, stamp, part.blob.clone());
        Some(part)
    }
}

/// The remembered hashes, even after a panic elsewhere left them locked.
fn lock() -> std::sync::MutexGuard<'static, HashMap<Stamp, BlobRef>> {
    remembered()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Remember that the file at `stamp` is `blob`, forgetting everything
/// remembered first when `limit` files already are.
fn remember(hashes: &mut HashMap<Stamp, BlobRef>, limit: usize, stamp: Stamp, blob: BlobRef) {
    if hashes.len() >= limit {
        hashes.clear();
    }
    hashes.insert(stamp, blob);
}

/// `record`, an item's saved record, with the files `found` on disk now:
/// its fields, refs and history are the record's; its parts are the files
/// found, then those it recorded besides (a file attached by hand, one too
/// big to read in place) whose files are still in the project at `root`.
/// A record no longer found keeps its parts.
pub(super) fn in_place(root: &Path, record: ItemRecord, found: Option<ItemRecord>) -> ItemRecord {
    let Some(found) = found else {
        return record;
    };
    let mut parts = found.parts;
    let known: BTreeSet<ProjectPath> = parts.iter().map(|part| part.path.clone()).collect();
    let kept = record
        .parts
        .iter()
        .filter(|part| !known.contains(&part.path) && root.join(part.path.as_str()).is_file());
    parts.extend(kept.cloned());
    ItemRecord { parts, ..record }
}

/// Why the item `id`, adopted from the project's own files at `dir`, is
/// not removed: the files are the user's.
pub(super) fn not_removed(path: PathBuf, kind: &KindId, id: &ItemId, dir: &str) -> StoreError {
    let at = match dir {
        "" => "the project's root".to_owned(),
        dir => format!("{dir}/"),
    };
    StoreError::Invalid {
        path,
        message: format!(
            "{kind}/{} is read from the project's own files in {at}, which stay yours: move or \
             remove those files, or change the kind's discover, to remove it",
            id.0
        ),
    }
}

impl Adopting {
    /// The folder the item `id` it adopts is in, when it adopts one.
    pub(super) fn folder_of(&self, id: &ItemId) -> Option<String> {
        self.layout
            .discover_item(&self.root, &id.0)
            .map(|found| found.dir)
    }
}

#[cfg(test)]
mod tests;
