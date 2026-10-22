//! The explorer's cheap first pass: every file in the project, counted.
//!
//! Before any model reads a project, PolyWright walks it once: every
//! folder, every file's path and extension, and the hidden files that say
//! how it is kept (`.git`, `.github/workflows`). It never reads a file's
//! contents, so it costs the same for a folder of footage as for one of
//! notes, and it is bounded ([`MAX_SCAN_FILES`], [`MAX_SCAN_DEPTH`]). The
//! explorer's model then spends its reads on what the files mean, not on
//! listing them.
//!
//! Folders that only hold what a build or a package manager made
//! ([`SKIPPED_FOLDERS`]) are counted as folders and not walked.

use std::collections::BTreeMap;
use std::path::Path;

use crate::MARKER_DIR;

/// The most files a scan lists.
pub const MAX_SCAN_FILES: usize = 20_000;

/// How many folders deep a scan walks.
pub const MAX_SCAN_DEPTH: usize = 16;

/// Folders a build or a package manager fills, which a scan does not walk.
pub const SKIPPED_FOLDERS: [&str; 6] = [
    "node_modules",
    "target",
    "__pycache__",
    "venv",
    "Pods",
    "DerivedData",
];

/// The hidden folders whose files are evidence of how a project is kept:
/// its continuous integration.
pub const EVIDENCE_FOLDERS: [&str; 3] = [".github/workflows", ".circleci", ".buildkite"];

/// Every file in a project, by path.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scan {
    /// Every file that is not hidden, relative to the project root, with
    /// `/` between its parts, sorted.
    pub files: Vec<String>,
    /// How many folders it walked, the root left out.
    pub folders: usize,
    /// The hidden files and folders at the root (`.git`, `.gitlab-ci.yml`),
    /// and the files in the [`EVIDENCE_FOLDERS`], by path.
    pub hidden: Vec<String>,
    /// How many files of each extension it has (see
    /// `extension_counts` in the domains module).
    pub extensions: BTreeMap<String, usize>,
    /// Whether it stopped at [`MAX_SCAN_FILES`] before it saw everything.
    pub truncated: bool,
}

/// Scan the project at `root`, listing at most [`MAX_SCAN_FILES`] files.
pub fn scan(root: &Path) -> Scan {
    scan_at_most(root, MAX_SCAN_FILES)
}

/// Scan the project at `root`, listing at most `limit` files.
pub fn scan_at_most(root: &Path, limit: usize) -> Scan {
    let mut found = Scan::default();
    walk(root, "", 0, limit, &mut found);
    for folder in EVIDENCE_FOLDERS {
        for (name, dir) in entries(root, folder) {
            if !dir {
                found.hidden.push(format!("{folder}/{name}"));
            }
        }
    }
    found.files.sort();
    found.hidden.sort();
    found.extensions = super::domains::extension_counts(found.files.iter());
    found
}

/// Walk the folder `at` (relative to `root`) into `found`.
fn walk(root: &Path, at: &str, depth: usize, limit: usize, found: &mut Scan) {
    for (name, dir) in entries(root, at) {
        let path = match at {
            "" => name.clone(),
            _ => format!("{at}/{name}"),
        };
        if name.starts_with('.') {
            if at.is_empty() && name != MARKER_DIR {
                found.hidden.push(path);
            }
            continue;
        }
        if found.files.len() >= limit {
            found.truncated = true;
            return;
        }
        match dir {
            true => {
                found.folders += 1;
                if depth < MAX_SCAN_DEPTH && !SKIPPED_FOLDERS.contains(&name.as_str()) {
                    walk(root, &path, depth + 1, limit, found);
                }
            }
            false => found.files.push(path),
        }
    }
}

/// What the folder `at` holds, by name, with whether each is a folder;
/// links are left out. Empty when it can't be read.
pub(crate) fn entries(root: &Path, at: &str) -> Vec<(String, bool)> {
    let mut entries: Vec<(String, bool)> = std::fs::read_dir(root.join(at))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let kind = entry.file_type().ok().filter(|kind| !kind.is_symlink());
            kind.map(|kind| {
                (
                    entry.file_name().to_string_lossy().into_owned(),
                    kind.is_dir(),
                )
            })
        })
        .collect();
    entries.sort();
    entries
}
