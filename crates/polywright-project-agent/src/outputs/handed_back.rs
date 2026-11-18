//! A part a run handed back as it was fed.
//!
//! A task is fed its target's parts and those of the items it works from,
//! and a backend may hand one back as the run's output: an agent that
//! rewrote a map in place and named it in its answer had the map it was
//! fed recorded, written beside its own as `<stem>-<sha8>.<ext>`. Landing
//! that would write the input over what the run made. So what the task
//! was fed ([`Fed`], read once per landing) is weighed against each output
//! placed in an item's slot ([`Fed::judge`]):
//!
//! - Bytes that are no fed part's are what the run made. When the output
//!   is at the path of a fed part of that item and slot, the run rewrote
//!   that part in place, and it lands there, replacing it.
//! - Bytes that are a fed part's are the input handed back when the part
//!   is of the output's own item and slot, when the output is a copy
//!   written beside another file, or when the run did not add the
//!   output's file. Otherwise (a copy of another item's part the run made
//!   at a path of its own) they are what the run made.
//! - For the input handed back, what the run wrote in its place is the
//!   first file that is there, was added or changed by the run and holds
//!   other bytes, of: the file the copy was written beside (its name
//!   without the `-<sha8>`), then that part's own file when it is of the
//!   item and slot. That file is the output: at a fed part's path of the
//!   item and slot it lands there, replacing it; anywhere else it lands
//!   as any made file does. The backend's copy goes as soon as it is
//!   found to be one, whatever becomes of the output.
//! - With no such file, nothing was made: nothing lands, the words name
//!   the part that came back, and the copy the run added is removed, or
//!   moved back to the part's path when the run moved the part's file
//!   away. The last copy of a part's bytes is never deleted.
//!
//! What landing did with the run's files is kept in one place
//! ([`Fed::record`], from what [`Judged::land`] or a refusal came to):
//! every file an output landed from is taken, and a second output that
//! comes to it is passed over. Only a file the run added is ever moved
//! away, and the file of a part rewritten in place that leaves its item;
//! a file the run changed lands as a copy and stays. A part rewritten in
//! place keeps its path only when what lands has that path's extension;
//! otherwise it lands at the path its type gets. An item whose every
//! output was handed back with nothing made is not recorded
//! ([`Fed::idle`]). A joined part is PolyWright's own, never weighed.
//!
//! ```mermaid
//! flowchart TD
//!     out[Output placed in an item's slot] --> fed{"Its bytes a fed part's, handed back?"}
//!     fed -- no --> own{At a fed part's path of the slot?}
//!     own -- yes --> there[Lands there, replacing it]
//!     own -- no --> made[Lands as made]
//!     fed -- yes --> wrote{"A file the run wrote: beside name, then the part's own"}
//!     wrote -- "a fed part's path of the slot" --> there
//!     wrote -- elsewhere --> made
//!     wrote -- none --> none["Nothing lands; the copy goes, or back to the part's path"]
//! ```

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::path::Path;

use leviath_core::mime::sha256_hex;
use panel_spec::path::ProjectPath;
use polywright_core::files;
use polywright_core::item::{ItemKey, PartRef};
use polywright_core::landing::FileChange;
use polywright_core::store::ItemStore;
use polywright_core::task::{ItemPlan, RunOutput};

use super::Landing;

/// Why an output was not kept.
#[derive(Debug)]
pub(super) struct Unkept {
    /// What went wrong, or that a part came back unchanged; nothing for a
    /// file another output of the run has landed already.
    said: Option<String>,
    /// Whether the run handed back a part it was fed, unchanged: it made
    /// nothing for the slot.
    unchanged: bool,
}

impl From<String> for Unkept {
    /// A problem refuses the output.
    fn from(said: String) -> Self {
        Self {
            said: Some(said),
            unchanged: false,
        }
    }
}

impl Unkept {
    /// A file another output of the run landed already: nothing to say.
    fn again() -> Self {
        Self {
            said: None,
            unchanged: false,
        }
    }

    /// What it says, as a joined part's note takes it.
    pub(super) fn said(self) -> String {
        self.said.unwrap_or_default()
    }

