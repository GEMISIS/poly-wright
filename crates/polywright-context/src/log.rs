//! The mutation log: every applied change, in order, with what undoes it.
//!
//! A project on disk keeps it in `.polywright/local/log/<yyyy-mm>.jsonl`,
//! one JSON [`Entry`] per line, appended and never rewritten; it is this
//! machine's (`local/` is not committed). Each entry has a `seq`, one more
//! than the last, across months. A [`MutationEntry`] holds the change, who
//! made it and from where, the items and kinds it touched with their
//! versions after it, and its `inverse`: each touched record as it was
//! before, so [`crate::Store::undo`] can put it back exactly. A
//! [`LandedEntry`] records a task's landing, which the Lander undoes
//! ([`LandingUndo`]). [`Log::query`] reads it for a log binding or the
//! History timeline, newest first.
//!
//! Writers in other processes (the context MCP server) append to the same
//! files; each append reads the newest file's last `seq` first, so entries
//! from two processes stay in order as long as they do not append at the
//! same instant.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use chrono::{DateTime, Utc};
use panel_spec::slice::{Actor, LogEntry, Mutation, Origin};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::backend::{LOG_DIR, StoreError, io, list_files};
use crate::files;
use crate::item::ItemRecord;
use crate::kind::KindDef;
use crate::working::{CommitRecord, WorkingCopy};

/// A log file's extension.
const LOG_EXTENSION: &str = "jsonl";

/// A record as it was before a change, which undoing the change puts back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Prior {
    /// An item's record; `None` when it did not exist.
    Item {
        /// The item, `kind/id`.
        key: String,
        /// Its record before.
        record: Option<Box<ItemRecord>>,
    },
    /// A project kind; `None` when it did not exist.
    Kind {
        /// The kind's id.
        id: String,
        /// Its definition before.
        def: Option<Box<KindDef>>,
        /// The SHA-256 of its definition after (of nothing, when removed),
        /// so undo can tell it changed since; `None` in entries logged
        /// before it was kept.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after_sha256: Option<String>,
    },
    /// An item's working copy of an asset slot; `None` when it had none.
    Working {
        /// The item, `kind/id`.
        key: String,
        /// The asset slot.
        slot: String,
        /// The copy before.
        copy: Option<Box<WorkingCopy>>,
        /// The copy's revision after (`None` when removed), so undo can
        /// tell it changed since.
        after_rev: Option<u64>,
    },
    /// A project file's bytes, kept in the blob cache.
    File {
        /// The file.
        path: String,
        /// The SHA-256 of its bytes before, in the blob cache.
        sha256: String,
        /// The SHA-256 of its bytes after; empty when it was removed.
        after_sha256: String,
        /// Whether it was there before; undo removes one that was not.
        #[serde(default = "existed", skip_serializing_if = "is_true")]
        existed: bool,
    },
}

/// A file a [`Prior::File`] logged before it said whether it existed did.
fn existed() -> bool {
    true
}

/// Whether `flag` is set, so a file that existed says nothing of it.
fn is_true(flag: &bool) -> bool {
    *flag
}

impl Prior {
    /// The record the item `key` had, when this is that item's and it
    /// existed.
    pub fn item(&self, key: &str) -> Option<&ItemRecord> {
        match self {
            Prior::Item { key: own, record } if own == key => record.as_deref(),
            Prior::Item { .. }
            | Prior::Kind { .. }
            | Prior::Working { .. }
            | Prior::File { .. } => None,
        }
    }
}

/// One applied change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MutationEntry {
    /// Its place in the log.
    pub seq: u64,
    /// When it was applied.
    pub at: DateTime<Utc>,
    /// Who made it.
    pub actor: Actor,
    /// From where.
    pub origin: Origin,
    /// The change.
    pub mutation: Mutation,
    /// For a whole record saved at once, each change it made, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<Mutation>,
    /// For a committed working copy: the file, its old and new SHA-256
    /// (the old bytes are in the blob cache) and the layers flattened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<CommitRecord>,
    /// Every record it touched, as it was before.
    pub inverse: Vec<Prior>,
    /// The items it touched, by `kind/id`.
    pub keys: Vec<String>,
    /// The kinds it touched.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kinds: Vec<String>,
    /// Each touched item's version after it (absent for one it removed).
    pub after_versions: BTreeMap<String, u64>,
}

