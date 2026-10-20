//! Panel files: one generated panel per file, so a panel diffs, reviews and
//! travels like the rest of the project.
//!
//! A panel is `.polywright/panels/<id>.json`, committed with the project, or
//! `.polywright/local/panels/<id>.json`, which `.polywright/.gitignore` keeps
//! on this machine only. A panel's file is its pipeui document itself,
//! `{"pipeui": 1, "id", "title", "description", ...}`, pretty-printed with a
//! trailing newline so a change reads well in a diff. A file in the format
//! before pipeui (`{"id", "title", "a2ui"}`) is no longer a panel: it is
//! passed over, and left where it is. The document is checked before it
//! runs; this module only reads and writes the file.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::files::write_atomic;
use crate::project::MARKER_DIR;

/// Where a panel's file lives.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelStorage {
    /// In `.polywright/panels/`, committed with the project.
    #[default]
    Committed,
    /// In `.polywright/local/panels/`, on this machine only.
    Local,
}

/// One panel, as its file holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelFile {
    /// A stable id, `[a-z0-9-]{1,64}`, which is also the file's name.
    pub id: String,
    /// The title shown in the panel list.
    pub title: String,
    /// What the panel is for.
    #[serde(default)]
    pub description: String,
    /// The panel's pipeui document: an object with a `"pipeui"` key, which
    /// is the whole file.
    pub doc: serde_json::Value,
}

/// The key that marks a pipeui document.
pub const PIPEUI_KEY: &str = "pipeui";

/// The key that marks a panel file in the format before pipeui.
const LEGACY_KEY: &str = "a2ui";

/// Whether `document` is a pipeui document: an object with a `"pipeui"` key.
pub fn is_pipeui(document: &serde_json::Value) -> bool {
    document.get(PIPEUI_KEY).is_some()
}

/// Why a panel file could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PanelError {
    /// The file could not be read.
    #[error("couldn't read {path}: {message}")]
    Read {
        /// The file.
        path: String,
        /// What went wrong.
        message: String,
    },
    /// The file is not a panel: bad JSON, or a field missing or mistyped.
    #[error("not a panel file: {0}")]
    Format(String),
    /// The file is a panel in the format before pipeui, which is no longer
    /// read: it is passed over, never shown or rewritten.
    #[error("a panel in the format before pipeui, which PolyWright no longer reads")]
    Legacy,
    /// The id is not `[a-z0-9-]{1,64}`.
    #[error("panel id {0:?} must be 1-64 lowercase letters, digits or dashes")]
    Id(String),
    /// The id inside the file is not the file's name.
    #[error("the file {file}.json holds the panel {id}; a panel's file is named after its id")]
    Mismatch {
        /// The file's name, without `.json`.
        file: String,
        /// The id inside it.
        id: String,
    },
}

/// The folder that holds `storage`'s panels in the project at `root`.
pub fn panels_dir(root: &Path, storage: PanelStorage) -> PathBuf {
    let polywright = root.join(MARKER_DIR);
    match storage {
        PanelStorage::Committed => polywright.join("panels"),
        PanelStorage::Local => polywright.join("local").join("panels"),
    }
}

/// The file of the panel `id`, kept in `storage`, in the project at `root`.
pub fn panel_path(root: &Path, storage: PanelStorage, id: &str) -> PathBuf {
    panels_dir(root, storage).join(format!("{id}.json"))
}

/// Whether `id` can name a panel: 1-64 lowercase ASCII letters, digits and
/// dashes, so it is a safe file name everywhere.
pub fn valid_panel_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The panel as its file holds it: pretty JSON with a trailing newline.
pub fn to_json(panel: &PanelFile) -> String {
    let mut document = panel.doc.as_object().cloned().unwrap_or_default();
    document
        .entry(PIPEUI_KEY)
        .or_insert_with(|| serde_json::Value::from(1));
    document.insert("id".to_string(), panel.id.clone().into());
    document.insert("title".to_string(), panel.title.clone().into());
    document.insert("description".to_string(), panel.description.clone().into());
    let mut text = serde_json::to_string_pretty(&document).unwrap_or_default();
    text.push('\n');
    text
}

