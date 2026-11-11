//! The files a project's code names that aren't there: part of the gap
//! review ([`crate::gaps`]).
//!
//! Code written beside the media it loads guesses its paths, and a guess
//! that misses fails only when the code runs, if then: a sprite that never
//! shows, a level with no music. The check is exact and needs no model: it
//! reads every text file of the project the project's ignore rules keep
//! (hidden folders, PolyWright's own among them, are left out, and so are
//! documents, which describe rather than load), takes each quoted string
//! that names a file, and looks for it.
//!
//! A string names a file when it is a path from the project's root, in
//! the project's own root prefix ([`crate::roots`]: its setting, or what
//! its code shows), or a relative path with a folder to an asset code
//! loads, a picture, a sound, a video, a font or JSON data
//! (`art/hero.png`, `../levels/one.json`), never an archive or a build's
//! output it may make ([`ASSETS`]). URLs, other absolute paths and strings
//! with placeholders in them are left alone. A relative
//! path is looked for from the project's root and from the file's own
//! folder. A path landing would leave out ([`polywright_landing::skips`]:
//! into a folder the project's ignore files leave out, a tool's tagged
//! cache, `.git`) is never the project's own file, so it is never missing:
//! live run 14's gap review reported twelve, the files an engine writes
//! beside each asset naming their copies in its cache.
//!
//! A vendored package is never the project's own either, and is not read
//! at all. Live run 15's Godot setup vendored GUT into `addons/gut/`, and
//! the gap review reported twelve files named from inside it, one of them
//! GUT's own test placeholder (`res://some_dir/another_dir/file_does_not.exist`).
//! A folder is vendored when its own packaging file shows it is a package
//! someone else made ([`PACKAGES`]: `plugin.cfg` under `addons/`,
//! `package.json` under `node_modules/`, `.cargo-checksum.json` or
//! `composer.json` under `vendor/`, at any depth, so `@scope/pkg` counts),
//! or when Godot's own record says so: `project.godot`'s `[editor_plugins]`
//! `enabled=` list, which names a plugin even when its file was lost. No
//! scaffold manifest is consulted: the scaffolder keeps none of what it
//! installed, and the folder itself is the better evidence. Each one
//! missing is
//! said with where it is
//! named and its fix: the file in the project most like it (the one that
//! landed under a name of its agent's own, or in another format of its
//! type), or that nothing like it is there ([`closest`]).

use std::path::{Path, PathBuf};

use leviath_core::mime::MimeRegistry;

use crate::roots::Roots;

/// The largest file read for the names it holds, in bytes.
pub(crate) const MAX_READ: u64 = 512 * 1024;

/// The extensions of documents, which describe files rather than load them.
pub(crate) const DOCUMENTS: [&str; 5] = ["md", "markdown", "txt", "rst", "adoc"];

/// What a gap line about a missing file says between the name and its fix:
/// the gap notice tells these apart from the panels' gaps by it.
pub(crate) const NOT_THERE: &str = ", which isn't in the project";

/// The media families of the files a relative path is checked for: what
/// code loads. Other files a relative path names (an export's archive, a
/// build's output) may be made by running it.
pub(crate) const ASSETS: [&str; 4] = ["image/", "audio/", "video/", "font/"];

/// The data type a relative path is checked for besides the media.
pub(crate) const DATA: &str = "application/json";

/// The characters that make a string a pattern or a template, not a path.
const PLACEHOLDERS: [char; 10] = ['*', '?', '{', '}', '%', '$', '<', '>', '\\', ' '];

/// A file the project's code names that isn't there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Missing {
    /// The file that names it, from the project's root.
    pub(crate) file: String,
    /// The line it is named on, from one.
    pub(crate) line: usize,
    /// The name as the code writes it.
    pub(crate) named: String,
    /// The file in the project most like it, from the project's root.
    pub(crate) closest: Option<String>,
}

impl Missing {
    /// The gap it is, in words, with its fix.
    pub(crate) fn words(&self) -> String {
        let at = format!(
            "{}:{} names {}{NOT_THERE}",
            self.file, self.line, self.named
        );
        match &self.closest {
            Some(closest) => format!(
                "{at}: {closest} is the file like it that is; ask the coder to load that one."
            ),
            None => format!(
                "{at}, and nothing like it is: have its agent make it, or ask the coder to stop \
                 loading it."
            ),
        }
    }
}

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

/// The path `text` names, from the project's root (in its prefix, `roots`)
/// or relative, when it names a file at all ([`crate::references`]): one
/// from the root names a file, with its extension (`/api/users` is a
/// route, not a file).
pub(crate) fn named_path<'a>(
    text: &'a str,
    registry: &MimeRegistry,
    roots: &Roots,
) -> Option<Named<'a>> {
    if text.contains(PLACEHOLDERS) || text.is_empty() {
        return None;
    }
    if let Some(path) = roots.strip(text) {
        let file = path.rsplit('/').next().unwrap_or(path);
        let named = file
            .rsplit_once('.')
            .is_some_and(|(stem, ext)| !stem.is_empty() && !ext.is_empty());
        return named.then_some(Named::Root(path));
    }
    let relative = !text.contains("://") && !text.starts_with(['/', '~']);
    let file = text.rsplit('/').next().unwrap_or(text);
    let asset = registry.from_name(file).is_some_and(|mime| {
        let mime = mime.as_str();
        ASSETS.iter().any(|family| mime.starts_with(family)) || mime == DATA
    });
    (relative && text.contains('/') && asset).then_some(Named::Relative(text))
}