    /// Say on `notes` why the output called `name` wasn't kept, and in
    /// `unchanged` when it was a part handed back as it was fed. A file
    /// landed already says nothing.
    pub(super) fn say(self, name: &str, notes: &mut Vec<String>, unchanged: &mut Vec<String>) {
        let Some(said) = self.said else {
            return;
        };
        notes.push(format!("\"{name}\" wasn't kept: {said}"));
        if self.unchanged {
            unchanged.push(said);
        }
    }
}

/// A file an output landed as.
#[derive(Debug)]
pub(super) struct Landed {
    /// The part it made.
    part: PartRef,
    /// The workspace file it landed from.
    from: String,
    /// The fed part it rewrote, which leaves its item.
    replaced: Option<ProjectPath>,
}

impl Landed {
    /// The part it made.
    pub(super) fn into_part(self) -> PartRef {
        self.part
    }
}

/// A part the task was fed.
#[derive(Debug, Clone)]
struct FedPart {
    /// Its item.
    key: ItemKey,
    /// Its slot.
    slot: String,
    /// Its file.
    path: ProjectPath,
}

/// What landing has done with the run's files so far.
#[derive(Debug, Default)]
struct Ledger {
    /// The workspace files outputs landed from.
    taken: BTreeSet<String>,
    /// The parts replaced by a file that landed: item and path.
    replaced: BTreeSet<(ItemKey, String)>,
    /// Each item outputs were landed for, and whether every one of them
    /// was a part handed back with nothing made.
    idle: BTreeMap<ItemKey, bool>,
}

/// What a task was fed, as its copy of the project recorded it when it
/// landed, and what landing its outputs has done with the run's files.
#[derive(Debug, Default)]
pub(super) struct Fed {
    /// The fed parts, by their bytes' sha256.
    by_sha: BTreeMap<String, Vec<FedPart>>,
    /// The fed parts, by their path.
    by_path: BTreeMap<String, FedPart>,
    /// The files the run added.
    added: BTreeSet<String>,
    /// The files the run added or changed.
    touched: BTreeSet<String>,
    /// What landing has done with them, written only by [`Fed::record`].
    ledger: RefCell<Ledger>,
}

/// What weighing an output against what the task was fed found.
#[derive(Debug, Default)]
pub(super) struct Judged {
    /// The bytes that land in place of those handed back.
    bytes: Option<Vec<u8>>,
    /// The fed part of the item and slot that the output rewrote.
    at: Option<ProjectPath>,
    /// The file the run wrote that lands, when it is not the output's.
    from: Option<String>,
}

impl Judged {
    /// The bytes that land: what the run wrote, else `bytes`.
    pub(super) fn bytes(&mut self, bytes: Vec<u8>) -> Vec<u8> {
        self.bytes.take().unwrap_or(bytes)
    }

    /// The path of the part rewritten in place, when the file that lands
    /// has one of `extensions` (in any case).
    pub(super) fn at(&self, extensions: &[String]) -> Option<ProjectPath> {
        let fits = |at: &&ProjectPath| {
            let ext = Path::new(at.as_str()).extension().and_then(OsStr::to_str);
            let ext = ext.unwrap_or_default();
            extensions
                .iter()
                .any(|known| known.eq_ignore_ascii_case(ext))
        };
        self.at.as_ref().filter(fits).cloned()
    }

    /// Write `bytes`, `output` made to land in `slot`, at `path` in
    /// `landing`'s workspace, and move away the file it landed from when
    /// the run added it, or when it is the file of the part it rewrote,
    /// which leaves its item. What it landed as.
    pub(super) fn land(
        self,
        landing: &Landing<'_>,
        (output, slot): (&RunOutput, &str),
        (path, bytes): (ProjectPath, Vec<u8>),
    ) -> Result<Landed, Unkept> {
        let dir = &landing.workspace.dir;
        files::write_atomic(&dir.join(path.as_str()), &bytes)
            .map_err(|error| format!("PolyWright couldn't write {path}: {error}"))?;
        let from = self.from.unwrap_or_else(|| output.path.clone());
        let left = self.at.as_ref().is_some_and(|at| at.as_str() == from);
        let moved = from != path.as_str() && (landing.fed.added.contains(&from) || left);
        if moved && let Err(error) = std::fs::remove_file(dir.join(&from)) {
            return Err(format!("PolyWright couldn't move {from}: {error}").into());
        }
        Ok(Landed {
            part: PartRef::detect(slot, path, bytes, &landing.registry),
            from,
            replaced: self.at,
        })
    }
}

