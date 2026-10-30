//! External edits: the project's files changing behind the store's back.
//!
//! Every part's file is [fingerprinted](super::fingerprint). A SHA-256
//! that the item's record does not name, and that no commit, undo or other
//! write of ours explains, is an edit made outside PolyWright: it is
//! applied as a [`Mutation::ExternalEdit`] by [`Actor::External`] from the
//! watcher, so the record takes the file as it is, the log records it and
//! panels hear of it; a working copy over the version before goes stale,
//! for the conflict resolver. The store's own writes never come back as
//! external, because the record already names what they wrote (they write
//! both under one lock); a file PolyWright wrote some other way (a landed
//! task) is [expected](Store::expect_writes) and applied by
//! [`Actor::System`] instead.
//!
//! Checks run on project open and on every poll ([`Store::check_files`]),
//! for the files the watcher saw change ([`Store::files_seen`], where a
//! part whose file moved follows it, see [`crate::item::follow`]), on
//! panel focus ([`Store::check_item_files`]) and before every commit.
//!
//! Item records edited by hand, or by a `git pull`, are read again and
//! checked ([`Store::records_seen`]): one that does not parse or does not
//! fit its kind is kept as it is and badged with a [`RecordProblem`],
//! never dropped.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use leviath_core::mime::sha256_hex;
use panel_spec::path::ProjectPath;
use panel_spec::slice::{Actor, Mutation, Origin};
use serde::{Deserialize, Serialize};

use super::fingerprint::Fingerprints;
use crate::backend::{ITEMS_DIR, RECORD_EXTENSION, StoreError};
use crate::bound::VALUES_SLOT;
use crate::item::{ItemKey, ItemRecord, Move, follow};
use crate::store::{Envelope, Store};

/// What the store remembers about the project's files between checks.
#[derive(Debug, Default)]
pub(crate) struct WatchState {
    /// The part files' fingerprints.
    prints: Fingerprints,
    /// Writes of ours made outside the store: path to the SHA-256 written.
    expected: HashMap<String, String>,
    /// The item records that don't load or fit, by project-relative path.
    problems: BTreeMap<String, RecordProblem>,
    /// The constant bindings that can't be found once.
    pub(crate) broken: super::bindings::Broken,
}

/// One part file that changed outside PolyWright, now applied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edited {
    /// The item, `kind/id`.
    pub item: String,
    /// The file, project-relative.
    pub path: String,
    /// Its SHA-256 now.
    pub sha256: String,
    /// Its log entry.
    pub seq: Option<u64>,
    /// Whether PolyWright wrote it (a landed task), not another program.
    pub ours: bool,
}

/// A working copy left on a version of its file that is no longer there.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct StaleCopy {
    /// The item, `kind/id`.
    pub item: String,
    /// The asset slot.
    pub slot: String,
}

/// An item record that is kept but does not load or fit its kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordProblem {
    /// The record's file, project-relative.
    pub path: String,
    /// The item it is named after, `kind/id`.
    pub item: Option<String>,
    /// What is wrong, in a sentence.
    pub message: String,
}

/// What one check found and did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    /// The files changed outside PolyWright, applied.
    pub edits: Vec<Edited>,
    /// The working copies those changes left stale.
    pub stale: Vec<StaleCopy>,
    /// The items whose parts followed a moved file, `kind/id`.
    pub moved: Vec<String>,
    /// The item records checked that do not load or fit.
    pub problems: Vec<RecordProblem>,
    /// The items whose constant bindings followed a moved constant.
    pub rebound: Vec<String>,
    /// Whether the broken constant bindings changed
    /// ([`Store::broken_bindings`]).
    pub bindings: bool,
}

impl Report {
    /// Whether it found nothing.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// `other`'s findings after its own.
    fn extend(&mut self, other: Report) {
        self.edits.extend(other.edits);
        self.stale.extend(other.stale);
        self.moved.extend(other.moved);
        self.problems.extend(other.problems);
        self.rebound.extend(other.rebound);
        self.bindings |= other.bindings;
    }

