//! Adopting the items a project already keeps, where it keeps them.
//!
//! A project that existed before PolyWright has its own layout: a Rust
//! workspace keeps a crate in each `crates/<name>/`, a game a level in each
//! `levels/<name>.json`. A [`Layout`] with `discover` reads those as items
//! in place rather than asking them to move. Each match of the `discover`
//! glob is one item:
//!
//! - when its last part names a file (`crates/*/Cargo.toml`), the folder
//!   holding that file is the item, named after the folder (`polywright-core`);
//! - when its last part is itself a glob (`levels/*.json`), each file is an
//!   item, named after the file without its extensions (`forest`), and the
//!   folder holding it is the item's folder.
//!
//! The layout's `parts` then say which of the item's files fill each slot,
//! as globs relative to the item's folder (`source = "src/**/*.rs"`), with
//! `{id}` standing for the name the item was found under (`{id}.png`).
//!
//! Globs match part by part: `*` is any run of characters within a part,
//! `?` one character, and a `**` part any number of folders. Hidden files
//! and folders and links are never adopted, and the walk is bounded
//! ([`MAX_ADOPTED_ITEMS`], [`MAX_ADOPTED_FILES`], [`MAX_DEPTH`]).

use std::collections::BTreeSet;
use std::path::Path;

use pipeui_core::path::{ProjectPath, glob_matches};

use super::Layout;
use crate::MARKER_DIR;

/// The most items one layout adopts.
pub const MAX_ADOPTED_ITEMS: usize = 500;

/// The most files one adopted item's slot takes.
pub const MAX_ADOPTED_FILES: usize = 400;

/// How many folders deep a glob is followed.
pub const MAX_DEPTH: usize = 12;

/// One item found on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adopted {
    /// Its id: the name it was found under, as a record id.
    pub id: String,
    /// Its folder, relative to the project root; empty at the root.
    pub dir: String,
    /// Each of its files, with the slot it fills, by slot and then path.
    pub parts: Vec<(String, ProjectPath)>,
}

/// Whether `text` has a wildcard in it.
pub fn is_glob(text: &str) -> bool {
    text.contains(['*', '?', '['])
}

/// `raw` as an item id: ASCII letters, digits, `-` and `_`, anything else
/// a `-`, with none at either end. Empty when nothing is left.
pub fn item_id(raw: &str) -> String {
    let mapped: String = raw
        .chars()
        .map(|c| match c.is_ascii_alphanumeric() || c == '_' {
            true => c,
            false => '-',
        })
        .collect();
    mapped.trim_matches('-').to_owned()
}

impl Layout {
    /// Whether it adopts items already on disk.
    pub fn adopts(&self) -> bool {
        self.discover.is_some()
    }

    /// The folder a new item `id` of an adopting layout lives in, when the
    /// layout says where: `crates/<id>` for `crates/*/Cargo.toml`, and
    /// `levels` for `levels/*.json`. `None` for a layout that adopts
    /// nothing, and for one whose items' folder can't be told from their
    /// id (`packages/**/package.json`).
    pub fn item_dir(&self, id: &str) -> Option<String> {
        let discover = self.discover.as_deref()?;
        let (dirs, last) = discover
            .rsplit_once('/')
            .map_or((Vec::new(), discover), |(dirs, last)| {
                (dirs.split('/').collect::<Vec<&str>>(), last)
            });
        let wild: Vec<usize> = (0..dirs.len()).filter(|at| is_glob(dirs[*at])).collect();
        match (is_glob(last), wild.as_slice()) {
            (true, []) if !dirs.is_empty() => Some(dirs.join("/")),
            (false, [at]) if dirs[*at] == "*" => {
                let mut dirs = dirs.clone();
                dirs[*at] = id;
                Some(dirs.join("/"))
            }
            _ => None,
        }
    }

    /// The items the layout adopts from the project at `root`, with their
    /// files, by the path they were found at; none when it adopts nothing.
    pub fn discover_items(&self, root: &Path) -> Vec<Adopted> {
        self.found(root)
            .into_iter()
            .map(|found| self.with_parts(root, found))
            .collect()
    }

    /// The item `id` the layout adopts from the project at `root`, with its
    /// files; `None` when there is none. Only that item's files are read.
    pub fn discover_item(&self, root: &Path, id: &str) -> Option<Adopted> {
        let found = self.found(root).into_iter().find(|found| found.id == id)?;
        Some(self.with_parts(root, found))
    }

    /// The items the layout's `discover` finds in the project at `root`,
    /// without their files: each with its id, its folder and the name it
    /// was found under. Two found under the same id are told apart by a
    /// number (`web`, `web-2`), and one whose name leaves no id is an
    /// `item`, so every match is adopted, up to [`MAX_ADOPTED_ITEMS`].
    fn found(&self, root: &Path) -> Vec<Found> {
        let Some(discover) = &self.discover else {
            return Vec::new();
        };
        let files_are_items = discover.rsplit('/').next().is_some_and(is_glob);
        let mut seen = BTreeSet::new();
        let mut items = Vec::new();
        for path in walk(root, "", discover, MAX_ADOPTED_ITEMS) {
            let (dir, name) = path.rsplit_once('/').unwrap_or(("", &path));
            let raw = match files_are_items {
                true => name.rsplit_once('.').map_or(name, |(stem, _)| stem),
                false => dir.rsplit('/').next().unwrap_or(dir),
            };
            let base = Some(item_id(raw))
                .filter(|id| !id.is_empty())
                .unwrap_or_else(|| "item".to_owned());
            let id = (1usize..)
                .map(|n| match n {
                    1 => base.clone(),
                    n => format!("{base}-{n}"),
                })
                .find(|id| !seen.contains(id))
                .expect("counting never ends, so a free id is found");
            seen.insert(id.clone());
            items.push(Found {
                id,
                dir: dir.to_owned(),
                raw: raw.to_owned(),
            });
        }
        items
    }

