//! Kinds, items, the blob cache and mime rows on disk and in memory (see
//! [`super::ItemStore`]).
//!
//! Kinds are `kinds/<id>.toml` and items `items/<kind>/<id>.toml`, both
//! committed. The blob cache, `local/blobs/<sha256>`, is content
//! addressed: a blob is written once, under the hash of its bytes, and a
//! write whose bytes do not hash to the name it gives is refused.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use leviath_core::mime::{MimeRegistry, is_sha256_hex, sha256_hex};
use pipeui_core::path::ProjectPath;
use serde::de::DeserializeOwned;

use super::{
    BLOBS_DIR, FsStateStore, ITEMS_DIR, ItemStore, KINDS_DIR, MIME_TYPES_FILE, MemoryStateStore,
    StoreError, file_stem, invalid, io, is_record_id, list_files, panels,
};
use crate::files;
use crate::item::{ItemKey, ItemRecord, PartRef};
use crate::kind::{KindDef, KindId, Layout, project_registry};
use crate::{ItemId, MARKER_DIR};

/// A kind's or an item's file extension.
const RECORD_EXTENSION: &str = "toml";

/// The table in [`MIME_TYPES_FILE`] that holds the rows.
const MIME_TYPES_TABLE: &str = "mime_types";

/// Where the blob cache keeps the bytes whose SHA-256 is `sha256`,
/// relative to the project root; `None` when `sha256` is not a lowercase
/// hex SHA-256.
pub fn blob_path(sha256: &str) -> Option<ProjectPath> {
    is_sha256_hex(sha256)
        .then(|| ProjectPath::new(&format!("{MARKER_DIR}/{BLOBS_DIR}/{sha256}")).ok())
        .flatten()
}

/// Why `bytes` can't be kept under `sha256`, a checked hash, in the blob
/// cache at `path`: it is not theirs.
fn blob_problem(path: &Path, sha256: &str, bytes: &[u8]) -> Result<(), StoreError> {
    let actual = sha256_hex(bytes);
    if actual == sha256 {
        Ok(())
    } else {
        Err(StoreError::Invalid {
            path: path.to_path_buf(),
            message: format!("the bytes' SHA-256 is {actual}, not {sha256}"),
        })
    }
}

/// The blob cache's file for `sha256` in the state directory `dir`, or why
/// it has none.
fn blob_file(dir: &Path, sha256: &str) -> Result<PathBuf, StoreError> {
    let path = dir.join(BLOBS_DIR).join(sha256);
    if is_sha256_hex(sha256) {
        Ok(path)
    } else {
        Err(StoreError::Invalid {
            path,
            message: format!("{sha256:?} is not a lowercase hex SHA-256"),
        })
    }
}

/// Every TOML record in `dir` that parses as a `T`, with its file's name
/// (without `.toml`), by name. One that does not parse is skipped with a
/// warning naming it as a `what`.
fn read_records<T: DeserializeOwned>(
    dir: &Path,
    what: &str,
) -> Result<Vec<(String, T)>, StoreError> {
    let mut records = Vec::new();
    for path in list_files(dir, RECORD_EXTENSION)? {
        let text = std::fs::read_to_string(&path).map_err(io(&path))?;
        match toml::from_str::<T>(&text) {
            Ok(record) => records.push((file_stem(&path), record)),
            Err(error) => {
                let file = path.display();
                tracing::warn!(%file, %error, what, "skipped a record that does not parse");
            }
        }
    }
    Ok(records)
}

/// Whether the record `file`, named `name`, holds the record it is named
/// after, `holds`; a warning when it does not.
fn named_after(file: &Path, name: &str, holds: &str) -> bool {
    if name == holds {
        return true;
    }
    let file = file.display();
    tracing::warn!(%file, holds, "skipped a record whose file is named after another");
    false
}

/// The record `name` in `dir`.
fn record_file(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.{RECORD_EXTENSION}"))
}

/// Remove `path`; one that is not there is not an error.
fn remove(path: &Path) -> Result<(), StoreError> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(io(path)(error)),
        _ => Ok(()),
    }
}

impl FsStateStore {
    /// The folder of `kind`'s item records.
    fn items_dir(&self, kind: &KindId) -> PathBuf {
        self.dir().join(ITEMS_DIR).join(kind.as_str())
    }

    /// The record of the item `key`, refusing an id that could name a path
    /// outside its kind's folder.
    fn item_path(&self, key: &ItemKey) -> Result<PathBuf, StoreError> {
        let id = &key.id.0;
        let path = record_file(&self.items_dir(&key.kind), id);
        if is_record_id(id) {
            Ok(path)
        } else {
            Err(StoreError::Invalid {
                path,
                message: format!("{id:?} is not a valid item id"),
            })
        }
    }

    /// The file of the project kind `id`.
    fn kind_path(&self, id: &KindId) -> PathBuf {
        record_file(&self.file(KINDS_DIR), id.as_str())
    }