/// A task's changes to the project's files, landed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LandedEntry {
    /// Its place in the log.
    pub seq: u64,
    /// When it landed.
    pub at: DateTime<Utc>,
    /// Who landed it.
    pub actor: Actor,
    /// The task.
    pub task: String,
    /// The Lander's record of it, as the Lander keeps it.
    pub lander_record: Value,
}

/// A landing, undone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LandingUndoneEntry {
    /// Its place in the log.
    pub seq: u64,
    /// When it was undone.
    pub at: DateTime<Utc>,
    /// Who undid it.
    pub actor: Actor,
    /// The [`LandedEntry`] undone.
    pub of: u64,
}

/// One line of the log.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "entry", rename_all = "snake_case")]
pub enum Entry {
    /// A change to kinds or items.
    Mutation(Box<MutationEntry>),
    /// A task landed.
    Landed(LandedEntry),
    /// A landing was undone.
    LandingUndone(LandingUndoneEntry),
}

impl Entry {
    /// Its place in the log.
    pub fn seq(&self) -> u64 {
        match self {
            Entry::Mutation(entry) => entry.seq,
            Entry::Landed(entry) => entry.seq,
            Entry::LandingUndone(entry) => entry.seq,
        }
    }

    /// When it happened.
    pub fn at(&self) -> DateTime<Utc> {
        match self {
            Entry::Mutation(entry) => entry.at,
            Entry::Landed(entry) => entry.at,
            Entry::LandingUndone(entry) => entry.at,
        }
    }

    /// Who did it.
    pub fn actor(&self) -> &Actor {
        match self {
            Entry::Mutation(entry) => &entry.actor,
            Entry::Landed(entry) => &entry.actor,
            Entry::LandingUndone(entry) => &entry.actor,
        }
    }

    /// The items it touched.
    pub fn keys(&self) -> &[String] {
        match self {
            Entry::Mutation(entry) => &entry.keys,
            Entry::Landed(_) | Entry::LandingUndone(_) => &[],
        }
    }

    /// The entry as a log binding shows it; `None` for a landing, which is
    /// not a mutation (History shows those from the [`Entry`] itself).
    pub fn as_slice_entry(&self) -> Option<LogEntry> {
        match self {
            Entry::Mutation(entry) => Some(LogEntry {
                seq: entry.seq,
                at: entry.at.to_rfc3339(),
                actor: entry.actor.clone(),
                origin: entry.origin.clone(),
                mutation: entry.mutation.clone(),
            }),
            Entry::Landed(_) | Entry::LandingUndone(_) => None,
        }
    }
}

/// What undoes a task's landing: the Lander, which the host hands the
/// store ([`crate::Store::set_landing_undo`]).
pub trait LandingUndo: Send + Sync {
    /// Undo the landing of `task` that the Lander recorded as `record`;
    /// the message says why not.
    fn undo_landing(&self, task: &str, record: &Value) -> Result<(), String>;
}

/// Which entries a query wants. Every part narrows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogQuery {
    /// Only entries touching this item (`kind/id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    /// Only entries touching items of this kind, or the kind itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Only entries by this actor: `user`, `external`, `system`, or an
    /// agent's id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
    /// Only entries after this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<u64>,
    /// At most this many, newest first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
}

impl LogQuery {
    /// Whether `entry` is one it wants.
    pub fn matches(&self, entry: &Entry) -> bool {
        let item = self
            .item
            .as_ref()
            .is_none_or(|item| entry.keys().contains(item));
        let kind = self.kind.as_ref().is_none_or(|kind| match entry {
            Entry::Mutation(entry) => {
                entry.kinds.contains(kind)
                    || entry
                        .keys
                        .iter()
                        .any(|key| key.split_once('/').is_some_and(|(k, _)| k == kind))
            }
            Entry::Landed(_) | Entry::LandingUndone(_) => false,
        });
        let actor = self
            .actor
            .as_ref()
            .is_none_or(|actor| actor_name(entry.actor()) == *actor);
        let after = self.after.is_none_or(|after| entry.seq() > after);
        item && kind && actor && after
    }
}

/// How a query names `actor`: `user`, `external`, `system`, or an agent's
/// id.
pub fn actor_name(actor: &Actor) -> String {
    match actor {
        Actor::User => "user".to_owned(),
        Actor::Agent { id, .. } => id.clone(),
        Actor::External => "external".to_owned(),
        Actor::System => "system".to_owned(),
    }
}