    /// What a check of the bindings found, taken in.
    fn bound(&mut self, checked: super::bindings::Checked) {
        self.rebound.extend(checked.rebound);
        self.bindings |= checked.changed;
    }
}

impl Store {
    /// Check every part's file, cheaply (see [`Fingerprints`]), and every
    /// constant binding: on project open and on every poll.
    pub fn check_files(&self) -> Report {
        let items = self.backend().load_all_items().unwrap_or_default();
        let mut report = self.check_parts(&items, None);
        report.bound(self.check_bindings(&items));
        report
    }

    /// Check the files and constant bindings of `item` (on panel focus,
    /// before a commit).
    pub fn check_item_files(&self, item: &str) -> Report {
        let record = ItemKey::parse(item)
            .ok()
            .and_then(|key| self.backend().load_item(&key).ok().flatten());
        let mut report = self.check_parts(record.as_slice(), None);
        report.bound(self.check_bindings(record.as_slice()));
        report
    }

    /// The watcher saw `paths` change (project-relative, `/`-separated):
    /// parts whose file moved follow it, and the parts among them are
    /// checked.
    pub fn files_seen(&self, paths: &[String]) -> Report {
        let mut report = Report::default();
        let Some(root) = self.root() else {
            return report;
        };
        let items = self.backend().load_all_items().unwrap_or_default();
        let moves = stitched(&root, &items, paths);
        let mut moved_items = items.clone();
        let moved = follow(&mut moved_items, &moves);
        for record in moved_items
            .iter()
            .filter(|item| moved.contains(&item.key()))
        {
            let key = record.key();
            let base = Some(record.version);
            let result = self.apply_record(record.clone(), Actor::External, Origin::Watcher, base);
            match result {
                Ok(_) => report.moved.push(key.to_string()),
                Err(refusal) => tracing::debug!(%key, %refusal, "a part could not follow its file"),
            }
        }
        let items = match moved.is_empty() {
            true => items,
            false => self.backend().load_all_items().unwrap_or_default(),
        };
        report.extend(self.check_parts(&items, Some(paths)));
        // A bound file that changed, or a broken binding a new file may
        // fix: its item's bindings are checked again.
        let broken: Vec<String> = self.broken_bindings().into_iter().map(|b| b.item).collect();
        let touched: Vec<ItemRecord> = items
            .into_iter()
            .filter(|item| {
                broken.contains(&item.key().to_string())
                    || item
                        .constants
                        .iter()
                        .any(|binding| paths.iter().any(|seen| seen == binding.path.as_str()))
            })
            .collect();
        report.bound(self.check_bindings(&touched));
        report
    }

    /// The watcher saw the item and kind records `paths` change (an edit
    /// by hand, a `git pull`): they are announced (see
    /// [`Store::reload_from_disk`]), each item record is read again and
    /// checked, and its parts' files are checked.
    pub fn records_seen(&self, paths: &[PathBuf]) -> Report {
        let changed = self.reload_from_disk(paths);
        let mut report = Report::default();
        let Some(root) = self.root() else {
            return report;
        };
        for path in paths {
            if let Some(found) = self.validate_record(&root, path) {
                report.problems.push(found);
            }
        }
        for key in &changed.keys {
            report.extend(self.check_item_files(key));
        }
        report
    }