impl Fed {
    /// What `plan`'s task was fed, from its copy of the project (`store`):
    /// the parts of its target and of the items it works from. `changes`
    /// are what its run did to its workspace. A record that can't be read
    /// is why nothing can land; one that isn't there (a new target) was
    /// not fed.
    pub(super) fn read(
        store: &dyn ItemStore,
        plan: &ItemPlan,
        changes: &[FileChange],
    ) -> Result<Self, String> {
        let mut fed = Self::default();
        for key in plan.target.iter().chain(&plan.from) {
            let item = store
                .load_item(key)
                .map_err(|error| format!("{key}: {error}"))?;
            for part in item.into_iter().flat_map(|item| item.parts) {
                let fed_part = FedPart {
                    key: key.clone(),
                    slot: part.slot,
                    path: part.path,
                };
                let path = fed_part.path.as_str().to_owned();
                fed.by_path.insert(path, fed_part.clone());
                let shared = fed.by_sha.entry(part.blob.sha256).or_default();
                shared.push(fed_part);
            }
        }
        for change in changes {
            if let FileChange::Added(path) = change {
                fed.added.insert(path.clone());
            }
            if let FileChange::Added(path) | FileChange::Modified(path) = change {
                fed.touched.insert(path.clone());
            }
        }
        Ok(fed)
    }

    /// Weigh `output`, placed in `key`'s `slot` with `bytes`, against what
    /// the task was fed, in `landing`'s workspace: the file the run wrote
    /// in its place and where it lands, or why nothing does.
    pub(super) fn judge(
        &self,
        landing: &Landing<'_>,
        output: &RunOutput,
        (key, slot): (&ItemKey, &str),
        bytes: &[u8],
    ) -> Result<Judged, Unkept> {
        let taken = |path: &str| self.ledger.borrow().taken.contains(path);
        // A file another output landed from lands once.
        if taken(&output.path) {
            return Err(Unkept::again());
        }
        if self.by_path.is_empty() {
            return Ok(Judged::default());
        }
        let sha = match (&output.sha256, output.part) {
            (Some(sha), true) => sha.clone(),
            _ => sha256_hex(bytes),
        };
        let dir = &landing.workspace.dir;
        let ours = |path: &str| {
            let part = self.by_path.get(path);
            part.filter(|part| part.key == *key && part.slot == slot)
        };
        let own = |part: &&FedPart| part.key == *key && part.slot == slot;
        let copy = unbeside(&output.path, &sha);
        let added = self.added.contains(&output.path);
        // Another item's part the run copied to a path of its own is made.
        let handed =
            |fed: &&Vec<FedPart>| fed.iter().any(|part| own(&part)) || copy.is_some() || !added;
        let Some(fed) = self.by_sha.get(&sha).filter(handed) else {
            let at = ours(&output.path).map(|part| part.path.clone());
            return Ok(Judged {
                at,
                ..Judged::default()
            });
        };
        let own = fed
            .iter()
            .filter(own)
            .map(|part| part.path.as_str().to_owned());
        // What the run wrote in its place: a file it added or changed, there,
        // and holding other bytes; or one another output landed from.
        let mut written = Vec::new();
        for path in copy.into_iter().chain(own) {
            if taken(&path) {
                written.push((path, None));
                continue;
            }
            if !self.touched.contains(&path) || !dir.join(&path).exists() {
                continue;
            }
            let now = std::fs::read(dir.join(&path))
                .map_err(|error| format!("PolyWright couldn't read {path}: {error}"))?;
            if sha256_hex(&now) != sha {
                written.push((path, Some(now)));
            }
        }
        if written.is_empty() {
            return Err(self.unchanged(dir, output, (key, slot), (fed, &sha)));
        }
        let found = written
            .into_iter()
            .find_map(|(path, now)| now.map(|now| (path, now)));
        // The backend's copy is of no use once what it stands for is found.
        let from = found.as_ref().map(|(path, _)| path.as_str());
        if added && from != Some(output.path.as_str()) {
            let _ = std::fs::remove_file(dir.join(&output.path));
        }
        let Some((from, now)) = found else {
            return Err(Unkept::again());
        };
        Ok(Judged {
            bytes: Some(now),
            at: ours(&from).map(|part| part.path.clone()),
            from: Some(from),
        })
    }

