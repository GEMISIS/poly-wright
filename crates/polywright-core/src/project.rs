//! The project a window is opened on.
//!
//! Opening a project only resolves and inspects its folder. Nothing in this
//! module writes: PolyWright never creates `.polywright/` just because a folder
//! was opened.

use std::cmp::Ordering;
use std::fs::DirEntry;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The directory PolyWright keeps its per-project state in.
pub const MARKER_DIR: &str = ".polywright";

/// The most top-level entries a summary lists. A folder with more is reported
/// as truncated rather than making the shell lay out an unbounded list.
pub const MAX_ENTRIES: usize = 1000;

/// A project folder, resolved to its canonical location.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    /// The canonical path of the project folder.
    pub root: PathBuf,
    /// The folder's display name: its last path component, or the whole path
    /// for a filesystem root, which has no last component.
    pub name: String,
}

impl Project {
    /// Open `dir` as a project.
    ///
    /// The path is canonicalized (without Windows' `\\?\` prefix) and must be
    /// an existing directory.
    pub fn open(dir: &Path) -> Result<Self, ProjectError> {
        let root = dunce::canonicalize(dir).map_err(|source| ProjectError::from_io(dir, source))?;
        if !root.is_dir() {
            return Err(ProjectError::NotADirectory { path: root });
        }
        let name = display_name(&root);
        Ok(Self { root, name })
    }

    /// Whether the project already has a `.polywright/` directory.
    pub fn has_marker(&self) -> bool {
        self.root.join(MARKER_DIR).is_dir()
    }

    /// Read the project's summary: its top-level entries, and whether
    /// PolyWright has stored state for it yet.
    pub fn summary(&self) -> Result<ProjectSummary, ProjectError> {
        let (entries, truncated) = read_entries(&self.root, MAX_ENTRIES)?;
        Ok(ProjectSummary {
            name: self.name.clone(),
            root: self.root.clone(),
            polywright_dir: self.has_marker(),
            entries,
            truncated,
        })
    }
}

/// What PolyWright knows about a project at a glance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectSummary {
    /// The project's display name.
    pub name: String,
    /// The canonical path of the project folder.
    pub root: PathBuf,
    /// Whether the folder has a `.polywright/` directory.
    pub polywright_dir: bool,
    /// The folder's top-level entries: directories first, then files, each
    /// group sorted case-insensitively by name.
    pub entries: Vec<Entry>,
    /// Whether `entries` was cut off at [`MAX_ENTRIES`].
    pub truncated: bool,
}

/// One top-level entry of a project folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// The entry's file name.
    pub name: String,
    /// What kind of entry it is.
    pub kind: EntryKind,
}

/// What kind of filesystem entry an [`Entry`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    /// A directory.
    Dir,
    /// A regular file.
    File,
    /// Anything else: a symlink, a socket, or an entry whose type could not be read.
    Other,
}

impl EntryKind {
    /// Classify an entry from what its file type reports.
    pub fn classify(is_dir: bool, is_file: bool) -> Self {
        if is_dir {
            Self::Dir
        } else if is_file {
            Self::File
        } else {
            Self::Other
        }
    }
}

/// Why a project could not be opened or read.
#[derive(Debug, thiserror::Error)]
pub enum ProjectError {
    /// The path does not exist.
    #[error("{} does not exist", path.display())]
    NotFound {
        /// The path that was asked for.
        path: PathBuf,
    },
    /// The path exists but is not a directory.
    #[error("{} is not a directory", path.display())]
    NotADirectory {
        /// The path that was asked for, canonicalized.
        path: PathBuf,
    },
    /// The filesystem refused for another reason, such as permissions.
    #[error("could not read {}: {source}", path.display())]
    Io {
        /// The path that could not be read.
        path: PathBuf,
        /// The underlying error.
        #[source]
        source: io::Error,
    },
}

impl ProjectError {
    fn from_io(path: &Path, source: io::Error) -> Self {
        let path = path.to_path_buf();
        if source.kind() == io::ErrorKind::NotFound {
            Self::NotFound { path }
        } else {
            Self::Io { path, source }
        }
    }
}

fn display_name(root: &Path) -> String {
    match root.file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None => root.display().to_string(),
    }
}

fn read_entries(root: &Path, cap: usize) -> Result<(Vec<Entry>, bool), ProjectError> {
    let dir = std::fs::read_dir(root).map_err(|source| ProjectError::from_io(root, source))?;
    let mut entries: Vec<Entry> = dir.filter_map(Result::ok).map(entry_of).collect();
    entries.sort_by(compare_entries);
    let truncated = entries.len() > cap;
    entries.truncate(cap);
    Ok((entries, truncated))
}

