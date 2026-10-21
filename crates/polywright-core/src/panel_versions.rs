//! Panel versions: the last [`KEEP`] states of each panel, kept on this
//! machine so a change can be looked at again and undone.
//!
//! ```text
//! .polywright/local/panel-versions/<id>/
//!   000017/
//!     meta.json     when, who and why, its hash, where the panel was kept
//!     panel.json    the panel file's text
//!     assets/       its versioned assets: web/, transforms/, schemas/
//! ```
//!
//! A version is the panel's state after a change: its file and the assets in
//! its folder's [`ASSET_DIRS`], never the data files beside them. A version
//! is written into a hidden sibling folder, then renamed into place, so a
//! reader never sees half of one. `.polywright/local/` is git ignored and
//! landing never touches it.
//!
//! A state's hash ([`PanelState::hash`]) is eight hex digits of FNV-1a over
//! the panel's text and its assets, stable across runs and builds, so the
//! Project Agent can name the version it read and a change can be refused
//! when the panel moved on since.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::files::write_atomic;
use crate::panel::{self, PanelStorage};
use crate::project::MARKER_DIR;

/// The folder the versions live in, relative to `.polywright/`.
pub const VERSIONS_DIR: &str = "local/panel-versions";

/// How many versions of each panel are kept.
pub const KEEP: usize = 20;

/// The folders in a panel's folder whose files are versioned with it.
pub const ASSET_DIRS: [&str; 3] = ["web", "transforms", "schemas"];

/// A version's record of itself.
const META_FILE: &str = "meta.json";

/// A version's copy of the panel file.
const PANEL_FILE: &str = "panel.json";

/// A version's folder of assets.
const ASSETS: &str = "assets";

/// One state of a panel: its file's text and its versioned assets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelState {
    /// Where its file is kept.
    pub storage: PanelStorage,
    /// Its file's text.
    pub panel: String,
    /// Its versioned assets, by path in its folder (`transforms/a.js`).
    pub assets: BTreeMap<String, Vec<u8>>,
}

impl PanelState {
    /// Its hash: eight hex digits of FNV-1a over its text and assets.
    pub fn hash(&self) -> String {
        let mut hash = Fnv::default();
        hash.write(self.panel.as_bytes());
        for (path, bytes) in &self.assets {
            hash.write(&[0]);
            hash.write(path.as_bytes());
            hash.write(&[0]);
            hash.write(bytes);
        }
        format!("{:08x}", hash.0 >> 32)
    }

    /// How many files it is: its panel file and its assets.
    pub fn files(&self) -> usize {
        1 + self.assets.len()
    }

    /// How many bytes it is, all told.
    pub fn bytes(&self) -> u64 {
        let assets: usize = self.assets.values().map(Vec::len).sum();
        (self.panel.len() + assets) as u64
    }

    /// How many of its files differ from `other`'s: added, removed or
    /// changed.
    pub fn changed_files(&self, other: &PanelState) -> usize {
        let panel = usize::from(self.panel != other.panel);
        let paths: std::collections::BTreeSet<&String> =
            self.assets.keys().chain(other.assets.keys()).collect();
        panel
            + paths
                .into_iter()
                .filter(|path| self.assets.get(*path) != other.assets.get(*path))
                .count()
    }
}

/// FNV-1a, 64 bits.
struct Fnv(u64);

impl Default for Fnv {
    fn default() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
}

impl Fnv {
    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= u64::from(*byte);
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
    }
}

/// Who changed a panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChangedBy {
    /// The Project Agent, with propose_panel or restore_panel.
    Agent,
    /// A task, as it landed.
    Task {
        /// The task's title.
        title: String,
    },
    /// The user, in PolyWright.
    You,
    /// A state no version recorded yet: an edit by hand, a `git pull`, or
    /// what was there before versions were kept.
    Earlier,
}

impl ChangedBy {
    /// Who, in words.
    pub fn words(&self) -> String {
        match self {
            Self::Agent => "Project Agent".to_string(),
            Self::Task { title } => format!("Task “{title}”"),
            Self::You => "You".to_string(),
            Self::Earlier => "An earlier change".to_string(),
        }
    }
}

/// One kept version of a panel, as its `meta.json` holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelVersion {
    /// Its number: each panel's versions count up from 1.
    pub seq: u64,
    /// When it was kept.
    pub at: DateTime<Utc>,
    /// Who made the change.
    pub by: ChangedBy,
    /// What changed, in a few words.
    pub summary: String,
    /// Its state's hash.
    pub hash: String,
    /// Where the panel's file was kept.
    pub storage: PanelStorage,
    /// How many files it is.
    pub files: usize,
    /// How many bytes it is.
    pub bytes: u64,
}

