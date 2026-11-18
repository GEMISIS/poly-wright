//! The file browser's rows and its model, without a window: the layout of
//! open folders, the filter, the names a rename selects, and what the
//! model makes of the worker's news.

use std::collections::BTreeSet;

use polywright_core::project_dir::Listing;
use polywright_core::worker::{BrowseCommand, BrowseEvent};
use polywright_core::{Entry, EntryKind};

use super::edit::{Edit, Target};
use super::rows::{self, Kind, Row, stem};
use super::{folder_of, reveal};
use crate::model::alerts::Alert;
use crate::model::browse::Browse;

fn listing(dirs: &[&str], files: &[&str]) -> Listing {
    let entry = |name: &&str, kind| Entry {
        name: (*name).to_owned(),
        kind,
    };
    let entries: Vec<Entry> = dirs
        .iter()
        .map(|name| entry(name, EntryKind::Dir))
        .chain(files.iter().map(|name| entry(name, EntryKind::File)))
        .collect();
    Listing {
        total: entries.len(),
        entries,
    }
}

fn browse() -> Browse {
    let mut browse = Browse::default();
    browse
        .listed
        .insert(String::new(), listing(&["src", "docs"], &["README.md"]));
    browse
        .listed
        .insert("src".to_owned(), listing(&["ui"], &["main.rs"]));
    browse
        .listed
        .insert("src/ui".to_owned(), listing(&[], &["app.rs", "plan.rs"]));
    browse
}

fn open(dirs: &[&str]) -> BTreeSet<String> {
    dirs.iter().map(|dir| (*dir).to_owned()).collect()
}

fn names(rows: &[Row]) -> Vec<(String, usize)> {
    rows.iter()
        .map(|row| match &row.kind {
            Kind::Entry { .. } => (row.name.clone(), row.depth),
            Kind::Field(_) => ("Field".to_owned(), row.depth),
            other => (format!("{other:?}"), row.depth),
        })
        .collect()
}

fn edit(target: Target) -> Edit {
    Edit {
        target,
        draft: String::new(),
        focused: false,
    }
}

fn pairs(items: &[(&str, usize)]) -> Vec<(String, usize)> {
    items
        .iter()
        .map(|(name, depth)| ((*name).to_owned(), *depth))
        .collect()
}

#[test]
fn open_folders_show_their_entries_and_are_watched() {
    let browse = browse();
    let layout = rows::layout(&browse, &open(&["src", "src/ui", "docs"]), None);
    assert_eq!(
        names(&layout.rows),
        pairs(&[
            ("src", 0),
            ("ui", 1),
            ("app.rs", 2),
            ("plan.rs", 2),
            ("main.rs", 1),
            ("docs", 0),
            ("Loading", 1),
            ("README.md", 0),
        ])
    );
    assert_eq!(layout.shown, open(&["", "src", "src/ui", "docs"]));
    // A folder open inside a closed one shows, and is watched, only once
    // its folder opens.
    let layout = rows::layout(&browse, &open(&["src/ui"]), None);
    assert_eq!(layout.rows.len(), 3);
    assert_eq!(layout.shown, open(&[""]));
}

#[test]
fn notes_more_rows_and_a_new_names_field_have_their_places() {
    let mut browse = browse();
    browse
        .failed
        .insert("docs".to_owned(), "No access.".to_owned());
    browse.listed.get_mut("src").unwrap().total = 9;
    let new = edit(Target::New {
        dir: "src".to_owned(),
        folder: false,
    });
    let layout = rows::layout(&browse, &open(&["src", "docs"]), Some(&new));
    assert_eq!(
        names(&layout.rows),
        pairs(&[
            ("src", 0),
            ("Field", 1),
            ("ui", 1),
            ("main.rs", 1),
            ("More(7)", 1),
            ("docs", 0),
            ("Note(\"No access.\")", 1),
            ("README.md", 0),
        ])
    );
    let empty = rows::layout(&Browse::default(), &BTreeSet::new(), None);
    assert_eq!(names(&empty.rows), pairs(&[("Loading", 0)]));
}

#[test]
fn the_row_being_renamed_becomes_its_field() {
    let browse = browse();
    let rows: std::rc::Rc<[Row]> = rows::layout(&browse, &open(&["src"]), None).rows.into();
    let rename = edit(Target::Rename("src/main.rs".to_owned()));
    let renamed = rows::renaming(std::rc::Rc::clone(&rows), Some(&rename));
    assert_eq!(
        names(&renamed),
        pairs(&[
            ("src", 0),
            ("ui", 1),
            ("Field", 1),
            ("docs", 0),
            ("README.md", 0)
        ])
    );
    assert_eq!(renamed[2].name, "main.rs");
    let new = edit(Target::New {
        dir: String::new(),
        folder: true,
    });
    assert_eq!(rows::renaming(std::rc::Rc::clone(&rows), Some(&new)), rows);
    assert_eq!(rows::renaming(std::rc::Rc::clone(&rows), None), rows);
}