    /// Check every item record on disk (on project open): the ones that
    /// do not load or fit.
    pub fn validate_records(&self) -> Vec<RecordProblem> {
        let Some(root) = self.root() else {
            return Vec::new();
        };
        let dir = root.join(crate::MARKER_DIR).join(ITEMS_DIR);
        let mut problems = Vec::new();
        for kind in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let files = crate::backend::list_files(&kind.path(), RECORD_EXTENSION);
            for path in files.unwrap_or_default() {
                problems.extend(self.validate_record(&root, &path));
            }
        }
        problems
    }

    /// Every item record known not to load or fit, by path.
    pub fn record_problems(&self) -> Vec<RecordProblem> {
        self.watch().problems.values().cloned().collect()
    }

    /// PolyWright wrote `paths` (project-relative) outside the store, a
    /// landed task's files: a part they changed is taken as it is now,
    /// as PolyWright's change, not another program's.
    pub fn expect_writes(&self, paths: &[String]) {
        let Some(root) = self.root() else {
            return;
        };
        let mut watch = self.watch();
        for path in paths {
            if let Ok(bytes) = std::fs::read(root.join(path)) {
                watch.expected.insert(path.clone(), sha256_hex(&bytes));
            }
        }
    }

    /// Every working copy that is stale now, for badges.
    pub fn stale_copies(&self) -> Vec<StaleCopy> {
        let items = self.backend().load_all_items().unwrap_or_default();
        let mut stale = Vec::new();
        for item in &items {
            for part in &item.parts {
                let copy = self.backend().load_working(&item.key(), &part.slot);
                if copy.ok().flatten().is_some_and(|copy| copy.stale) {
                    stale.push(StaleCopy {
                        item: item.key().to_string(),
                        slot: part.slot.clone(),
                    });
                }
            }
        }
        stale.dedup();
        stale
    }

    /// Check the parts of `items` (only those at `only`, when given) and
    /// apply each change no write of ours explains.
    fn check_parts(&self, items: &[ItemRecord], only: Option<&[String]>) -> Report {
        let mut report = Report::default();
        let Some(root) = self.root() else {
            return report;
        };
        for item in items.iter().filter(|item| item.tombstone.is_none()) {
            for part in &item.parts {
                let path = part.path.as_str();
                if only.is_some_and(|only| !only.iter().any(|seen| seen == path)) {
                    continue;
                }
                let found = self.watch().prints.changed(&root, path, &part.blob.sha256);
                if let Some(sha256) = found {
                    self.apply_edit(item, &part.slot, path, sha256, &mut report);
                }
            }
        }
        report
    }

    /// Apply the change of `item`'s file `path` (in `slot`) to `sha256`.
    fn apply_edit(
        &self,
        item: &ItemRecord,
        slot: &str,
        path: &str,
        sha256: String,
        report: &mut Report,
    ) {
        let ours = {
            let mut watch = self.watch();
            let expected = watch.expected.get(path).cloned();
            // A write of ours that another overwrote is not coming back.
            if expected
                .as_ref()
                .is_some_and(|expected| *expected != sha256)
            {
                watch.expected.remove(path);
            }
            expected == Some(sha256.clone())
        };
        let (actor, origin) = match ours {
            true => (Actor::System, Origin::System),
            false => (Actor::External, Origin::Watcher),
        };
        let key = item.key().to_string();
        let mutation = Mutation::ExternalEdit {
            item: key.clone(),
            path: path.to_owned(),
            sha256: sha256.clone(),
        };
        let applied = self.apply(Envelope::new(mutation, actor, origin));
        if slot == VALUES_SLOT {
            report.problems.extend(self.values_drift(&key, path));
        }
        match applied {
            Ok(applied) => {
                if ours {
                    self.watch().expected.remove(path);
                }
                if applied.seq.is_none() {
                    return;
                }
                report.edits.push(Edited {
                    item: key.clone(),
                    path: path.to_owned(),
                    sha256,
                    seq: applied.seq,
                    ours,
                });
                let copy = self.working_copy(&key, slot).ok().flatten();
                if copy.is_some_and(|copy| copy.stale) {
                    report.stale.push(StaleCopy {
                        item: key,
                        slot: slot.to_owned(),
                    });
                }
            }
            Err(refusal) => {
                // Looked at again next time.
                self.watch().prints.forget(path);
                tracing::debug!(%key, path, %refusal, "an external edit was not applied");
            }
        }
    }

    /// Where `key`'s values file `path` and its fields disagree now
    /// ([`crate::bound::drift`]), remembered as a problem badged on the
    /// item until they agree again.
    fn values_drift(&self, key: &str, path: &str) -> Option<RecordProblem> {
        let record = ItemKey::parse(key)
            .ok()
            .and_then(|key| self.backend().load_item(&key).ok().flatten());
        let lines = record.map(|mut record| {
            record.constants.clear();
            record.parts.retain(|part| part.path.as_str() == path);
            let catalog = self.catalog().unwrap_or_default();
            let read = |path: &ProjectPath| self.backend().read_file(path).ok().flatten();
            crate::bound::drift(&catalog, &record, &read)
        });
        let lines = lines.unwrap_or_default();
        let mut watch = self.watch();
        if lines.is_empty() {
            watch.problems.remove(path);
            return None;
        }
        let found = RecordProblem {
            path: path.to_owned(),
            item: Some(key.to_owned()),
            message: format!(
                "{}: change the file or the item so they agree",
                lines.join("; ")
            ),
        };
        watch.problems.insert(path.to_owned(), found.clone());
        Some(found)
    }

    /// Read the record file `path` (absolute, or relative to `root`) again
    /// and check it, remembering what is wrong with it; `None` when it is
    /// not an item record, is gone, or is fine.
    fn validate_record(&self, root: &Path, path: &Path) -> Option<RecordProblem> {
        let full = match path.is_absolute() {
            true => path.to_path_buf(),
            false => root.join(path),
        };
        let rest = full
            .strip_prefix(root.join(crate::MARKER_DIR).join(ITEMS_DIR))
            .ok()?;
        let parts: Vec<String> = rest
            .components()
            .map(|part| part.as_os_str().to_string_lossy().into_owned())
            .collect();
        let [kind, file] = parts.as_slice() else {
            return None;
        };
        let id = file.strip_suffix(&format!(".{RECORD_EXTENSION}"))?;
        let relative = full
            .strip_prefix(root)
            .unwrap_or(&full)
            .to_string_lossy()
            .replace('\\', "/");
        let named = format!("{kind}/{id}");
        let message = match ItemKey::parse(&named) {
            Err(message) => Some(message),
            Ok(key) => self.record_message(&key),
        };
        let mut watch = self.watch();
        let Some(message) = message else {
            watch.problems.remove(&relative);
            return None;
        };
        let found = RecordProblem {
            path: relative.clone(),
            item: Some(named),
            message,
        };
        watch.problems.insert(relative, found.clone());
        Some(found)
    }

    /// What is wrong with `key`'s record, when something is.
    fn record_message(&self, key: &ItemKey) -> Option<String> {
        let record = match self.backend().load_item(key) {
            Ok(None) => return None,
            Ok(Some(record)) => record,
            Err(StoreError::Invalid { message, .. }) => {
                return Some(format!("its record doesn't read as an item: {message}"));
            }
            Err(error) => return Some(error.to_string()),
        };
        if record.key() != *key {
            return Some(format!(
                "its record holds {}, not the item it is named after",
                record.key()
            ));
        }
        let catalog = self.catalog().unwrap_or_default();
        let problems = record.problems(&catalog);
        (!problems.is_empty()).then(|| format!("it doesn't fit its kind: {}", problems.join("; ")))
    }
}

