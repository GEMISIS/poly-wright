//! The rows the file browser shows, worked out from the listings it has:
//! pure, so they are tested without a window.
//!
//! Unfiltered, each listed folder shows its entries, an open folder's
//! after it, and a folder still being listed shows that it is. Filtered,
//! only the entries whose names hold the filter show, with the folders
//! they are in, open, from every listing read so far.

use std::collections::BTreeSet;
use std::rc::Rc;

use polywright_core::EntryKind;
use polywright_core::project_dir::child;

use super::edit::{Edit, Target};
use crate::model::browse::Browse;

/// What a row is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A file, or a folder and whether it shows open.
    Entry {
        /// Whether it is a folder.
        folder: bool,
        /// Whether it shows open.
        open: bool,
    },
    /// A folder being listed.
    Loading,
    /// Why a folder couldn't be listed.
    Note(String),
    /// How many entries of a huge folder aren't listed.
    More(usize),
    /// The field a new file or folder, or this one, is named in.
    Field(Edit),
}

/// One row: its path (its folder's, for the rows that stand for none), its
/// name, how deep it is, and what it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row {
    /// Its path from the project root.
    pub(crate) path: String,
    /// What it says.
    pub(crate) name: String,
    /// How deep it is: 0 at the top.
    pub(crate) depth: usize,
    /// What it is.
    pub(crate) kind: Kind,
}

impl Row {
    /// Whether it is a file or a folder.
    pub(crate) fn is_entry(&self) -> bool {
        matches!(self.kind, Kind::Entry { .. })
    }

    /// Whether it is a folder.
    pub(crate) fn is_folder(&self) -> bool {
        matches!(self.kind, Kind::Entry { folder: true, .. })
    }
}

/// The unfiltered rows, and the open folders they show, which the worker
/// is to watch: the project itself always.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Layout {
    /// The rows, top to bottom.
    pub(crate) rows: Vec<Row>,
    /// The folders showing open.
    pub(crate) shown: BTreeSet<String>,
}

/// The rows `browse`'s listings make with the folders `open` open, and
/// the field a new file or folder is named in at the top of its folder,
/// when `edit` names one.
pub(crate) fn layout(browse: &Browse, open: &BTreeSet<String>, edit: Option<&Edit>) -> Layout {
    let mut walk = Walk {
        browse,
        open,
        edit,
        out: Layout::default(),
    };
    walk.out.shown.insert(String::new());
    walk.folder("", 0);
    walk.out
}

/// A walk down the open folders.
struct Walk<'a> {
    browse: &'a Browse,
    open: &'a BTreeSet<String>,
    edit: Option<&'a Edit>,
    out: Layout,
}

impl Walk<'_> {
    /// The rows of folder `dir`, whose entries are `depth` deep.
    fn folder(&mut self, dir: &str, depth: usize) {
        let row = |name: &str, kind| Row {
            path: dir.to_owned(),
            name: name.to_owned(),
            depth,
            kind,
        };
        if let Some(edit) = self
            .edit
            .filter(|edit| matches!(&edit.target, Target::New { dir: at, .. } if at == dir))
        {
            self.out.rows.push(row("", Kind::Field(edit.clone())));
        }
        let Some(listing) = self.browse.listed.get(dir) else {
            let kind = match self.browse.failed.get(dir) {
                Some(why) => Kind::Note(why.clone()),
                None => Kind::Loading,
            };
            self.out.rows.push(row("", kind));
            return;
        };
        for entry in &listing.entries {
            let path = child(dir, &entry.name);
            let folder = entry.kind == EntryKind::Dir;
            let open = folder && self.open.contains(&path);
            self.out.rows.push(Row {
                path: path.clone(),
                name: entry.name.clone(),
                depth,
                kind: Kind::Entry { folder, open },
            });
            if open {
                self.out.shown.insert(path.clone());
                self.folder(&path, depth + 1);
            }
        }
        let more = listing.total.saturating_sub(listing.entries.len());
        if more > 0 {
            self.out.rows.push(row("", Kind::More(more)));
        }
    }
}

/// The rows whose names hold `query` (ignoring case), from every listing
/// read so far, each under the folders it is in, shown open.
pub(crate) fn filtered(browse: &Browse, query: &str) -> Vec<Row> {
    let mut out = Vec::new();
    find(browse, "", 0, &query.to_lowercase(), &mut out);
    out
}

/// Add to `out` the rows of folder `dir` that match `query`, or hold a
/// match; whether any did.
fn find(browse: &Browse, dir: &str, depth: usize, query: &str, out: &mut Vec<Row>) -> bool {
    let Some(listing) = browse.listed.get(dir) else {
        return false;
    };
    let mut any = false;
    for entry in &listing.entries {
        let path = child(dir, &entry.name);
        let folder = entry.kind == EntryKind::Dir;
        let at = out.len();
        out.push(Row {
            path: path.clone(),
            name: entry.name.clone(),
            depth,
            kind: Kind::Entry {
                folder,
                open: false,
            },
        });
        let inside = folder && find(browse, &path, depth + 1, query, out);
        let hit = entry.name.to_lowercase().contains(query);
        match (inside, hit) {
            (true, _) => out[at].kind = Kind::Entry { folder, open: true },
            (false, true) => {}
            (false, false) => out.truncate(at),
        }
        any |= inside || hit;
    }
    any
}

/// `rows` with the row `edit` renames, when it renames one, turned into
/// the field it is renamed in.
pub(crate) fn renaming(rows: Rc<[Row]>, edit: Option<&Edit>) -> Rc<[Row]> {
    let Some(
        edit @ Edit {
            target: Target::Rename(path),
            ..
        },
    ) = edit
    else {
        return rows;
    };
    let field = |row: &Row| match row.is_entry() && row.path == *path {
        true => Row {
            kind: Kind::Field(edit.clone()),
            ..row.clone()
        },
        false => row.clone(),
    };
    rows.iter().map(field).collect()
}

/// How many characters of `name` a rename selects at first: up to its
/// last dot, as the Finder does, or all of it when that leaves nothing.
pub(crate) fn stem(name: &str) -> usize {
    match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem.chars().count(),
        _ => name.chars().count(),
    }
}