/// The folder of the panel `id`'s versions in the project at `root`.
pub fn versions_dir(root: &Path, id: &str) -> PathBuf {
    root.join(MARKER_DIR).join(VERSIONS_DIR).join(id)
}

/// The folder of the panel `id`, kept in `storage`, in the project at `root`.
fn panel_folder(root: &Path, storage: PanelStorage) -> impl Fn(&str) -> PathBuf {
    let dir = panel::panels_dir(root, storage);
    move |id| dir.join(id)
}

/// The versioned assets in the panel `id`'s folder: every regular file under
/// its [`ASSET_DIRS`], by path in the folder with `/` between parts.
pub fn read_assets(root: &Path, storage: PanelStorage, id: &str) -> BTreeMap<String, Vec<u8>> {
    read_tree(&panel_folder(root, storage)(id), &ASSET_DIRS)
}

/// Every regular file under the folders `dirs` of `base`, by path.
fn read_tree(base: &Path, dirs: &[&str]) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut pending: Vec<String> = dirs.iter().map(|dir| (*dir).to_string()).collect();
    while let Some(rel) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(base.join(&rel)) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = format!("{rel}/{}", entry.file_name().to_string_lossy());
            // The entry's own type: a link is neither, and is passed over.
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => pending.push(path),
                Ok(kind) if kind.is_file() => {
                    found.extend(std::fs::read(entry.path()).map(|bytes| (path, bytes)));
                }
                _ => {}
            }
        }
    }
    found
}

/// The panel `id`'s state in the project at `root`, kept in `storage`, or
/// `None` when it has no file there.
pub fn read_state(root: &Path, storage: PanelStorage, id: &str) -> Option<PanelState> {
    let panel = std::fs::read_to_string(panel::panel_path(root, storage, id)).ok()?;
    Some(PanelState {
        storage,
        panel,
        assets: read_assets(root, storage, id),
    })
}

/// The hash of the panel `id`'s state, kept in `storage`; `None` when it has
/// no file there.
pub fn state_hash(root: &Path, storage: PanelStorage, id: &str) -> Option<String> {
    read_state(root, storage, id).map(|state| state.hash())
}

/// The panel `id`'s versions, newest first. A version whose record cannot
/// be read is passed over.
pub fn list(root: &Path, id: &str) -> Vec<PanelVersion> {
    let mut versions: Vec<PanelVersion> = seqs(&versions_dir(root, id))
        .into_iter()
        .filter_map(|(_, dir)| {
            let text = std::fs::read_to_string(dir.join(META_FILE)).ok()?;
            serde_json::from_str(&text).ok()
        })
        .collect();
    versions.sort_by_key(|version| std::cmp::Reverse(version.seq));
    versions
}

/// The version folders in `dir`, by their number, oldest first.
fn seqs(dir: &Path) -> Vec<(u64, PathBuf)> {
    let mut found: Vec<(u64, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let seq = entry.file_name().to_string_lossy().parse().ok()?;
            Some((seq, entry.path()))
        })
        .collect();
    found.sort();
    found
}

/// The state kept as the panel `id`'s version `seq`, or `None` when there is
/// no such version.
pub fn load(root: &Path, id: &str, seq: u64) -> Option<PanelState> {
    let dir = versions_dir(root, id).join(seq_name(seq));
    let meta: PanelVersion =
        serde_json::from_str(&std::fs::read_to_string(dir.join(META_FILE)).ok()?).ok()?;
    let panel = std::fs::read_to_string(dir.join(PANEL_FILE)).ok()?;
    Some(PanelState {
        storage: meta.storage,
        panel,
        assets: read_tree(&dir.join(ASSETS), &ASSET_DIRS),
    })
}

/// A version's folder name: its number, zero-padded.
fn seq_name(seq: u64) -> String {
    format!("{seq:06}")
}

/// Keep the panel `id`'s state as it is now in the project at `root`
/// (committed, else local) as a new version, by `by`, saying `summary`; see
/// [`record_state`]. `Ok(None)` when it has no file.
///
/// # Errors
///
/// Any error writing the version.
pub fn record(
    root: &Path,
    id: &str,
    by: ChangedBy,
    summary: &str,
) -> io::Result<Option<PanelVersion>> {
    let state = [PanelStorage::Committed, PanelStorage::Local]
        .into_iter()
        .find_map(|storage| read_state(root, storage, id));
    match state {
        Some(state) => record_state(root, id, &state, by, summary),
        None => Ok(None),
    }
}