/// The moves among `paths` that the watcher saw: a path that is gone,
/// where some part's file was (or the folder it was in), and one that is
/// there now, holding the same bytes at the same place under it.
fn stitched(root: &Path, items: &[ItemRecord], paths: &[String]) -> Vec<Move> {
    let exists = |path: &str| root.join(path).symlink_metadata().is_ok();
    let named = paths.iter().filter_map(|path| ProjectPath::new(path).ok());
    let (gone, there): (Vec<ProjectPath>, Vec<ProjectPath>) =
        named.partition(|path| !exists(path.as_str()));
    let mut moves = Vec::new();
    for from in gone {
        let under = |path: &str| {
            path.strip_prefix(from.as_str())
                .filter(|rest| rest.is_empty() || rest.starts_with('/'))
                .map(str::to_owned)
        };
        let parts = items.iter().flat_map(|item| item.parts.iter());
        let found = parts.filter_map(|part| Some((under(part.path.as_str())?, part)));
        let to = found.into_iter().find_map(|(rest, part)| {
            there.iter().find(|to| {
                std::fs::read(root.join(format!("{to}{rest}")))
                    .is_ok_and(|bytes| sha256_hex(&bytes) == part.blob.sha256)
            })
        });
        moves.extend(to.map(|to| Move {
            from: from.clone(),
            to: to.clone(),
        }));
    }
    moves
}

#[cfg(test)]
mod tests;
