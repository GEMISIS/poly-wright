//! The project's own code files, and the quoted strings in them.
//!
//! What the project's code reads is read off its text files the project's
//! ignore rules keep (hidden folders, PolyWright's own among them, are left
//! out, and so are documents, which describe rather than load): which of
//! an item's values it reads ([`crate::tuning`]), and the root prefix its
//! paths are written in ([`crate::roots`]).
//!
//! A vendored package is never the project's own, and is not read at all.
//! Live run 15's Godot setup vendored GUT into `addons/gut/`, and twelve
//! files named from inside it were taken for the project's, one of them
//! GUT's own test placeholder. A folder is vendored when its own packaging
//! file shows it is a package someone else made ([`PACKAGES`]:
//! `plugin.cfg` under `addons/`, `package.json` under `node_modules/`,
//! `.cargo-checksum.json` or `composer.json` under `vendor/`, at any
//! depth, so `@scope/pkg` counts), or when Godot's own record says so:
//! `project.godot`'s `[editor_plugins]` `enabled=` list, which names a
//! plugin even when its file was lost.

use std::path::Path;

/// The largest file read for the names it holds, in bytes.
pub(crate) const MAX_READ: u64 = 512 * 1024;

/// The extensions of documents, which describe files rather than load them.
pub(crate) const DOCUMENTS: [&str; 5] = ["md", "markdown", "txt", "rst", "adoc"];

/// The quoted strings on `line`: between a pair of `"` or of `'`.
pub(crate) fn quoted(line: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut open: Option<(char, usize)> = None;
    for (at, c) in line.char_indices() {
        match open {
            None if c == '"' || c == '\'' => open = Some((c, at + c.len_utf8())),
            Some((quote, start)) if c == quote => {
                found.extend(line.get(start..at));
                open = None;
            }
            _ => {}
        }
    }
    found
}

/// The folders a package is installed into, and the files that show a
/// folder of one is a package of its own: an addon's `plugin.cfg`, an npm
/// package's `package.json`, a vendored crate's `.cargo-checksum.json` or a
/// composer package's `composer.json`.
pub(crate) const PACKAGES: [(&str, &[&str]); 3] = [
    ("addons", &["plugin.cfg"]),
    ("node_modules", &["package.json"]),
    ("vendor", &[".cargo-checksum.json", "composer.json"]),
];

/// The folders `project.godot` enables as editor plugins
/// (`enabled=PackedStringArray("res://addons/gut/plugin.cfg")`), from the
/// project's root: Godot's own record of what is installed.
fn enabled_plugins(root: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(root.join("project.godot")).unwrap_or_default();
    let mut section = "";
    let mut folders = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            section = line;
        } else if section == "[editor_plugins]" && line.starts_with("enabled=") {
            for named in quoted(line) {
                let path = named.strip_prefix("res://").unwrap_or(named);
                folders.extend(path.rsplit_once('/').map(|(folder, _)| folder.to_owned()));
            }
        }
    }
    folders
}

/// Whether the folder `dir`, from `root`, is a vendored package: Godot
/// enables it as a plugin (`plugins`), or it holds the packaging file of
/// a container ([`PACKAGES`]) that is somewhere above it, so scoped
/// (`node_modules/@scope/pkg`) and nested (`vendor/<vendor>/<pkg>`)
/// packages count. The walk prunes at the first folder that is one.
fn is_package(root: &Path, dir: &str, plugins: &[String]) -> bool {
    if plugins.iter().any(|plugin| plugin == dir) {
        return true;
    }
    let parts: Vec<&str> = dir.split('/').collect();
    let above = &parts[..parts.len() - 1];
    PACKAGES.iter().any(|(container, markers)| {
        above.contains(container)
            && markers
                .iter()
                .any(|marker| root.join(dir).join(marker).is_file())
    })
}

/// The files under `root` the project's ignore rules keep, as landing
/// reads them ([`polywright_landing::skips`]), not hidden and not vendored
/// ([`is_package`]), each from the root. A vendored folder is pruned the
/// moment the walk meets it, so a `node_modules` is never entered. The
/// other readers of these files (the root prefix, the fields the code
/// reads) leave it out too, which is intended: a vendored addon's `res://`
/// paths say nothing about how the project's own code loads files.
pub(crate) fn code_files(root: &Path) -> Vec<String> {
    let rel = |path: &Path| {
        // The walk is of `root`: every path it finds is under it.
        let path = path.strip_prefix(root).unwrap_or(path);
        path.to_string_lossy().replace('\\', "/")
    };
    let plugins = enabled_plugins(root);
    let walk = ignore::WalkBuilder::new(root)
        .filter_entry({
            let root = root.to_path_buf();
            move |entry| {
                let dir = entry.file_type().is_some_and(|kind| kind.is_dir());
                let path = entry.path().strip_prefix(&root).unwrap_or(entry.path());
                let path = path.to_string_lossy().replace('\\', "/");
                !(dir && !path.is_empty() && is_package(&root, &path, &plugins))
            }
        })
        .build();
    let mut files: Vec<String> = walk
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_some_and(|kind| kind.is_file()))
        .map(|entry| rel(entry.path()))
        .filter(|file| !polywright_landing::skips(root, file))
        .collect();
    files.sort();
    files
}

/// The text of the file at `path`, when it is text no larger than
/// [`MAX_READ`].
pub(crate) fn small_text(path: &Path) -> Option<String> {
    let small = std::fs::metadata(path).is_ok_and(|meta| meta.len() <= MAX_READ);
    small.then(|| std::fs::read_to_string(path).ok()).flatten()
}

/// Whether `file` is a document ([`DOCUMENTS`]).
pub(crate) fn document(file: &str) -> bool {
    let ext = Path::new(file).extension().and_then(|ext| ext.to_str());
    ext.is_some_and(|ext| DOCUMENTS.contains(&ext.to_ascii_lowercase().as_str()))
}

#[cfg(test)]
mod tests;