fn entry_of(entry: DirEntry) -> Entry {
    let kind = entry.file_type().map_or(EntryKind::Other, |t| {
        EntryKind::classify(t.is_dir(), t.is_file())
    });
    Entry {
        name: entry.file_name().to_string_lossy().into_owned(),
        kind,
    }
}

fn compare_entries(a: &Entry, b: &Entry) -> Ordering {
    let rank = |e: &Entry| u8::from(e.kind != EntryKind::Dir);
    rank(a)
        .cmp(&rank(b))
        .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use polywright_testkit::TempProject;

    #[test]
    fn open_resolves_a_directory_and_names_it() {
        let temp = TempProject::named("todo-web");
        let project = Project::open(temp.path()).unwrap();
        assert_eq!(project.name, "todo-web");
        assert_eq!(project.root, dunce::canonicalize(temp.path()).unwrap());
    }

    #[test]
    fn open_rejects_a_missing_path() {
        let temp = TempProject::new();
        let missing = temp.path().join("nope");
        let err = Project::open(&missing).unwrap_err();
        assert!(format!("{err:?}").starts_with("NotFound"), "{err:?}");
        assert!(err.to_string().ends_with("does not exist"), "{err}");
    }

    #[test]
    fn open_rejects_a_file() {
        let temp = TempProject::new().with_file("notes.txt", "hi");
        let err = Project::open(&temp.path().join("notes.txt")).unwrap_err();
        assert!(format!("{err:?}").starts_with("NotADirectory"), "{err:?}");
        assert!(err.to_string().ends_with("is not a directory"), "{err}");
    }

    #[test]
    fn other_io_errors_keep_their_cause() {
        let err = ProjectError::from_io(Path::new("x"), io::Error::other("locked"));
        assert!(format!("{err:?}").starts_with("Io"), "{err:?}");
        assert_eq!(err.to_string(), "could not read x: locked");
        assert!(std::error::Error::source(&err).is_some());
    }

    #[test]
    fn a_filesystem_root_is_named_by_its_whole_path() {
        assert_eq!(display_name(Path::new("/")), "/");
    }

    #[test]
    fn marker_detection_reads_but_never_creates() {
        let bare = TempProject::new();
        let project = Project::open(bare.path()).unwrap();
        assert!(!project.has_marker());
        assert!(!bare.path().join(MARKER_DIR).exists());

        let marked = TempProject::new().with_marker();
        assert!(Project::open(marked.path()).unwrap().has_marker());
    }

    #[test]
    fn summary_lists_directories_first_then_files_by_name() {
        let temp = TempProject::new()
            .with_file("b.txt", "")
            .with_file("A.md", "")
            .with_dir("src")
            .with_dir("Assets")
            .with_marker();
        let summary = Project::open(temp.path()).unwrap().summary().unwrap();
        let names: Vec<&str> = summary.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, [".polywright", "Assets", "src", "A.md", "b.txt"]);
        assert_eq!(summary.entries[0].kind, EntryKind::Dir);
        assert_eq!(summary.entries[4].kind, EntryKind::File);
        assert!(summary.polywright_dir);
        assert!(!summary.truncated);
    }

    #[test]
    fn summary_of_a_vanished_folder_is_an_error() {
        let temp = TempProject::new();
        let project = Project {
            root: temp.path().join("gone"),
            name: "gone".to_string(),
        };
        let err = project.summary().unwrap_err();
        assert!(format!("{err:?}").starts_with("NotFound"), "{err:?}");
    }

    #[test]
    fn entries_past_the_cap_are_cut_and_flagged() {
        let temp = TempProject::new().with_file("a", "").with_file("b", "");
        let (entries, truncated) = read_entries(temp.path(), 1).unwrap();
        assert_eq!(entries.len(), 1);
        assert!(truncated);
    }

    #[test]
    fn classify_covers_every_kind() {
        assert_eq!(EntryKind::classify(true, false), EntryKind::Dir);
        assert_eq!(EntryKind::classify(false, true), EntryKind::File);
        assert_eq!(EntryKind::classify(false, false), EntryKind::Other);
    }

    #[test]
    fn summaries_serialize_for_the_cli() {
        let summary = ProjectSummary {
            name: "p".to_string(),
            root: PathBuf::from("/p"),
            polywright_dir: false,
            entries: vec![Entry {
                name: "src".to_string(),
                kind: EntryKind::Dir,
            }],
            truncated: false,
        };
        let json = serde_json::to_value(&summary).unwrap();
        assert_eq!(json["entries"][0]["kind"], "dir");
        let back: ProjectSummary = serde_json::from_value(json).unwrap();
        assert_eq!(back, summary);
    }
}
