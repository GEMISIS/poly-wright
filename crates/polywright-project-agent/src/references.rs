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
//! A string names a file when it is a `res://` path (an engine's project
//! root, Godot's), or a relative path with a folder to an asset code loads,
//! a picture, a sound, a video, a font or JSON data (`art/hero.png`,
//! `../levels/one.json`), never an archive or a build's output it may make
//! ([`ASSETS`]). URLs, absolute paths and strings with placeholders in them
//! are left alone. A relative
//! path is looked for from the project's root and from the file's own
//! folder. Each one missing is said with where it is named and its fix:
//! the file in the project most like it (the one that landed under a name
//! of its agent's own, or in another format), or that nothing like it is
//! there.

use std::path::{Path, PathBuf};

use leviath_core::mime::MimeRegistry;

/// The prefix of a path from the project's root, as Godot writes one.
pub(crate) const ROOT_PREFIX: &str = "res://";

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

/// The path `text` names, from the project's root (`res://`) or relative,
/// when it names a file at all ([`crate::references`]).
pub(crate) fn named_path<'a>(text: &'a str, registry: &MimeRegistry) -> Option<Named<'a>> {
    if text.contains(PLACEHOLDERS) || text.is_empty() {
        return None;
    }
    if let Some(path) = text.strip_prefix(ROOT_PREFIX) {
        return (!path.is_empty() && !path.ends_with('/')).then_some(Named::Root(path));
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

/// The text files under `root` the project's ignore rules keep, but
/// documents, each from the root.
pub(crate) fn code_files(root: &Path) -> Vec<String> {
    let walk = ignore::WalkBuilder::new(root).build();
    let mut files: Vec<String> = walk
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_some_and(|kind| kind.is_file()))
        .map(|entry| {
            // The walk is of `root`: every path it finds is under it.
            let path = entry.path();
            let path = path.strip_prefix(root).unwrap_or(path);
            path.to_string_lossy().replace('\\', "/")
        })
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
/// the files and their lines go.
pub(crate) fn missing(root: &Path) -> Vec<Missing> {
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
                let Some(path) = named_path(named, &registry) else {
                    continue;
                };
                let tried: Vec<PathBuf> = match path {
                    Named::Root(path) => vec![PathBuf::from(path)],
                    Named::Relative(path) => vec![PathBuf::from(path), folder.join(path)],
                };
                if tried.iter().any(|tried| root.join(tried).exists()) {
                    continue;
                }
                let wanted = tried[0].to_string_lossy().replace('\\', "/");
                found.push(Missing {
                    file: file.clone(),
                    line: at + 1,
                    named: named.to_string(),
                    closest: closest(&wanted, &files),
                });
            }
        }
    }
    found
}

/// The file among `files` most like `wanted`: one whose name starts as
/// its name does, or whose name its name starts as (`frog-hero.png` and
/// `frog-hero-sprite.png`), in the same folder first, then with the same
/// extension, then the shortest.
pub(crate) fn closest(wanted: &str, files: &[String]) -> Option<String> {
    let path = Path::new(wanted);
    let stem = path.file_stem()?.to_string_lossy().to_ascii_lowercase();
    let folder = path.parent();
    let ext = path.extension();
    let alike = files.iter().filter(|file| {
        let other = Path::new(file.as_str())
            .file_stem()
            .and_then(|stem| stem.to_str());
        let other = other.map(str::to_ascii_lowercase).unwrap_or_default();
        !other.is_empty() && (other.starts_with(&stem) || stem.starts_with(&other))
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