    /// `found`, with the files each of the layout's parts takes.
    fn with_parts(&self, root: &Path, found: Found) -> Adopted {
        let mut parts = Vec::new();
        for (slot, glob) in &self.parts {
            let glob = glob.replace("{id}", &found.raw);
            let files = walk(root, &found.dir, &glob, MAX_ADOPTED_FILES);
            let files = files.iter().filter_map(|file| ProjectPath::new(file).ok());
            parts.extend(files.map(|file| (slot.clone(), file)));
        }
        Adopted {
            id: found.id,
            dir: found.dir,
            parts,
        }
    }
}

/// An item `discover` found, before its files are looked for.
struct Found {
    /// Its id.
    id: String,
    /// Its folder.
    dir: String,
    /// The name it was found under, which `{id}` stands for in its parts.
    raw: String,
}

/// A file `glob` matches, for a new file `name` with the extension `ext`:
/// its `**` parts left out, a `.*` ending made `.<ext>`, and each other `*`
/// made `name`. `None` when no such file can be told from it (a `?` or a
/// `[...]` in it).
pub fn fill(glob: &str, name: &str, ext: &str) -> Option<String> {
    let parts: Vec<String> = glob
        .split('/')
        .filter(|part| *part != "**")
        .map(|part| {
            let part = match part.strip_suffix(".*") {
                Some(stem) => format!("{stem}.{ext}"),
                None => part.to_owned(),
            };
            part.replace('*', name)
        })
        .collect();
    let file = parts.join("/");
    let usable = !file.is_empty() && !is_glob(&file) && glob_matches(glob, &file);
    usable.then_some(file)
}

/// The name of file `n` of a slot of the item `id`: `id` for the first,
/// then `id-2`, `id-3`.
pub fn numbered(id: &str, n: usize) -> String {
    match n {
        0 | 1 => id.to_owned(),
        n => format!("{id}-{n}"),
    }
}

/// Whether an adopting layout's globs are usable: each relative to where
/// it starts, with no empty, `.` or `..` part, and never into PolyWright's
/// own folder; `discover` a glob, and `parts` only beside a `discover`.
pub(super) fn check(layout: &Layout) -> Result<(), String> {
    if let Some(discover) = &layout.discover {
        relative("discover", discover)?;
        if !is_glob(discover) {
            return Err(format!(
                "its layout's discover {discover:?} names one file: use a glob whose every \
                 match is an item, such as \"crates/*/Cargo.toml\" or \"levels/*.json\""
            ));
        }
    } else if !layout.parts.is_empty() {
        return Err(
            "its layout says where an adopted item's parts are, but not how its items are \
             found: add discover"
                .to_owned(),
        );
    }
    for (slot, glob) in &layout.parts {
        relative(&format!("part {slot:?}"), glob)?;
    }
    Ok(())
}

/// Whether the layout's `what`, `glob`, stays inside where it starts.
fn relative(what: &str, glob: &str) -> Result<(), String> {
    let parts: Vec<&str> = glob.split('/').collect();
    let outside = glob.contains('\\')
        || parts.iter().any(|part| matches!(*part, "" | "." | ".."))
        || parts[0].eq_ignore_ascii_case(MARKER_DIR);
    match outside {
        true => Err(format!(
            "its layout's {what} {glob:?} must be a relative glob with \"/\" between its \
             parts, no \".\" or \"..\" part, and nothing in {MARKER_DIR}/"
        )),
        false => Ok(()),
    }
}

/// The files under `base` (relative to `root`, empty for the root itself)
/// that `glob` matches, relative to `root`, sorted, at most `cap`. The
/// walk sees the project as the explorer's scan does
/// ([`crate::project_map::scan`]): what the ignore files leave in, with no
/// hidden files and no build output. It goes only into folders the glob
/// can match below, at most [`MAX_DEPTH`] deep, and stops at `cap`.
pub(crate) fn walk(root: &Path, base: &str, glob: &str, cap: usize) -> Vec<String> {
    let full = match base {
        "" => glob.to_owned(),
        _ => format!("{base}/{glob}"),
    };
    let mut segments: Vec<String> = Vec::new();
    for segment in full.split('/') {
        // `**/**` matches no more than `**`.
        if !(segment == "**" && segments.last().is_some_and(|last| last == "**")) {
            segments.push(segment.to_owned());
        }
    }
    let full = segments.join("/");
    let depth = match segments.iter().any(|segment| segment == "**") {
        true => MAX_DEPTH,
        false => segments.len().min(MAX_DEPTH),
    };
    let into = Box::new(move |folder: &str| could_hold(&segments, folder));
    let mut found = Vec::new();
    let walker = crate::project_map::scan::project_walk(root, Some(depth), into);
    for entry in walker.flatten() {
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let path = crate::project_map::scan::relative(root, entry.path());
        if glob_matches(&full, &path) {
            found.push(path);
            if found.len() >= cap {
                break;
            }
        }
    }
    found.sort();
    found
}

/// Whether the folder `folder` (relative to the root) can hold a match of
/// the glob whose parts are `segments`: each of its parts matches the
/// glob's part in its place, until a `**`.
fn could_hold(segments: &[String], folder: &str) -> bool {
    for (at, part) in folder.split('/').enumerate() {
        match segments.get(at).map(String::as_str) {
            Some("**") => return true,
            // Its last part names files, not folders.
            Some(segment) if at + 1 < segments.len() => {
                if !glob_matches(segment, part) {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests;