#[test]
fn the_filter_keeps_matches_and_the_folders_they_are_in() {
    let browse = browse();
    let rows = rows::filtered(&browse, "PLAN");
    assert_eq!(
        names(&rows),
        pairs(&[("src", 0), ("ui", 1), ("plan.rs", 2)])
    );
    assert!(matches!(rows[0].kind, Kind::Entry { open: true, .. }));
    // A folder that matches shows closed, unless something in it does.
    let rows = rows::filtered(&browse, "doc");
    assert_eq!(names(&rows), pairs(&[("docs", 0)]));
    assert!(matches!(
        rows[0].kind,
        Kind::Entry {
            open: false,
            folder: true
        }
    ));
    assert!(rows::filtered(&browse, "zzz").is_empty());
    assert!(rows::filtered(&Browse::default(), "a").is_empty());
}

#[test]
fn a_rename_selects_the_name_before_its_extension() {
    assert_eq!(stem("main.rs"), 4);
    assert_eq!(stem("archive.tar.gz"), 11);
    assert_eq!(stem(".env"), 4);
    assert_eq!(stem("Makefile"), 8);
    assert_eq!(stem("é.md"), 1);
}

#[test]
fn new_files_go_in_a_folder_or_beside_a_file() {
    let row = |path: &str, folder| Row {
        path: path.to_owned(),
        name: path.to_owned(),
        depth: 0,
        kind: Kind::Entry {
            folder,
            open: false,
        },
    };
    assert_eq!(folder_of(Some(&row("src", true))), "src");
    assert_eq!(folder_of(Some(&row("src/main.rs", false))), "src");
    assert_eq!(folder_of(None), "");
    assert!(row("a", true).is_folder() && row("a", true).is_entry());
}

#[test]
fn the_selection_scrolls_into_view_once_it_shows() {
    let browse = browse();
    let rows = rows::layout(&browse, &open(&["src", "src/ui"]), None).rows;
    let mut files = super::FilesUi::default();
    assert_eq!(reveal(&mut files, &rows, 100.0), None, "not asked");
    files.select("gone");
    assert_eq!(reveal(&mut files, &rows, 100.0), None, "not shown yet");
    files.selected = None;
    assert_eq!(reveal(&mut files, &rows, 100.0), None, "nothing selected");
    files.select("README.md");
    let row = super::FILE_ROW;
    assert_eq!(
        reveal(&mut files, &rows, 100.0),
        Some(6.0 * row + row - 100.0)
    );
    assert_eq!(reveal(&mut files, &rows, 100.0), None, "once");
    // In less room than a row, or none, its top shows.
    for height in [row / 2.0, 0.0, -row] {
        files.select("README.md");
        assert_eq!(reveal(&mut files, &rows, height), Some(6.0 * row));
    }
}

#[test]
fn the_model_follows_the_worker() {
    let mut browse = browse();
    let mut alerts = Vec::new();
    browse.sent(&BrowseCommand::List("src".to_owned()));
    browse.sent(&BrowseCommand::List("src/ui".to_owned()));
    browse.sent(&BrowseCommand::Delete("README.md".to_owned()));
    assert!(browse.pending.contains("README.md"));
    browse.sent(&BrowseCommand::Forget("src/ui".to_owned()));
    assert_eq!(browse.live, open(&["src"]));
    browse.sent(&BrowseCommand::List("src/ui".to_owned()));
    let generation = browse.generation;
    browse.apply(
        BrowseEvent::Renamed {
            from: "src".to_owned(),
            to: "lib".to_owned(),
        },
        &mut alerts,
    );
    assert!(browse.generation > generation);
    assert!(browse.listed.contains_key("lib/ui"));
    assert!(!browse.listed.contains_key("src"));
    assert!(browse.live.is_empty());
    browse
        .failed
        .insert("lib/gone".to_owned(), "Gone.".to_owned());
    browse.apply(BrowseEvent::Deleted("lib".to_owned()), &mut alerts);
    assert!(browse.failed.is_empty());
    assert_eq!(browse.listed.keys().collect::<Vec<_>>(), [""]);
    browse.apply(
        BrowseEvent::Refused {
            path: "README.md".to_owned(),
            message: "No.".to_owned(),
        },
        &mut alerts,
    );
    assert!(browse.pending.is_empty());
    assert_eq!(
        alerts,
        [Alert::CantChange {
            why: "No.".to_owned()
        }]
    );
    assert_eq!(browse.take_done().len(), 2);
    browse.sent(&BrowseCommand::Create {
        path: "a".to_owned(),
        folder: true,
    });
    browse.worker_stopped();
    assert!(browse.pending.is_empty());
}
