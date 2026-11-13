//! The project's own files, read as items of the core `file` kind: the
//! item `file/<path>` is the file at that project path, its `content`
//! part the file itself, typed by what its bytes and name say (a `.gd`
//! script is text, a `.png` a picture), never `*/*`.
//!
//! Only what git would keep is a file item: a walk the way git sees the
//! project ([`polywright_context::walk::project_walk`]: its ignore files,
//! no hidden files, no tool or build folders). Listing walks and looks at
//! each file's size and time, reading a file only when that changed since
//! it was last described ([`Files`] keeps each description by that
//! stamp), and stops at [`MAX_FILES`]. A file over [`MAX_PART_BYTES`] has
//! no part, only its size. One file loaded on its own also carries its
//! text, when it is text, in its `text` field (the start of it past
//! [`MAX_TEXT_BYTES`]), so a text view shows it.

use std::collections::{HashMap, HashSet};
use std::fs::Metadata;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use chrono::{DateTime, Utc};
use leviath_core::mime::MimeRegistry;
use panel_spec::path::ProjectPath;
use polywright_context::walk::{project_walk, relative};
use serde_json::json;

use super::{ItemRecord, PartRef};
use crate::ItemId;
use crate::kind::{self, KindId};
use crate::project_file::{self, FileContent, Stamp};

/// The most files a listing holds.
pub const MAX_FILES: usize = 2_000;
/// The largest file described as a part, in bytes; a larger one is listed
/// with its size only.
pub const MAX_PART_BYTES: u64 = 16 * 1024 * 1024;
/// The most of a text file's text one loaded on its own carries, in bytes.
pub const MAX_TEXT_BYTES: usize = polywright_context::store::MAX_FILE_TEXT_BYTES;
/// How many folders deep a listing walks.
pub const MAX_DEPTH: usize = 12;

/// The project's files as items, each file's part kept by its stamp so a
/// file is read again only when it changed.
#[derive(Debug, Default)]
pub struct Files {
    /// Each file's part as last described, with the stamp it had then.
    parts: Mutex<HashMap<String, (Stamp, Option<PartRef>)>>,
}

impl Files {
    /// The files of the project at `root` git would keep, as items, in
    /// walk order, at most [`MAX_FILES`]. A file whose name can't be a
    /// project path (`c:d.txt`) is left out.
    pub fn list(&self, root: &Path, registry: &MimeRegistry) -> Vec<ItemRecord> {
        let walk = project_walk(root, Some(MAX_DEPTH), Box::new(|_| true));
        let files: Vec<(ProjectPath, Metadata)> = walk
            .flatten()
            .filter_map(|entry| {
                let path = ProjectPath::new(&relative(root, entry.path())).ok();
                path.zip(entry.metadata().ok())
            })
            .filter(|(_, metadata)| metadata.is_file())
            .take(MAX_FILES)
            .collect();
        let listed: HashSet<&str> = files.iter().map(|(path, _)| path.as_str()).collect();
        let mut kept = self.parts.lock().unwrap_or_else(PoisonError::into_inner);
        kept.retain(|path, _| listed.contains(path.as_str()));
        drop(kept);
        files
            .iter()
            .map(|(path, metadata)| self.record(root, registry, path, metadata))
            .collect()
    }

    /// The file at `path` in the project at `root`, as an item with its
    /// text when it is text; `None` when it is not a file git would keep
    /// (ignored, hidden, in a tool's folder) or not there.
    pub fn load(&self, root: &Path, registry: &MimeRegistry, path: &str) -> Option<ItemRecord> {
        let named = ProjectPath::new(path).ok().filter(|_| kept(root, path));
        let metadata = named
            .as_ref()
            .and_then(|_| std::fs::metadata(root.join(path)).ok());
        let opened = metadata
            .as_ref()
            .and_then(|_| project_file::read(root, path).ok());
        let ((named, metadata), opened) = named.zip(metadata).zip(opened)?;
        let mut record = self.record(root, registry, &named, &metadata);
        let text = match opened.content {
            FileContent::Text(text) if text.len() <= MAX_TEXT_BYTES => Some((text, false)),
            FileContent::Text(text) => Some((cut(&text), true)),
            FileContent::TooLarge { head, .. } => Some((cut(&head), true)),
            FileContent::Binary { .. } | FileContent::Media { .. } | FileContent::Missing => None,
        };
        if let Some((text, truncated)) = text {
            record.fields.insert("text".to_owned(), json!(text));
            if truncated {
                record.fields.insert("truncated".to_owned(), json!(true));
            }
        }
        Some(record)
    }

    /// The file at `path`, whose `metadata` was just read, as an item, its
    /// part described anew only when its stamp moved.
    fn record(
        &self,
        root: &Path,
        registry: &MimeRegistry,
        path: &ProjectPath,
        metadata: &Metadata,
    ) -> ItemRecord {
        let size = metadata.len();
        let stamp: Stamp = Some((metadata.modified().ok(), size));
        let mut kept = self.parts.lock().unwrap_or_else(PoisonError::into_inner);
        let part = match kept.get(path.as_str()) {
            Some((known, part)) if *known == stamp => part.clone(),
            _ => {
                let part = (size <= MAX_PART_BYTES)
                    .then(|| std::fs::read(root.join(path.as_str())).ok())
                    .flatten()
                    .map(|bytes| PartRef::detect("content", path.clone(), bytes, registry));
                kept.insert(path.to_string(), (stamp, part.clone()));
                part
            }
        };
        drop(kept);
        let kind = KindId::new(kind::FILE).expect("the core file kind's id is a kind id");
        let mut record = ItemRecord::new(kind, ItemId(path.to_string()));
        let fields = json!({
            "path": path.as_str(),
            "name": path.file_name(),
            "size": size,
        });
        record.fields = fields.as_object().cloned().unwrap_or_default();
        record.updated = metadata.modified().ok().map(DateTime::<Utc>::from);
        record.parts.extend(part);
        record
    }
}

/// At most [`MAX_TEXT_BYTES`] of `text`, cut at a character.
fn cut(text: &str) -> String {
    let mut end = MAX_TEXT_BYTES.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.get(..end).unwrap_or_default().to_owned()
}

/// Whether `path` is a file of the project at `root` git would keep: a
/// walk down the folders that hold it, and only those, reaches it.
pub fn kept(root: &Path, path: &str) -> bool {
    if ProjectPath::new(path).is_err() {
        return false;
    }
    let depth = path.split('/').count();
    let target = path.to_owned();
    let into = Box::new(move |folder: &str| target.starts_with(&format!("{folder}/")));
    project_walk(root, Some(depth), into)
        .flatten()
        .any(|entry| {
            entry.file_type().is_some_and(|kind| kind.is_file())
                && relative(root, entry.path()) == path
        })
}

#[cfg(test)]
mod tests;