/// Keep `state` as the panel `id`'s newest version, by `by`, saying
/// `summary` (or, when that is empty, how many files changed), unless the
/// newest version is that state already: then `Ok(None)`. Only the newest
/// [`KEEP`] versions stay.
///
/// # Errors
///
/// Any error writing the version.
pub fn record_state(
    root: &Path,
    id: &str,
    state: &PanelState,
    by: ChangedBy,
    summary: &str,
) -> io::Result<Option<PanelVersion>> {
    let dir = versions_dir(root, id);
    let hash = state.hash();
    let newest = list(root, id).into_iter().next();
    if newest.as_ref().is_some_and(|newest| newest.hash == hash) {
        return Ok(None);
    }
    let seq = newest.as_ref().map_or(1, |newest| newest.seq + 1);
    let summary = match summary.is_empty() {
        false => summary.to_string(),
        true => {
            let previous = newest.and_then(|newest| load(root, id, newest.seq));
            size_note(state, previous.as_ref())
        }
    };
    let version = PanelVersion {
        seq,
        at: Utc::now(),
        by,
        summary,
        hash,
        storage: state.storage,
        files: state.files(),
        bytes: state.bytes(),
    };
    let temp = dir.join(format!(".{}.{}.tmp", seq_name(seq), std::process::id()));
    let written = write_version(&temp, &version, state)
        .and_then(|()| std::fs::rename(&temp, dir.join(seq_name(seq))));
    if written.is_err() {
        let _ = std::fs::remove_dir_all(&temp);
    }
    written?;
    // Best effort: a version past the newest KEEP that stays is harmless.
    let all = seqs(&dir);
    for (_, old) in all.iter().take(all.len().saturating_sub(KEEP)) {
        let _ = std::fs::remove_dir_all(old);
    }
    Ok(Some(version))
}

/// Write `version` of `state` into the folder `dir`.
fn write_version(dir: &Path, version: &PanelVersion, state: &PanelState) -> io::Result<()> {
    let meta = serde_json::to_string_pretty(version).expect("a version's record serializes");
    let files = [
        (dir.join(META_FILE), meta.as_bytes()),
        (dir.join(PANEL_FILE), state.panel.as_bytes()),
    ];
    let assets = state.assets.iter();
    let assets = assets.map(|(path, bytes)| (dir.join(ASSETS).join(path), bytes.as_slice()));
    files
        .into_iter()
        .chain(assets)
        .try_for_each(|(path, bytes)| write_atomic(&path, bytes))
}

/// What changed from `previous` to `state`, in a few words.
fn size_note(state: &PanelState, previous: Option<&PanelState>) -> String {
    let (count, what) = match previous {
        Some(previous) => (state.changed_files(previous), "changed"),
        None => (state.files(), "kept"),
    };
    match count {
        1 => format!("1 file {what}"),
        count => format!("{count} files {what}"),
    }
}

/// Put `state` in the project at `root` as the panel `id`: its file, where
/// the state says it is kept, and its assets ([`write_assets`]).
///
/// # Errors
///
/// Any error writing a file or removing an old asset.
pub fn write_state(root: &Path, id: &str, state: &PanelState) -> io::Result<()> {
    write_atomic(
        &panel::panel_path(root, state.storage, id),
        state.panel.as_bytes(),
    )?;
    write_assets(root, state.storage, id, &state.assets)
}

/// Make the panel `id`'s versioned assets, kept in `storage`, exactly
/// `assets`: each written atomically, and every versioned asset it does not
/// have removed. The rest of its folder is left as it is.
///
/// # Errors
///
/// Any error writing or removing a file.
pub fn write_assets(
    root: &Path,
    storage: PanelStorage,
    id: &str,
    assets: &BTreeMap<String, Vec<u8>>,
) -> io::Result<()> {
    let folder = panel_folder(root, storage)(id);
    let gone = read_assets(root, storage, id)
        .into_keys()
        .filter(|path| !assets.contains_key(path))
        .map(|path| std::fs::remove_file(folder.join(path)));
    let written = assets
        .iter()
        .map(|(path, bytes)| write_atomic(&folder.join(path), bytes));
    gone.chain(written).collect()
}

#[cfg(test)]
mod tests;
