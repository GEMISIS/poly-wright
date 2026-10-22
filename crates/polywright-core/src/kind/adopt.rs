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
        let segments: Vec<&str> = self.discover.as_deref()?.split('/').collect();
        let (last, dirs) = segments.split_last()?;
        let wild: Vec<usize> = (0..dirs.len()).filter(|at| is_glob(dirs[*at])).collect();
        match (is_glob(last), wild.as_slice()) {
            (true, []) if !dirs.is_empty() => Some(dirs.join("/")),
            (false, [at]) if dirs[*at] == "*" => {
                let mut dirs: Vec<&str> = dirs.to_vec();
                dirs[*at] = id;
                Some(dirs.join("/"))
            }
            _ => None,
        }
    }

    /// The items the layout adopts from the project at `root`, by the path
    /// they were found at; none when it adopts nothing. Two found under
    /// the same id keep the first.
    pub fn discover_items(&self, root: &Path) -> Vec<Adopted> {
        let Some(discover) = &self.discover else {
            return Vec::new();
        };
        let files_are_items = discover.rsplit('/').next().is_some_and(is_glob);
        let mut seen = BTreeSet::new();
        let mut items = Vec::new();
        for path in walk(root, "", discover, MAX_ADOPTED_ITEMS) {
            let (dir, name) = path.rsplit_once('/').unwrap_or(("", &path));
            let raw = match files_are_items {
                true => name.split('.').next().unwrap_or(name),
                false => dir.rsplit('/').next().unwrap_or(dir),
            };
            let id = item_id(raw);
            if id.is_empty() || !seen.insert(id.clone()) {
                continue;
            }
            let mut parts = Vec::new();
            for (slot, glob) in &self.parts {
                let glob = glob.replace("{id}", raw);
                let files = walk(root, dir, &glob, MAX_ADOPTED_FILES);
                let files = files.iter().filter_map(|file| ProjectPath::new(file).ok());
                parts.extend(files.map(|file| (slot.clone(), file)));
            }
            items.push(Adopted {
                id,
                dir: dir.to_owned(),
                parts,
            });
        }
        items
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
/// that `glob` matches, relative to `root`, sorted, at most `cap`.
pub(crate) fn walk(root: &Path, base: &str, glob: &str, cap: usize) -> Vec<String> {
    let segments: Vec<&str> = glob.split('/').collect();
    let mut found = Vec::new();
    step(root, base, &segments, 0, &mut found);
    found.sort();
    found.dedup();
    found.truncate(cap);
    found
}

/// Follow `rest` of a glob from the folder `at`, adding the files it
/// matches to `found`.
fn step(root: &Path, at: &str, rest: &[&str], depth: usize, found: &mut Vec<String>) {
    let Some((first, more)) = rest.split_first() else {
        return;
    };
    if depth > MAX_DEPTH {
        return;
    }
    let entries = entries(root, at);
    if *first == "**" {
        step(root, at, more, depth, found);
        for (name, _) in entries.iter().filter(|(_, dir)| *dir) {
            step(root, &join(at, name), rest, depth + 1, found);
        }
        return;
    }
    for (name, dir) in entries.iter().filter(|(name, _)| glob_matches(first, name)) {
        let path = join(at, name);
        match (more.is_empty(), dir) {
            (true, false) => found.push(path),
            (false, true) => step(root, &path, more, depth + 1, found),
            _ => {}
        }
    }
}

/// `name` in the folder `at`.
fn join(at: &str, name: &str) -> String {
    match at {
        "" => name.to_owned(),
        _ => format!("{at}/{name}"),
    }
}

/// What the folder `at` holds, by name, with whether each is a folder:
/// not hidden, not links. Empty when it can't be read.
fn entries(root: &Path, at: &str) -> Vec<(String, bool)> {
    let mut entries = crate::project_map::scan::entries(root, at);
    entries.retain(|(name, _)| !name.starts_with('.'));
    entries
}

#[cfg(test)]
mod tests;