/// Read a panel from its file's text.
///
/// # Errors
///
/// [`PanelError::Format`] when the text is not a panel,
/// [`PanelError::Legacy`] when it is one in the format before pipeui, and
/// [`PanelError::Id`] when its id cannot name a panel.
pub fn from_json(text: &str) -> Result<PanelFile, PanelError> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|e| PanelError::Format(e.to_string()))?;
    let panel = match (is_pipeui(&value), value.get(LEGACY_KEY).is_some()) {
        (true, _) => pipeui_panel(value)?,
        (false, true) => return Err(PanelError::Legacy),
        (false, false) => {
            return Err(PanelError::Format(format!("missing field `{PIPEUI_KEY}`")));
        }
    };
    match valid_panel_id(&panel.id) {
        true => Ok(panel),
        false => Err(PanelError::Id(panel.id)),
    }
}

/// The panel a pipeui document's file holds: its id, title and description
/// are the document's own.
fn pipeui_panel(document: serde_json::Value) -> Result<PanelFile, PanelError> {
    let text = |key: &str| {
        document
            .get(key)
            .and_then(|v| v.as_str())
            .map(str::to_string)
    };
    let id = text("id").ok_or_else(|| PanelError::Format("missing field `id`".to_string()))?;
    Ok(PanelFile {
        id,
        title: text("title").unwrap_or_default(),
        description: text("description").unwrap_or_default(),
        doc: document,
    })
}

/// Every panel file in the project at `root`, committed and local, sorted by
/// id (committed first on a tie). A folder that does not exist holds none;
/// files that do not end in `.json`, and panels in the format before pipeui,
/// are skipped. A file that cannot be read, is not a panel, or is not named
/// after its id comes back as its error, so the panel list can show it
/// rather than lose it.
pub fn read_panels(root: &Path) -> Vec<(PanelStorage, Result<PanelFile, PanelError>)> {
    let mut found = Vec::new();
    for storage in [PanelStorage::Committed, PanelStorage::Local] {
        let Ok(entries) = std::fs::read_dir(panels_dir(root, storage)) else {
            continue;
        };
        for path in entries.filter_map(|entry| entry.ok().map(|e| e.path())) {
            let Some(stem) = json_stem(&path) else {
                continue;
            };
            match read_panel(&path, &stem) {
                Err(PanelError::Legacy) => {}
                read => found.push((stem.clone(), storage, read)),
            }
        }
    }
    found.sort_by(|a, b| {
        (&a.0, a.1 == PanelStorage::Local).cmp(&(&b.0, b.1 == PanelStorage::Local))
    });
    found
        .into_iter()
        .map(|(_, storage, panel)| (storage, panel))
        .collect()
}

/// Write `panel` to its file in `storage`, creating the folder, and return the
/// file's path. The write is atomic: a reader sees the old file or the new one.
///
/// # Errors
///
/// [`io::ErrorKind::InvalidInput`] when the panel's id cannot name a file,
/// and any error writing it.
pub fn write_panel(root: &Path, storage: PanelStorage, panel: &PanelFile) -> io::Result<PathBuf> {
    if !valid_panel_id(&panel.id) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            PanelError::Id(panel.id.clone()).to_string(),
        ));
    }
    let path = panel_path(root, storage, &panel.id);
    write_atomic(&path, to_json(panel).as_bytes())?;
    Ok(path)
}

/// The name of `path` without `.json`, when it is a `.json` file.
fn json_stem(path: &Path) -> Option<String> {
    // A name that is not UTF-8 reads lossily; it then fails as a bad id
    // rather than going unseen.
    let name = path.file_name()?.to_string_lossy();
    name.strip_suffix(".json").map(str::to_string)
}