/// Where a log is kept.
#[derive(Debug)]
enum Kept {
    /// In this folder, a file a month.
    Disk(PathBuf),
    /// In memory.
    Memory(Mutex<Vec<Entry>>),
}

/// A mutation log.
#[derive(Debug)]
pub struct Log {
    /// Where it is kept.
    kept: Kept,
}

impl Log {
    /// The log of the project at `root`, in its `.polywright/local/log/`;
    /// one in memory for `None`.
    pub fn for_root(root: Option<&Path>) -> Self {
        let kept = match root {
            Some(root) => Kept::Disk(root.join(crate::MARKER_DIR).join(LOG_DIR)),
            None => Kept::Memory(Mutex::default()),
        };
        Self { kept }
    }

    /// Every entry, oldest first. A line that does not parse is skipped
    /// with a warning.
    pub fn entries(&self) -> Result<Vec<Entry>, StoreError> {
        match &self.kept {
            Kept::Memory(entries) => Ok(lock(entries).clone()),
            Kept::Disk(dir) => {
                let mut entries = Vec::new();
                for path in list_files(dir, LOG_EXTENSION)? {
                    entries.extend(read_file(&path)?);
                }
                Ok(entries)
            }
        }
    }

    /// The entry `seq`, if the log has it.
    pub fn get(&self, seq: u64) -> Result<Option<Entry>, StoreError> {
        Ok(self.entries()?.into_iter().find(|entry| entry.seq() == seq))
    }

    /// The entries `query` wants, newest first.
    pub fn query(&self, query: &LogQuery) -> Result<Vec<Entry>, StoreError> {
        let mut found: Vec<Entry> = self
            .entries()?
            .into_iter()
            .filter(|entry| query.matches(entry))
            .collect();
        found.reverse();
        if let Some(limit) = query.limit {
            found.truncate(limit);
        }
        Ok(found)
    }

    /// The last entry's `seq`; 0 for an empty log.
    pub fn last_seq(&self) -> Result<u64, StoreError> {
        match &self.kept {
            Kept::Memory(entries) => Ok(lock(entries).last().map_or(0, Entry::seq)),
            Kept::Disk(dir) => {
                for path in list_files(dir, LOG_EXTENSION)?.iter().rev() {
                    if let Some(last) = read_file(path)?.last() {
                        return Ok(last.seq());
                    }
                }
                Ok(0)
            }
        }
    }

    /// Append the entry `make` builds for the next `seq` and the time now;
    /// that `seq`.
    pub fn append(
        &self,
        make: impl FnOnce(u64, DateTime<Utc>) -> Entry,
    ) -> Result<u64, StoreError> {
        let seq = self.last_seq()? + 1;
        let at = Utc::now();
        let entry = make(seq, at);
        match &self.kept {
            Kept::Memory(entries) => lock(entries).push(entry),
            Kept::Disk(dir) => {
                let path = dir.join(format!("{}.{LOG_EXTENSION}", at.format("%Y-%m")));
                let line = serde_json::to_string(&entry).expect("a log entry always serializes");
                files::append_line(&path, &line).map_err(io(&path))?;
            }
        }
        Ok(seq)
    }

    /// Append a [`LandedEntry`] for `task`; its `seq`.
    pub fn append_landed(
        &self,
        task: &str,
        lander_record: Value,
        actor: Actor,
    ) -> Result<u64, StoreError> {
        self.append(|seq, at| {
            Entry::Landed(LandedEntry {
                seq,
                at,
                actor,
                task: task.to_owned(),
                lander_record,
            })
        })
    }
}

/// The entries, even after a panic elsewhere left them locked.
fn lock(entries: &Mutex<Vec<Entry>>) -> std::sync::MutexGuard<'_, Vec<Entry>> {
    entries.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The entries in the log file at `path`, skipping (with a warning) lines
/// that do not parse.
fn read_file(path: &Path) -> Result<Vec<Entry>, StoreError> {
    let text = std::fs::read_to_string(path).map_err(io(path))?;
    let mut entries = Vec::new();
    for (index, line) in text.lines().enumerate() {
        match serde_json::from_str::<Entry>(line) {
            Ok(entry) => entries.push(entry),
            Err(error) => {
                let file = path.display();
                let line = index + 1;
                tracing::warn!(%file, line, %error, "skipped a log line that does not parse");
            }
        }
    }
    Ok(entries)
}

#[cfg(test)]
mod tests;
