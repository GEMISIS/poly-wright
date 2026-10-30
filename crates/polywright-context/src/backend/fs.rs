//! Kinds, items, the blob cache and mime rows on disk (see
//! [`super::ItemStore`]).
//!
//! Kinds are `kinds/<id>.yaml` and items `items/<kind>/<id>.yaml`, both
//! committed, each replaced whole and atomically (a temporary file, then a
//! rename). The blob cache, `local/blobs/<sha256>`, is content
//! addressed: a blob is written once, under the hash of its bytes, and a
//! write whose bytes do not hash to the name it gives is refused.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use leviath_core::mime::{is_sha256_hex, sha256_hex};
use panel_spec::path::ProjectPath;
use panel_spec::yaml;
use serde::de::DeserializeOwned;

use super::{
    BLOBS_DIR, ITEMS_DIR, ItemStore, KINDS_DIR, MIME_TYPES_FILE, RECORD_EXTENSION, StoreError,
    WriteToken, adopted, file_stem, ignore_local, invalid, io, is_record_id, list_files,
};
use crate::MARKER_DIR;
use crate::files;
use crate::ids::ItemId;
use crate::item::{ItemKey, ItemRecord};
use crate::kind::{KindDef, KindId, Layout, lint};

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
pub(super) fn blob_problem(path: &Path, sha256: &str, bytes: &[u8]) -> Result<(), StoreError> {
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
pub(super) fn blob_file(dir: &Path, sha256: &str) -> Result<PathBuf, StoreError> {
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

/// Every YAML record in `dir` that parses as a `T`, with its file's name
/// (without `.yaml`), by name. One that does not parse is skipped with a
/// warning naming it as a `what`.
fn read_records<T: DeserializeOwned>(
    dir: &Path,
    what: &str,
) -> Result<Vec<(String, T)>, StoreError> {
    let mut records = Vec::new();
    for path in list_files(dir, RECORD_EXTENSION)? {
        let text = std::fs::read_to_string(&path).map_err(io(&path))?;
        match yaml::from_yaml::<T>(&text) {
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

/// A project's kinds, items, blob cache and mime rows, in its
/// `.polywright/` folder. Nothing is written until that folder exists.
#[derive(Debug, Clone)]
pub struct FsItems {
    /// The project's root.
    pub(super) root: PathBuf,
}

impl FsItems {
    /// The store for the project at `root`.
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
        }
    }

    /// The `.polywright/` directory.
    pub fn dir(&self) -> PathBuf {
        self.root.join(MARKER_DIR)
    }

    /// The file `name` in the state directory.
    fn file(&self, name: &str) -> PathBuf {
        self.dir().join(name)
    }

    /// [`StoreError::NotInitialized`] until the user agreed to keep state
    /// here.
    fn require(&self) -> Result<(), StoreError> {
        match self.dir().is_dir() {
            true => Ok(()),
            false => Err(StoreError::NotInitialized),
        }
    }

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
}

impl ItemStore for FsItems {
    fn load_kinds(&self) -> Result<Vec<KindDef>, StoreError> {
        let dir = self.file(KINDS_DIR);
        let records = read_records::<KindDef>(&dir, "kind")?;
        Ok(records
            .into_iter()
            .filter(|(name, kind)| named_after(&record_file(&dir, name), name, kind.id.as_str()))
            .map(|(name, mut kind)| {
                // A kind written before fields carried an order is ordered
                // as its file lists them, or naturally when that says nothing.
                let text = std::fs::read_to_string(record_file(&dir, &name)).unwrap_or_default();
                lint::order_fields(&mut kind, &lint::file_order(&text));
                // And a choice its description spells out is a dropdown, but
                // only when every value its items hold is one of the choices.
                // The items are read only for a kind that spells one out.
                let items = std::cell::OnceCell::new();
                let fits = |field: &str, options: &[String]| {
                    let items = items.get_or_init(|| {
                        read_records::<ItemRecord>(&self.items_dir(&kind.id), "item")
                    });
                    items.as_ref().is_ok_and(|items| {
                        items.iter().all(|(_, item)| {
                            item.fields.get(field).is_none_or(|value| {
                                value.is_null()
                                    || value
                                        .as_str()
                                        .is_some_and(|v| options.iter().any(|o| o == v))
                            })
                        })
                    })
                };
                lint::lint_stored(&kind, &fits).def
            })
            .collect())
    }

    fn load_kind_record(&self, id: &KindId) -> Result<Option<KindDef>, StoreError> {
        let path = self.kind_path(id);
        match files::read_if_exists(&path).map_err(io(&path))? {
            Some(text) => yaml::from_yaml(&text)
                .map(Some)
                .map_err(|e| invalid(&path, &e)),
            None => Ok(None),
        }
    }

    fn write_kind(&self, kind: &KindDef, _: WriteToken) -> Result<(), StoreError> {
        self.require()?;
        let path = self.kind_path(&kind.id);
        let text = yaml::to_yaml(kind);
        files::write_atomic(&path, text.as_bytes()).map_err(io(&path))
    }

    fn delete_kind(&self, id: &KindId, _: WriteToken) -> Result<(), StoreError> {
        self.require()?;
        remove(&self.kind_path(id))
    }

    fn load_item(&self, key: &ItemKey) -> Result<Option<ItemRecord>, StoreError> {
        let path = self.item_path(key)?;
        let record = match files::read_if_exists(&path).map_err(io(&path))? {
            Some(text) => Some(yaml::from_yaml(&text).map_err(|e| invalid(&path, &e))?),
            None => None,
        };
        let adopting = self.adopting(&key.kind)?;
        let found = adopting.and_then(|adopting| adopting.one(&key.id));
        Ok(match (record, found) {
            (Some(record), found) => Some(adopted::in_place(&self.root, record, found)),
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
        let adopted = self.adopting(kind)?.map(|adopting| adopting.all());
        for found in adopted.into_iter().flatten() {
            let record = items.remove(&found.id);
            let item = match record {
                Some(record) => adopted::in_place(&self.root, record, Some(found)),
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

    fn write_item(&self, item: &ItemRecord, _: WriteToken) -> Result<(), StoreError> {
        self.require()?;
        let path = self.item_path(&item.key())?;
        let text = yaml::to_yaml(item);
        files::write_atomic(&path, text.as_bytes()).map_err(io(&path))
    }

    fn delete_item(&self, key: &ItemKey, _: WriteToken) -> Result<(), StoreError> {
        self.require()?;
        let path = self.item_path(key)?;
        // An item read from the project's own files would only be found
        // again: its files are the user's to remove.
        let adopting = self.adopting(&key.kind)?;
        if let Some(dir) = adopting.and_then(|adopting| adopting.folder_of(&key.id)) {
            return Err(adopted::not_removed(path, &key.kind, &key.id, &dir));
        }
        remove(&path)
    }

    fn put_blob(&self, sha256: &str, bytes: &[u8]) -> Result<ProjectPath, StoreError> {
        self.require()?;
        let path = blob_file(&self.dir(), sha256)?;
        blob_problem(&path, sha256, bytes)?;
        ignore_local(&self.dir())?;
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

    fn project_root(&self) -> Option<PathBuf> {
        Some(self.root.clone())
    }
}

#[cfg(test)]
mod tests;
