//! Kinds, items, the blob cache and mime rows held in memory: for tests,
//! and for a session the user chose not to keep on disk.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

use panel_spec::path::ProjectPath;

use super::fs::{blob_file, blob_path, blob_problem};
use super::{ItemStore, StoreError, WriteToken};
use crate::MARKER_DIR;
use crate::item::{ItemKey, ItemRecord};
use crate::kind::{KindDef, KindId};

/// What a [`MemoryItems`] holds.
#[derive(Debug, Default)]
struct Held {
    /// The project's kinds.
    kinds: BTreeMap<KindId, KindDef>,
    /// Its items.
    items: BTreeMap<ItemKey, ItemRecord>,
    /// The blob cache.
    blobs: BTreeMap<String, Vec<u8>>,
    /// Its own mime rows.
    mime_rows: toml::Table,
}

/// Kinds, items, blobs and mime rows in memory. Empty by default.
#[derive(Debug, Default)]
pub struct MemoryItems {
    /// What it holds.
    held: Mutex<Held>,
}

impl MemoryItems {
    /// Run `f` on what it holds, even after a panic elsewhere left it
    /// locked.
    fn with<T>(&self, f: impl FnOnce(&mut Held) -> T) -> T {
        f(&mut self
            .held
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner))
    }
}

impl MemoryItems {
    /// A store holding `kinds`, `items` and `mime_rows`, and no blobs.
    pub(crate) fn seeded(
        kinds: Vec<KindDef>,
        items: Vec<ItemRecord>,
        mime_rows: toml::Table,
    ) -> Self {
        Self {
            held: Mutex::new(Held {
                kinds: kinds.into_iter().map(|k| (k.id.clone(), k)).collect(),
                items: items.into_iter().map(|i| (i.key(), i)).collect(),
                blobs: BTreeMap::new(),
                mime_rows,
            }),
        }
    }

    /// The blob kept under `sha256`, if any.
    pub(crate) fn blob(&self, sha256: &str) -> Option<Vec<u8>> {
        self.with(|m| m.blobs.get(sha256).cloned())
    }
}

impl ItemStore for MemoryItems {
    fn load_kinds(&self) -> Result<Vec<KindDef>, StoreError> {
        Ok(self.with(|m| m.kinds.values().cloned().collect()))
    }
    fn write_kind(&self, kind: &KindDef, _: WriteToken) -> Result<(), StoreError> {
        self.with(|m| m.kinds.insert(kind.id.clone(), kind.clone()));
        Ok(())
    }
    fn delete_kind(&self, id: &KindId, _: WriteToken) -> Result<(), StoreError> {
        self.with(|m| m.kinds.remove(id));
        Ok(())
    }
    fn load_item(&self, key: &ItemKey) -> Result<Option<ItemRecord>, StoreError> {
        Ok(self.with(|m| m.items.get(key).cloned()))
    }
    fn load_items(&self, kind: &KindId) -> Result<Vec<ItemRecord>, StoreError> {
        Ok(self.with(|m| {
            m.items
                .values()
                .filter(|item| item.kind == *kind)
                .cloned()
                .collect()
        }))
    }
    fn load_all_items(&self) -> Result<Vec<ItemRecord>, StoreError> {
        Ok(self.with(|m| m.items.values().cloned().collect()))
    }
    fn write_item(&self, item: &ItemRecord, _: WriteToken) -> Result<(), StoreError> {
        self.with(|m| m.items.insert(item.key(), item.clone()));
        Ok(())
    }
    fn delete_item(&self, key: &ItemKey, _: WriteToken) -> Result<(), StoreError> {
        self.with(|m| m.items.remove(key));
        Ok(())
    }
    fn put_blob(&self, sha256: &str, bytes: &[u8]) -> Result<ProjectPath, StoreError> {
        let path = blob_file(Path::new(MARKER_DIR), sha256)?;
        blob_problem(&path, sha256, bytes)?;
        self.with(|m| m.blobs.insert(sha256.to_owned(), bytes.to_vec()));
        Ok(blob_path(sha256).expect("a checked SHA-256 names a project file"))
    }
    fn load_blob(&self, sha256: &str) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.blob(sha256))
    }
    fn load_mime_rows(&self) -> Result<toml::Table, StoreError> {
        Ok(self.with(|m| m.mime_rows.clone()))
    }
    fn save_mime_rows(&self, rows: &toml::Table) -> Result<(), StoreError> {
        self.with(|m| m.mime_rows = rows.clone());
        Ok(())
    }
}
