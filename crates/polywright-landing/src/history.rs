//! The landing history: one record per task, of every file its landing
//! changed, with the file's contents before and after kept by hash.
//!
//! ```text
//! history/<task>.json   the record
//! blobs/<aa>/<sha256>   a file's contents, stored once however often seen
//! ```

use std::path::{Path, PathBuf};

use polywright_core::TaskId;
use polywright_core::clock::Timestamp;
use polywright_core::landing::{FileChange, LandError, LandRecord};
use serde::{Deserialize, Serialize};

use crate::layout::{BLOBS, HISTORY};
use crate::merge::fingerprint;
use crate::tree::{self, io};

/// What a task's landing changed, as it is kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Record {
    /// The task.
    pub(crate) task: TaskId,
    /// When it last landed something.
    pub(crate) at: Timestamp,
    /// Whether it has been undone.
    #[serde(default)]
    pub(crate) undone: bool,
    /// Each file it changed, once.
    #[serde(default)]
    pub(crate) files: Vec<Entry>,
}

/// One file a landing changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Entry {
    /// The file, relative to the project root.
    pub(crate) path: String,
    /// The hash of its contents before the task first changed it, or `None`
    /// when there was no such file.
    pub(crate) before: Option<String>,
    /// The hash of what the task's landing last left there, or `None` when
    /// it removed the file.
    pub(crate) after: Option<String>,
}

impl Record {
    /// A record for `task` with nothing in it yet.
    pub(crate) fn new(task: &TaskId) -> Self {
        Self {
            task: task.clone(),
            at: Timestamp::now(),
            undone: false,
            files: Vec::new(),
        }
    }

    /// Note that `path` went from the contents hashed `before` to those
    /// hashed `after`. A file noted before keeps its first `before`.
    pub(crate) fn note(&mut self, path: &str, before: Option<String>, after: Option<String>) {
        self.at = Timestamp::now();
        match self.files.iter_mut().find(|entry| entry.path == path) {
            Some(entry) => entry.after = after,
            None => self.files.push(Entry {
                path: path.to_string(),
                before,
                after,
            }),
        }
    }

    /// The record as History shows it: each file's change, by path. A file
    /// the task added and then removed again is left out.
    pub(crate) fn summary(&self) -> LandRecord {
        let mut files: Vec<FileChange> = self
            .files
            .iter()
            .filter_map(|entry| match (&entry.before, &entry.after) {
                (None, None) => None,
                (None, Some(_)) => Some(FileChange::Added(entry.path.clone())),
                (Some(_), None) => Some(FileChange::Deleted(entry.path.clone())),
                (Some(_), Some(_)) => Some(FileChange::Modified(entry.path.clone())),
            })
            .collect();
        files.sort_by(|a, b| changed_path(a).cmp(changed_path(b)));
        LandRecord {
            task: self.task.clone(),
            at: self.at,
            files,
            undone: self.undone,
        }
    }
}

/// The file a change is to.
pub(crate) fn changed_path(change: &FileChange) -> &str {
    match change {
        FileChange::Added(path) | FileChange::Modified(path) | FileChange::Deleted(path) => path,
    }
}

/// Where `task`'s record is kept under the landing folder `dir`.
fn record_file(dir: &Path, task: &TaskId) -> PathBuf {
    dir.join(HISTORY).join(format!("{}.json", task.0))
}

/// `task`'s record, or `None` when it has not landed anything.
pub(crate) fn load(dir: &Path, task: &TaskId) -> Result<Option<Record>, LandError> {
    let file = record_file(dir, task);
    let path = format!("{HISTORY}/{}.json", task.0);
    tree::read(&file, &path).and_then(|bytes| {
        bytes
            .map(|bytes| serde_json::from_slice(&bytes).map_err(|error| io("read", &path, error)))
            .transpose()
    })
}

/// Keep `record`, replacing what was kept for its task.
pub(crate) fn save(dir: &Path, record: &Record) -> Result<(), LandError> {
    let path = format!("{HISTORY}/{}.json", record.task.0);
    let json = serde_json::to_vec_pretty(record).unwrap_or_default();
    tree::write(&record_file(dir, &record.task), &json, None, &path)
}

/// Every record kept, newest first. A record that cannot be read is left
/// out, with a warning in the log.
pub(crate) fn all(dir: &Path) -> Result<Vec<Record>, LandError> {
    let folder = dir.join(HISTORY);
    let names: Vec<String> = match std::fs::read_dir(&folder) {
        Ok(entries) => entries
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".json") && !name.starts_with('.'))
            .collect(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(io("read", HISTORY, error)),
    };
    let mut records: Vec<Record> = names
        .iter()
        .filter_map(|name| {
            let path = format!("{HISTORY}/{name}");
            let read = tree::read(&folder.join(name), &path).and_then(|bytes| {
                serde_json::from_slice::<Record>(&bytes.unwrap_or_default())
                    .map_err(|error| io("read", &path, error))
            });
            read.map_err(|error| tracing::warn!(%error, "a landing record is unreadable"))
                .ok()
        })
        .collect();
    records.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| b.task.cmp(&a.task)));
    Ok(records)
}

/// Where the contents hashed `hash` are kept under the landing folder `dir`.
fn blob_file(dir: &Path, hash: &str) -> PathBuf {
    dir.join(BLOBS)
        .join(hash.get(..2).unwrap_or("00"))
        .join(hash)
}

/// Keep `bytes`, once, and return their hash.
pub(crate) fn keep(dir: &Path, bytes: &[u8]) -> Result<String, LandError> {
    let hash = fingerprint(bytes);
    let file = blob_file(dir, &hash);
    match file.is_file() {
        true => Ok(hash),
        false => tree::write(&file, bytes, None, &format!("{BLOBS}/{hash}")).map(|()| hash),
    }
}

/// Keep `bytes`, when there are any.
pub(crate) fn keep_some(dir: &Path, bytes: Option<&[u8]>) -> Result<Option<String>, LandError> {
    bytes.map(|bytes| keep(dir, bytes)).transpose()
}

/// The contents kept as `hash`, when there is a hash.
pub(crate) fn fetch(dir: &Path, hash: Option<&str>) -> Result<Option<Vec<u8>>, LandError> {
    hash.map(|hash| {
        let path = format!("{BLOBS}/{hash}");
        std::fs::read(blob_file(dir, hash)).map_err(|error| io("read", &path, error))
    })
    .transpose()
}

#[cfg(test)]
mod tests;
