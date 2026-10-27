//! Walking a project the way git sees it: what its `.gitignore` and
//! `.ignore` files, git's exclude file and the user's global excludes leave
//! in, whether or not the folder is a repository. Folders only a package
//! manager or a tool fills ([`SKIPPED_FOLDERS`]), and a build's output
//! where a build puts it ([`OUTPUT_FOLDERS`]), are left out even with no
//! ignore file.

use std::path::Path;

use ignore::WalkBuilder;

use crate::MARKER_DIR;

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

/// The files that mark a folder as a piece of software (a build's
/// manifest); a `*` matches any name.
pub const SOFTWARE_MARKERS: [&str; 18] = [
    "Cargo.toml",
    "package.json",
    "pyproject.toml",
    "setup.py",
    "go.mod",
    "Gemfile",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "CMakeLists.txt",
    "Makefile",
    "Package.swift",
    "composer.json",
    "pubspec.yaml",
    "mix.exs",
    "deno.json",
    "*.csproj",
    "*.sln",
];

/// What decides, for a folder a walk reaches, whether to go into it: its
/// path relative to the project root.
pub type Into = Box<dyn Fn(&str) -> bool + Send + Sync>;

/// A walk of the project at `root` the way git sees it: what its ignore
/// files, git's exclude file and the user's global excludes leave in,
/// whether or not it is a repository; no hidden files, no links, no
/// [`SKIPPED_FOLDERS`] and no [`OUTPUT_FOLDERS`] where a build puts them;
/// at most `depth` folders deep, and only into the folders `into` allows.
/// Each folder's entries come in name order.
pub fn project_walk(root: &Path, depth: Option<usize>, into: Into) -> ignore::Walk {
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

/// Whether `folder` holds a build's manifest: one of the
/// [`SOFTWARE_MARKERS`] that names one file.
fn has_manifest(folder: &Path) -> bool {
    SOFTWARE_MARKERS
        .iter()
        .filter(|marker| !marker.contains('*'))
        .any(|marker| folder.join(marker).is_file())
}

/// `path` relative to `root`, with `/` between its parts.
pub fn relative(root: &Path, path: &Path) -> String {
    let path = path.strip_prefix(root).unwrap_or(path);
    let parts: Vec<String> = path
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    parts.join("/")
}
