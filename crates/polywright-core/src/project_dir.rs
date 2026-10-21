//! A project's folders as the file browser lists and changes them, on the
//! worker.
//!
//! Everything stays inside the project. A path is `""` (the project
//! itself) or relative plain names, `/`-separated ([`refusal`]), and a
//! folder is listed only when it is still inside the project once links
//! are followed. The browser shows everything, `.git` and build output
//! too, but changes nothing inside `.git`, which belongs to version
//! control ([`project_file::refusal`]). A rename or a deletion acts on a
//! link itself, never on where it leads.

use std::fs::OpenOptions;
use std::io;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::project::{Entry, EntryKind};
use crate::project_file::{self, in_git, in_git_refusal};

/// The most entries a listing carries. A larger folder says how many it
/// has.
pub const MAX_LISTED: usize = 5_000;

/// A folder's entries: folders first, then by name ignoring case. A link
/// is listed as what it leads to; one that leads nowhere, as
/// [`EntryKind::Other`]. Names that are not UTF-8 are left out, since no
/// path can name them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listing {
    /// The entries, at most [`MAX_LISTED`] of them.
    pub entries: Vec<Entry>,
    /// How many entries the folder has: more than `entries` holds when it
    /// has more than [`MAX_LISTED`].
    pub total: usize,
}

/// The path of `name` in the folder `dir` (`""` for the project itself).
pub fn child(dir: &str, name: &str) -> String {
    match dir.is_empty() {
        true => name.to_owned(),
        false => format!("{dir}/{name}"),
    }
}

/// The folder holding `path`: `""` for one at the top.
pub fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// The last part of `path`.
pub fn name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

/// Where `path` is once `from` moves to `to`: the same place inside it,
/// or `path` itself when it isn't inside `from`.
pub fn moved(path: &str, from: &str, to: &str) -> String {
    match path.strip_prefix(from) {
        Some(rest) if within(path, from) => format!("{to}{rest}"),
        _ => path.to_owned(),
    }
}

/// Whether `path` is `dir` or inside it.
pub fn within(path: &str, dir: &str) -> bool {
    dir.is_empty() || path == dir || path.strip_prefix(dir).is_some_and(|r| r.starts_with('/'))
}

/// Why `path` is not a place the browser shows, or `None` when it is: the
/// project itself (`""`), or relative plain names, `/`-separated.
pub fn refusal(path: &str) -> Option<String> {
    let plain = !path.contains('\\')
        && Path::new(path)
            .components()
            .all(|part| matches!(part, Component::Normal(_)));
    (!plain).then(|| format!("{path} isn't inside the project."))
}

/// Why `name` can't be a file's or a folder's new name, or `None` when it
/// can: something other than spaces, without `/` or `\`, and not `.` or
/// `..`.
pub fn name_refusal(name: &str) -> Option<&'static str> {
    if name.trim().is_empty() {
        Some("A name can't be empty.")
    } else if name.contains(['/', '\\']) {
        Some("A name can't contain / or \\.")
    } else if name == "." || name == ".." {
        Some("That name is taken by the system.")
    } else {
        None
    }
}

/// The project at `root` and the folder `dir` in it, both where they
/// really are once links are followed.
fn folder(root: &Path, dir: &str) -> Result<(PathBuf, PathBuf), String> {
    if let Some(why) = refusal(dir) {
        return Err(why);
    }
    let root = dunce::canonicalize(root).map_err(|e| format!("The project can't be read: {e}."))?;
    let real = dunce::canonicalize(root.join(dir)).map_err(|e| cannot_read(dir, &e))?;
    match real.starts_with(&root) {
        true => Ok((root, real)),
        false => Err(format!("{dir} leads outside the project.")),
    }
}

/// List the folder `dir` of the project at `root`.
///
/// # Errors
///
/// Why it can't be listed, in words the user can act on: a path refused
/// ([`refusal`]), one that leads outside the project, or a folder that is
/// gone or can't be read.
pub fn list(root: &Path, dir: &str) -> Result<Listing, String> {
    let (_, real) = folder(root, dir)?;
    let read = std::fs::read_dir(&real).map_err(|e| cannot_read(dir, &e))?;
    // A name that isn't UTF-8 is left out: no path can name it.
    let mut entries: Vec<Entry> = read
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok();
            name.map(|name| entry_of(name, &entry))
        })
        .collect();
    entries.sort_by_cached_key(|entry| {
        let folder = entry.kind == EntryKind::Dir;
        (!folder, entry.name.to_lowercase(), entry.name.clone())
    });
    let total = entries.len();
    entries.truncate(MAX_LISTED);
    Ok(Listing { entries, total })
}

