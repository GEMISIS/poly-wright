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
//! repository. Folders that only hold what a package manager or a tool
//! made ([`SKIPPED_FOLDERS`]), and a build's output where a build puts it
//! ([`OUTPUT_FOLDERS`]), are left out even with no ignore file,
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

/// Folders only a package manager or a tool fills, which a walk never
/// enters, by name, at any depth.
pub const SKIPPED_FOLDERS: [&str; 17] = [
    ".git",
    MARKER_DIR,
    "node_modules",
    "bower_components",
    "__pycache__",
    ".venv",
    "venv",
    ".tox",
    ".next",
    ".nuxt",
    ".turbo",
    ".parcel-cache",
    ".cache",
    ".gradle",
    ".nyc_output",
    "Pods",
    ".godot",
];

/// Folders a build writes its output to, which a walk never enters where a
/// build puts them: at the project's root, or beside a build's manifest
/// (a crate's `target/` beside its `Cargo.toml`). Elsewhere they are the
/// project's own, such as a Rust `src/build/` module.
pub const OUTPUT_FOLDERS: [&str; 6] = ["target", "build", "dist", "out", "coverage", "DerivedData"];

/// What decides, for a folder a walk reaches, whether to go into it: its
/// path relative to the project root.
pub(crate) type Into = Box<dyn Fn(&str) -> bool + Send + Sync>;

/// A walk of the project at `root` the way git sees it: what its ignore
/// files, git's exclude file and the user's global excludes leave in,
/// whether or not it is a repository; no hidden files, no links, no
/// [`SKIPPED_FOLDERS`] and no [`OUTPUT_FOLDERS`] where a build puts them;
/// at most `depth` folders deep, and only into the folders `into` allows.
/// Each folder's entries come in name order.
pub(crate) fn project_walk(root: &Path, depth: Option<usize>, into: Into) -> ignore::Walk {
    let base = root.to_path_buf();
    WalkBuilder::new(root)
        .hidden(true)
        .parents(false)
        .ignore(true)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .require_git(false)
        .follow_links(false)
        .max_depth(depth)
        .sort_by_file_name(|a, b| a.cmp(b))
        .filter_entry(move |entry| {
            let folder = entry.file_type().is_some_and(|kind| kind.is_dir());
            !folder || entry.depth() == 0 || keeps(&base, entry.path(), &into)
        })
        .build()
}

/// Whether a walk of the project at `root` goes into the folder `path`.
fn keeps(root: &Path, path: &Path, into: &Into) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let output = OUTPUT_FOLDERS.contains(&name.as_ref())
        && path
            .parent()
            .is_some_and(|parent| parent == root || has_manifest(parent));
    !SKIPPED_FOLDERS.contains(&name.as_ref()) && !output && into(&relative(root, path))
}

/// Whether `folder` holds a build's manifest: one of the files the software
/// domain marks projects with.
fn has_manifest(folder: &Path) -> bool {
    let software = super::domains::profile("software").map_or(&[][..], |domain| domain.markers);
    software
        .iter()
        .filter(|marker| !marker.contains('*'))
        .any(|marker| folder.join(marker).is_file())
}

/// `path` relative to `root`, with `/` between its parts.
pub(crate) fn relative(root: &Path, path: &Path) -> String {
    let path = path.strip_prefix(root).unwrap_or(path);
    let parts: Vec<String> = path
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    parts.join("/")
}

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
    let walker = project_walk(root, Some(MAX_SCAN_DEPTH), Box::new(|_| true));
    // Links are neither files nor folders here: they are left out.
    let kept = walker
        .flatten()
        .filter(|entry| entry.depth() > 0)
        .filter_map(|entry| {
            let kind = entry.file_type().filter(|kind| !kind.is_symlink());
            kind.map(|kind| (entry, kind.is_dir()))
        });
    for (entry, dir) in kept {
        if dir {
            found.folders += 1;
            continue;
        }
        if found.files.len() >= limit {
            found.truncated = true;
            return;
        }
        found.files.push(relative(root, entry.path()));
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