    /// Why `output`, the bytes (`sha`) of the parts `fed`, made nothing
    /// for `key`'s `slot`, naming the part that came back. The copy the
    /// run added goes: removed when a fed part still has its file in
    /// `dir`, else moved back to the path of a part whose file is gone. It
    /// never goes over a file the run changed: with none gone, it stays.
    fn unchanged(
        &self,
        dir: &Path,
        output: &RunOutput,
        (key, slot): (&ItemKey, &str),
        (fed, sha): (&[FedPart], &str),
    ) -> Unkept {
        let own = fed
            .iter()
            .find(|part| part.key == *key && part.slot == slot);
        let part = own.or(fed.first()).expect("fed bytes are a part's");
        if self.added.contains(&output.path) {
            let copy = dir.join(&output.path);
            let held = fed.iter().any(|part| holds(dir, part.path.as_str(), sha));
            let paths = own.into_iter().chain(fed);
            let paths = paths.map(|part| dir.join(part.path.as_str()));
            match (held, paths.into_iter().find(|back| !back.exists())) {
                (true, _) => {
                    let _ = std::fs::remove_file(copy);
                }
                (false, Some(back)) => {
                    let _ = back.parent().map(std::fs::create_dir_all);
                    let _ = std::fs::rename(copy, back);
                }
                // Every fed part's file holds what the run made of it: the
                // copy is the last of these bytes, and stays.
                (false, None) => {}
            }
        }
        let said = format!(
            "the agent handed back {}'s {} unchanged, a file it was given",
            part.key, part.slot
        );
        Unkept {
            said: Some(said),
            unchanged: true,
        }
    }

    /// Record what landing an output for `key` came to: the file it
    /// landed from is taken, the part it rewrote replaced, and whether it
    /// was a part handed back with nothing made counted. The one place
    /// what landing did with the run's files is written.
    pub(super) fn record(&self, key: &ItemKey, landed: &Result<Landed, Unkept>) {
        let mut ledger = self.ledger.borrow_mut();
        let unchanged = landed.as_ref().is_err_and(|unkept| unkept.unchanged);
        *ledger.idle.entry(key.clone()).or_insert(unchanged) &= unchanged;
        if let Ok(landed) = landed {
            ledger.taken.insert(landed.from.clone());
            let replaced = landed.replaced.as_ref();
            let replaced = replaced.map(|at| (key.clone(), at.as_str().to_owned()));
            ledger.replaced.extend(replaced);
        }
    }

    /// Whether every output landed for `key` was a part handed back with
    /// nothing made: its item was not made anew, and is not recorded.
    pub(super) fn idle(&self, key: &ItemKey) -> bool {
        let ledger = self.ledger.borrow();
        ledger.idle.get(key).copied().unwrap_or(false)
    }

    /// Whether a file that landed replaced `key`'s part at `path`.
    pub(super) fn replaced(&self, key: &ItemKey, path: &ProjectPath) -> bool {
        let replaced = (key.clone(), path.as_str().to_owned());
        self.ledger.borrow().replaced.contains(&replaced)
    }
}

/// Whether the file at `path` in `dir` holds the bytes whose sha256 is
/// `sha`.
fn holds(dir: &Path, path: &str, sha: &str) -> bool {
    std::fs::read(dir.join(path)).is_ok_and(|now| sha256_hex(&now) == sha)
}

/// The file a copy at `path` of the bytes whose sha256 is `sha` was
/// written beside: `path` with its file name's `-<sha8>` ending taken off
/// its stem.
fn unbeside(path: &str, sha: &str) -> Option<String> {
    let mark: String = sha.chars().take(8).collect();
    // A project path stays `/`-separated: only its file name is split.
    let (folder, name) = match path.rsplit_once('/') {
        Some((folder, name)) => (Some(folder), name),
        None => (None, path),
    };
    let file = Path::new(name);
    let stem = file.file_stem().and_then(OsStr::to_str).unwrap_or_default();
    let stem = stem.strip_suffix(&format!("-{mark}"))?;
    let ext = file.extension().and_then(OsStr::to_str);
    let name = ext.map_or_else(|| stem.to_owned(), |ext| format!("{stem}.{ext}"));
    Some(match folder {
        Some(folder) => format!("{folder}/{name}"),
        None => name,
    })
}

#[cfg(test)]
mod tests;