/// `entry`, called `name`, as listed, following a link to see what it
/// leads to.
fn entry_of(name: String, entry: &std::fs::DirEntry) -> Entry {
    let kind = match entry.file_type() {
        Ok(kind) if !kind.is_symlink() => EntryKind::classify(kind.is_dir(), kind.is_file()),
        _ => std::fs::metadata(entry.path()).map_or(EntryKind::Other, |meta| {
            EntryKind::classify(meta.is_dir(), meta.is_file())
        }),
    };
    Entry { name, kind }
}

/// Where a path to change is: its folder, where it really is, and its own
/// name, so a link is changed itself.
struct Place {
    /// Its folder, links followed.
    dir: PathBuf,
    /// Its name.
    name: String,
}

impl Place {
    /// Its full path.
    fn full(&self) -> PathBuf {
        self.dir.join(&self.name)
    }

    /// Whether its folder lists exactly its name, in this letter case.
    fn listed(&self) -> bool {
        std::fs::read_dir(&self.dir).is_ok_and(|dir| {
            dir.filter_map(Result::ok)
                .any(|entry| entry.file_name() == self.name.as_str())
        })
    }
}

/// Where `path` in the project at `root` is, to change it: refused when
/// [`project_file::refusal`] refuses it, when its folder leads outside the
/// project, or when its folder is inside `.git` once links are followed.
fn changeable(root: &Path, path: &str) -> Result<Place, String> {
    if let Some(why) = project_file::refusal(path) {
        return Err(why);
    }
    let (root, dir) = folder(root, parent(path))?;
    if dir.strip_prefix(&root).is_ok_and(in_git) {
        return Err(in_git_refusal(path));
    }
    Ok(Place {
        dir,
        name: name(path).to_owned(),
    })
}

/// Make an empty file, or a folder when `folder`, at `path` in the project
/// at `root`.
///
/// # Errors
///
/// Why it wasn't made: a path refused, something already there, or a
/// write that failed.
pub fn create(root: &Path, path: &str, folder: bool) -> Result<(), String> {
    let full = changeable(root, path)?.full();
    let made = match folder {
        true => std::fs::create_dir(&full),
        false => OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&full)
            .map(drop),
    };
    made.map_err(|e| match e.kind() {
        io::ErrorKind::AlreadyExists => already(path),
        _ => format!("Couldn't make {path}: {e}."),
    })
}

/// Rename (or move) `from` to `to` in the project at `root`. A change of
/// letter case alone is a rename, even where the system ignores case.
///
/// # Errors
///
/// Why it wasn't renamed: a path refused, something already at `to`,
/// `from` gone, or a rename that failed.
pub fn rename(root: &Path, from: &str, to: &str) -> Result<(), String> {
    let source = changeable(root, from)?;
    let target = changeable(root, to)?;
    if target.listed() {
        return Err(already(to));
    }
    std::fs::rename(source.full(), target.full())
        .map_err(|e| format!("Couldn't rename {from}: {e}."))
}

/// Delete `path` from the project at `root` for good: a folder with
/// everything in it, a link without what it leads to.
///
/// # Errors
///
/// Why it wasn't deleted: a path refused, nothing there, or a removal that
/// failed.
pub fn delete(root: &Path, path: &str) -> Result<(), String> {
    let full = changeable(root, path)?.full();
    let meta = full.symlink_metadata().map_err(|e| cannot_read(path, &e))?;
    let removed = match meta.is_dir() {
        true => std::fs::remove_dir_all(&full),
        false => std::fs::remove_file(&full),
    };
    removed.map_err(|e| format!("Couldn't delete {path}: {e}."))
}

/// Why `path` couldn't be read.
fn cannot_read(path: &str, error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::NotFound => format!("{path} isn't there any more."),
        _ => format!("Couldn't read {path}: {error}."),
    }
}

/// Why nothing new goes at `path`.
fn already(path: &str) -> String {
    format!("There's already something called {} there.", name(path))
}

#[cfg(test)]
mod tests;