/// A path a string names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Named<'a> {
    /// From the project's root.
    Root(&'a str),
    /// From the project's root or the naming file's folder.
    Relative(&'a str),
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

/// The files the code under `root` names that aren't there, in the order
/// the files and their lines go; paths from the root are those in the
/// project's prefix (`roots`).
pub(crate) fn missing(root: &Path, roots: &Roots) -> Vec<Missing> {
    let registry = MimeRegistry::builtin();
    let files = code_files(root);
    let mut found = Vec::new();
    for file in files.iter().filter(|file| !document(file)) {
        let Some(text) = small_text(&root.join(file)) else {
            continue;
        };
        let folder = Path::new(file).parent().unwrap_or(Path::new(""));
        for (at, line) in text.lines().enumerate() {
            for named in quoted(line) {
                let Some(path) = named_path(named, &registry, roots) else {
                    continue;
                };
                let tried: Vec<PathBuf> = match path {
                    Named::Root(path) => vec![PathBuf::from(path)],
                    Named::Relative(path) => vec![PathBuf::from(path), folder.join(path)],
                };
                if tried.iter().any(|tried| root.join(tried).exists()) {
                    continue;
                }
                // A file landing leaves out is never the project's own.
                let skipped = tried
                    .iter()
                    .filter_map(|tried| within(tried))
                    .any(|tried| polywright_landing::skips(root, &tried));
                if skipped {
                    continue;
                }
                let wanted = tried[0].to_string_lossy().replace('\\', "/");
                found.push(Missing {
                    file: file.clone(),
                    line: at + 1,
                    named: named.to_string(),
                    closest: closest(&wanted, &files, &registry),
                });
            }
        }
    }
    found
}

/// `path`, from the project's root, with its `.` and `..` parts worked
/// out (`scripts/../levels/a.json` is `levels/a.json`), `/` between its
/// parts; `None` when it leaves the root.
fn within(path: &Path) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    for part in path.components() {
        match part {
            std::path::Component::Normal(name) => parts.push(name.to_string_lossy().into()),
            std::path::Component::ParentDir => {
                parts.pop()?;
            }
            _ => {}
        }
    }
    Some(parts.join("/"))
}

/// The words of a file name's stem, lowercase: `Frog_Hero-sprite` is
/// `frog`, `hero` and `sprite`.
fn words(stem: &str) -> Vec<String> {
    let split = stem.split(|c: char| !c.is_ascii_alphanumeric());
    split
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect()
}

/// The type of the file `name` for [`closest`]: its media family
/// (`image`, `audio`) when `registry` knows its extension, else the
/// extension itself.
fn type_of(name: &Path, registry: &MimeRegistry) -> Option<String> {
    let file = name
        .file_name()
        .and_then(|file| file.to_str())
        .unwrap_or_default();
    let known = registry.from_name(file).map(|mime| mime.kind().to_owned());
    let ext = || {
        name.extension()
            .map(|ext| ext.to_string_lossy().to_lowercase())
    };
    known.or_else(ext)
}

/// The file among `files` most like `wanted`: one of its type
/// ([`type_of`]: a picture for a picture, in any format), whose name's
/// words begin as its name's do or that its name's words begin as
/// (`frog-hero.png` and `frog-hero-sprite.png`, never `heroine.png` for
/// `hero.png`), in the same folder first, then with the same extension,
/// then the shortest. `None` when no file is like it: live run 14's gap
/// review offered `data/character/frog-hero.json` for a picture Godot
/// imports.
pub(crate) fn closest(wanted: &str, files: &[String], registry: &MimeRegistry) -> Option<String> {
    let path = Path::new(wanted);
    let own = words(&path.file_stem()?.to_string_lossy());
    let kind = type_of(path, registry)?;
    let folder = path.parent();
    let ext = path.extension();
    let alike = files.iter().filter(|file| {
        let other = Path::new(file.as_str());
        let theirs = words(&other.file_stem().unwrap_or_default().to_string_lossy());
        let named = !theirs.is_empty() && !own.is_empty();
        let begins = named && (theirs.starts_with(&own) || own.starts_with(&theirs));
        begins && type_of(other, registry).as_ref() == Some(&kind)
    });
    alike
        .min_by_key(|file| {
            let other = Path::new(file.as_str());
            (
                other.parent() != folder,
                other.extension() != ext,
                file.len(),
            )
        })
        .cloned()
}

#[cfg(test)]
mod tests;