    /// The items of `kind` its layout adopts from the project, read in
    /// place (see [`crate::kind::adopt`]); none for a kind that adopts
    /// nothing, or that is not one of the project's.
    fn adopted(&self, kind: &KindId) -> Result<Vec<ItemRecord>, StoreError> {
        let def = self.load_kinds()?.into_iter().find(|def| def.id == *kind);
        let Some((def, layout)) = def.and_then(|def| {
            let layout = def.layout.clone().filter(Layout::adopts)?;
            Some((def, layout))
        }) else {
            return Ok(Vec::new());
        };
        let rows = self.load_mime_rows()?;
        let builtin = MimeRegistry::builtin();
        let registry = project_registry(&builtin, &rows).unwrap_or(builtin);
        Ok(adopted_records(&self.root, &def, &layout, &registry))
    }
}

/// The most bytes a file adopted in place may have to be read as a part:
/// a larger one (a long take, say) stays a project file the item does not
/// list, so reading the items never reads gigabytes.
pub const MAX_ADOPTED_BYTES: u64 = 16 * 1024 * 1024;

/// The items `layout` finds for `kind` in the project at `root`, each with
/// the files its slots take, of at most [`MAX_ADOPTED_BYTES`] each.
fn adopted_records(
    root: &Path,
    kind: &KindDef,
    layout: &Layout,
    registry: &MimeRegistry,
) -> Vec<ItemRecord> {
    let accepts = |slot: &str| {
        kind.parts
            .iter()
            .find(|own| own.name == slot)
            .map(|own| own.accepts.clone())
    };
    let mut items = Vec::new();
    for found in layout.discover_items(root) {
        let mut item = ItemRecord::new(kind.id.clone(), ItemId(found.id));
        for (slot, path) in found.parts {
            let file = root.join(path.as_str());
            let bytes = std::fs::metadata(&file)
                .ok()
                .filter(|meta| meta.len() <= MAX_ADOPTED_BYTES)
                .and_then(|_| std::fs::read(&file).ok());
            let Some(bytes) = bytes else {
                continue;
            };
            let part = PartRef::detect(&slot, path, bytes, registry);
            if accepts(&slot).is_none_or(|accepts| part.blob.mime_type.matches_any(&accepts)) {
                item.parts.push(part);
            }
        }
        items.push(item);
    }
    items
}

/// `record`, an item's saved record, with the files `found` in place as
/// its parts: its fields, refs and history are the record's, its files
/// what is on disk now. A record no longer found keeps its parts.
fn in_place(record: ItemRecord, found: Option<ItemRecord>) -> ItemRecord {
    match found {
        Some(found) => ItemRecord {
            parts: found.parts,
            ..record
        },
        None => record,
    }
}

impl ItemStore for FsStateStore {
    fn load_kinds(&self) -> Result<Vec<KindDef>, StoreError> {
        let dir = self.file(KINDS_DIR);
        let records = read_records::<KindDef>(&dir, "kind")?;
        Ok(records
            .into_iter()
            .filter(|(name, kind)| named_after(&record_file(&dir, name), name, kind.id.as_str()))
            .map(|(_, kind)| kind)
            .collect())
    }

    fn save_kind(&self, kind: &KindDef) -> Result<(), StoreError> {
        self.require()?;
        let path = self.kind_path(&kind.id);
        let text = toml::to_string_pretty(kind).map_err(|e| invalid(&path, &e))?;
        files::write_atomic(&path, text.as_bytes()).map_err(io(&path))
    }

    fn remove_kind(&self, id: &KindId) -> Result<(), StoreError> {
        self.require()?;
        remove(&self.kind_path(id))
    }

    fn load_item(&self, key: &ItemKey) -> Result<Option<ItemRecord>, StoreError> {
        let path = self.item_path(key)?;
        let record = match files::read_if_exists(&path).map_err(io(&path))? {
            Some(text) => Some(toml::from_str(&text).map_err(|e| invalid(&path, &e))?),
            None => None,
        };
        let adopted = self.adopted(&key.kind)?;
        let found = adopted.into_iter().find(|item| item.id == key.id);
        Ok(match (record, found) {
            (Some(record), found) => Some(in_place(record, found)),
            (None, found) => found,
        })
    }

    fn load_items(&self, kind: &KindId) -> Result<Vec<ItemRecord>, StoreError> {
        let dir = self.items_dir(kind);
        let records = read_records::<ItemRecord>(&dir, "item")?;
        let mut items: BTreeMap<ItemId, ItemRecord> = records
            .into_iter()
            .filter(|(name, item)| {
                let file = record_file(&dir, name);
                let holds = format!("{}/{}", item.kind, item.id.0);
                named_after(&file, &format!("{kind}/{name}"), &holds)
            })
            .map(|(_, item)| (item.id.clone(), item))
            .collect();
        for found in self.adopted(kind)? {
            let record = items.remove(&found.id);
            let item = match record {
                Some(record) => in_place(record, Some(found)),
                None => found,
            };
            items.insert(item.id.clone(), item);
        }
        Ok(items.into_values().collect())
    }

