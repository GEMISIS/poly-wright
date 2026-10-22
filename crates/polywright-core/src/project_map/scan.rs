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
//! It walks the project the way git sees it: what its `.gitignore` and
//! `.ignore` files, git's exclude file and the user's global excludes
//! leave out is not the project's, whether or not the folder is a
//! repository. Folders that only hold what a build, a package manager or
//! a tool made ([`SKIPPED_FOLDERS`]) are left out even with no ignore file,
//! so a Rust project's `target/` or a web app's `node_modules/` never fill
//! the scan.

use std::collections::BTreeMap;
use std::path::Path;

use ignore::WalkBuilder;

use crate::MARKER_DIR;

/// The most files a scan lists.
pub const MAX_SCAN_FILES: usize = 20_000;

/// How many folders deep a scan walks.
pub const MAX_SCAN_DEPTH: usize = 16;

/// Folders a build, a package manager or a tool fills, which a scan never
/// walks, by name, at any depth.
pub const SKIPPED_FOLDERS: [&str; 22] = [
    ".git",
    MARKER_DIR,
    "target",
    "node_modules",
    "bower_components",
    "__pycache__",
    ".venv",
    "venv",
    ".tox",
    "dist",
    "build",
    ".next",
    ".nuxt",
    ".turbo",
    ".parcel-cache",
    ".cache",
    ".gradle",
    "coverage",
    ".nyc_output",
    "Pods",
    "DerivedData",
    ".godot",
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
    walk(root, limit, &mut found);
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

/// Walk the project at `root` into `found`, at most `limit` files: the
/// hidden entries at its root as evidence, then everything its ignore
/// files leave in that is not hidden and not in a [`SKIPPED_FOLDERS`].
fn walk(root: &Path, limit: usize, found: &mut Scan) {
    let shown = entries(root, "").into_iter().map(|(name, _)| name);
    found
        .hidden
        .extend(shown.filter(|name| name.starts_with('.') && name != MARKER_DIR));
    let walker = WalkBuilder::new(root)
        .hidden(true)
        .parents(false)
        .ignore(true)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .require_git(false)
        .follow_links(false)
        .max_depth(Some(MAX_SCAN_DEPTH))
        .sort_by_file_name(|a, b| a.cmp(b))
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy();
            !SKIPPED_FOLDERS.contains(&name.as_ref())
        })
        .build();
    for entry in walker.flatten().filter(|entry| entry.depth() > 0) {
        let kind = entry.file_type();
        if kind.is_some_and(|kind| kind.is_dir()) {
            found.folders += 1;
        } else if kind.is_some_and(|kind| kind.is_file()) {
            if found.files.len() >= limit {
                found.truncated = true;
                return;
            }
            let path = entry.path().strip_prefix(root).unwrap_or(entry.path());
            let parts: Vec<String> = path
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect();
            found.files.push(parts.join("/"));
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