/// Read the panel file at `path`, named `stem`.
fn read_panel(path: &Path, stem: &str) -> Result<PanelFile, PanelError> {
    let text = std::fs::read_to_string(path).map_err(|e| PanelError::Read {
        path: path.display().to_string(),
        message: e.to_string(),
    })?;
    let panel = from_json(&text)?;
    match panel.id == stem {
        true => Ok(panel),
        false => Err(PanelError::Mismatch {
            file: stem.to_string(),
            id: panel.id,
        }),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn panel(id: &str) -> PanelFile {
        PanelFile {
            id: id.to_string(),
            title: format!("Panel {id}"),
            description: "What it shows".to_string(),
            doc: json!({"pipeui": 1, "ui": {"kind": "text", "text": "Hi"}}),
        }
    }

    #[test]
    fn panels_live_under_polywright_committed_or_local() {
        let root = Path::new("/p");
        assert_eq!(
            panel_path(root, PanelStorage::Committed, "arch"),
            Path::new("/p/.polywright/panels/arch.json")
        );
        assert_eq!(
            panel_path(root, PanelStorage::Local, "arch"),
            Path::new("/p/.polywright/local/panels/arch.json")
        );
        assert_eq!(PanelStorage::default(), PanelStorage::Committed);
        assert_eq!(
            serde_json::to_value(PanelStorage::Local).unwrap(),
            json!("local")
        );
    }

    #[test]
    fn ids_are_short_lowercase_names() {
        for good in ["a", "open-todos", "v2", &"x".repeat(64)] {
            assert!(valid_panel_id(good), "{good}");
        }
        for bad in [
            "",
            "Arch",
            "a b",
            "a/b",
            "../x",
            "a.json",
            "é",
            &"x".repeat(65),
        ] {
            assert!(!valid_panel_id(bad), "{bad}");
        }
    }

    #[test]
    fn a_panel_round_trips_as_pretty_json_with_a_newline() {
        let text = to_json(&panel("arch"));
        assert!(text.ends_with("}\n"));
        assert!(text.contains("\n  \"title\": \"Panel arch\""));
        let read = from_json(&text).unwrap();
        assert_eq!(to_json(&read), text);
        assert_eq!(read.id, "arch");
        // A document with no marker gets one.
        let unmarked = PanelFile {
            doc: json!(null),
            ..panel("bare")
        };
        assert_eq!(from_json(&to_json(&unmarked)).unwrap().doc["pipeui"], 1);
    }

    #[test]
    fn a_pipeui_panel_is_its_document() {
        let panel = PanelFile {
            id: "tests".to_string(),
            title: "Tests".to_string(),
            description: "Test health".to_string(),
            doc: json!({"pipeui": 1, "id": "old", "ui": {"kind": "text"}}),
        };
        let text = to_json(&panel);
        assert!(text.ends_with("}\n"));
        let file: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            file,
            json!({"pipeui": 1, "id": "tests", "title": "Tests",
                   "description": "Test health", "ui": {"kind": "text"}})
        );
        let read = from_json(&text).unwrap();
        assert_eq!((read.id.as_str(), read.title.as_str()), ("tests", "Tests"));
        assert_eq!(read.doc, file);
        assert!(is_pipeui(&read.doc));
        let bare = from_json(r#"{"pipeui": 1, "id": "a"}"#).unwrap();
        assert_eq!(
            (bare.title, bare.description),
            (String::new(), String::new())
        );
        assert!(matches!(
            from_json(r#"{"pipeui": 1}"#),
            Err(PanelError::Format(m)) if m.contains("id")
        ));
        assert_eq!(
            from_json(r#"{"pipeui": 1, "id": "Bad"}"#),
            Err(PanelError::Id("Bad".to_string()))
        );
    }

    #[test]
    fn a_file_that_is_not_a_panel_says_why() {
        let broken = from_json("{").unwrap_err().to_string();
        assert!(broken.starts_with("not a panel file: "), "{broken}");
        assert_eq!(
            from_json(r#"{"id": "a", "title": "A"}"#),
            Err(PanelError::Format("missing field `pipeui`".to_string()))
        );
        assert_eq!(
            from_json(r#"{"id": "a", "title": "A", "a2ui": {}}"#),
            Err(PanelError::Legacy)
        );
        assert!(PanelError::Legacy.to_string().contains("before pipeui"));
        assert!(
            PanelError::Id("X".to_string())
                .to_string()
                .contains("lowercase")
        );
    }

    #[test]
    fn panels_are_written_atomically_and_read_back_sorted() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert!(read_panels(root).is_empty(), "no folders yet");
        let written = write_panel(root, PanelStorage::Local, &panel("b")).unwrap();
        assert_eq!(written, panel_path(root, PanelStorage::Local, "b"));
        write_panel(root, PanelStorage::Committed, &panel("c")).unwrap();
        write_panel(root, PanelStorage::Committed, &panel("a")).unwrap();
        write_panel(root, PanelStorage::Local, &panel("a")).unwrap();
        std::fs::write(
            panels_dir(root, PanelStorage::Committed).join("notes.txt"),
            "x",
        )
        .unwrap();
        let read: Vec<(PanelStorage, String)> = read_panels(root)
            .into_iter()
            .map(|(storage, p)| (storage, p.unwrap().id))
            .collect();
        assert_eq!(
            read,
            [
                (PanelStorage::Committed, "a".to_string()),
                (PanelStorage::Local, "a".to_string()),
                (PanelStorage::Local, "b".to_string()),
                (PanelStorage::Committed, "c".to_string()),
            ]
        );
    }

    #[test]
    fn a_bad_panel_file_comes_back_as_its_error() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let panels = panels_dir(root, PanelStorage::Committed);
        std::fs::create_dir_all(panels.join("folder.json")).unwrap();
        std::fs::write(panels.join("broken.json"), "{").unwrap();
        std::fs::write(panels.join("other.json"), to_json(&panel("wrong"))).unwrap();
        // A panel in the old format is passed over.
        std::fs::write(panels.join("old.json"), r#"{"id": "old", "a2ui": {}}"#).unwrap();
        let errors: Vec<PanelError> = read_panels(root)
            .into_iter()
            .map(|(_, p)| p.unwrap_err())
            .collect();
        assert!(
            errors[0].to_string().starts_with("not a panel file: "),
            "{errors:?}"
        );
        assert!(
            matches!(&errors[1], PanelError::Read { path, .. } if path.ends_with("folder.json")),
            "{errors:?}"
        );
        assert_eq!(
            errors[2],
            PanelError::Mismatch {
                file: "other".to_string(),
                id: "wrong".to_string()
            }
        );
        assert!(errors[2].to_string().contains("named after its id"));
        assert!(errors[1].to_string().starts_with("couldn't read"));
    }

    #[test]
    fn a_panel_with_a_bad_id_or_an_unwritable_folder_is_not_written() {
        let dir = tempfile::tempdir().unwrap();
        let bad = write_panel(dir.path(), PanelStorage::Committed, &panel("../escape"));
        assert_eq!(bad.unwrap_err().kind(), io::ErrorKind::InvalidInput);
        // `.polywright` is a file, so the panels folder cannot be made.
        std::fs::write(dir.path().join(MARKER_DIR), "").unwrap();
        assert!(write_panel(dir.path(), PanelStorage::Committed, &panel("a")).is_err());
    }

    #[test]
    fn only_json_files_name_panels() {
        assert_eq!(
            json_stem(Path::new("/x/arch.json")),
            Some("arch".to_string())
        );
        assert_eq!(json_stem(Path::new("/x/arch.toml")), None);
        assert_eq!(json_stem(Path::new("/")), None);
    }
}