    fn load_all_items(&self) -> Result<Vec<ItemRecord>, StoreError> {
        let dir = self.file(ITEMS_DIR);
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries.flatten().collect(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(io(&dir)(error)),
        };
        let adopting = self
            .load_kinds()?
            .into_iter()
            .filter(|kind| kind.layout.as_ref().is_some_and(Layout::adopts));
        let mut kinds: Vec<KindId> = entries
            .iter()
            .filter(|entry| entry.path().is_dir())
            .filter_map(|entry| KindId::new(&entry.file_name().to_string_lossy()).ok())
            .chain(adopting.map(|kind| kind.id))
            .collect();
        kinds.sort();
        kinds.dedup();
        let mut items = Vec::new();
        for kind in &kinds {
            items.extend(self.load_items(kind)?);
        }
        Ok(items)
    }

    fn save_item(&self, item: &ItemRecord) -> Result<(), StoreError> {
        self.require()?;
        let path = self.item_path(&item.key())?;
        let text = toml::to_string_pretty(item).map_err(|e| invalid(&path, &e))?;
        files::write_atomic(&path, text.as_bytes()).map_err(io(&path))
    }

    fn remove_item(&self, key: &ItemKey) -> Result<(), StoreError> {
        self.require()?;
        remove(&self.item_path(key)?)
    }

    fn put_blob(&self, sha256: &str, bytes: &[u8]) -> Result<ProjectPath, StoreError> {
        self.require()?;
        let path = blob_file(&self.dir(), sha256)?;
        blob_problem(&path, sha256, bytes)?;
        panels::ignore_local(&self.dir())?;
        if !path.is_file() {
            files::write_atomic(&path, bytes).map_err(io(&path))?;
        }
        Ok(blob_path(sha256).expect("a checked SHA-256 names a project file"))
    }

    fn load_blob(&self, sha256: &str) -> Result<Option<Vec<u8>>, StoreError> {
        let path = blob_file(&self.dir(), sha256)?;
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(io(&path)(error)),
        };
        blob_problem(&path, sha256, &bytes)?;
        Ok(Some(bytes))
    }

    fn load_mime_rows(&self) -> Result<toml::Table, StoreError> {
        let path = self.file(MIME_TYPES_FILE);
        let Some(text) = files::read_if_exists(&path).map_err(io(&path))? else {
            return Ok(toml::Table::new());
        };
        let mut file: toml::Table = toml::from_str(&text).map_err(|e| invalid(&path, &e))?;
        match file.remove(MIME_TYPES_TABLE) {
            None => Ok(toml::Table::new()),
            Some(toml::Value::Table(rows)) => Ok(rows),
            Some(_) => Err(StoreError::Invalid {
                path,
                message: "[mime_types] must be a table of \"type/subtype\" rows".to_owned(),
            }),
        }
    }

    fn save_mime_rows(&self, rows: &toml::Table) -> Result<(), StoreError> {
        self.require()?;
        let path = self.file(MIME_TYPES_FILE);
        let mut file = toml::Table::new();
        file.insert(
            MIME_TYPES_TABLE.to_owned(),
            toml::Value::Table(rows.clone()),
        );
        // A table of TOML values always writes as TOML.
        let text = toml::to_string_pretty(&file).expect("a TOML table always serializes");
        files::write_atomic(&path, text.as_bytes()).map_err(io(&path))
    }
}

impl ItemStore for MemoryStateStore {
    fn load_kinds(&self) -> Result<Vec<KindDef>, StoreError> {
        Ok(self.with(|m| m.kinds.values().cloned().collect()))
    }
    fn save_kind(&self, kind: &KindDef) -> Result<(), StoreError> {
        self.with(|m| m.kinds.insert(kind.id.clone(), kind.clone()));
        Ok(())
    }
    fn remove_kind(&self, id: &KindId) -> Result<(), StoreError> {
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
    fn save_item(&self, item: &ItemRecord) -> Result<(), StoreError> {
        self.with(|m| m.items.insert(item.key(), item.clone()));
        Ok(())
    }
    fn remove_item(&self, key: &ItemKey) -> Result<(), StoreError> {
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
        Ok(self.with(|m| m.blobs.get(sha256).cloned()))
    }
    fn load_mime_rows(&self) -> Result<toml::Table, StoreError> {
        Ok(self.with(|m| m.mime_rows.clone()))
    }
    fn save_mime_rows(&self, rows: &toml::Table) -> Result<(), StoreError> {
        self.with(|m| m.mime_rows = rows.clone());
        Ok(())
    }
}

#[cfg(test)]
mod tests;
