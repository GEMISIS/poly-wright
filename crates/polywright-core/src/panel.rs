//! Panel files: one panel spec per file, so a panel diffs, reviews and
//! travels like the rest of the project.
//!
//! A panel is `.polywright/panels/<id>.yaml`, committed with the project, or
//! `.polywright/local/panels/<id>.yaml`, which `.polywright/.gitignore` keeps
//! on this machine only. A panel's file is its spec itself (see
//! [`panel_spec::spec::PanelSpec`]): `panel_id`, `title`, `description`,
//! `layout`, `components` and the rest, written in canonical YAML (see
//! [`panel_spec::yaml`]) so a change reads well in a diff. Files in older
//! formats (`.json` pipeui documents, a2ui panels) are no longer panels: they
//! are passed over, and left where they are. The spec is validated before it
//! is shown; this module only reads and writes the file.

use std::io;
use std::path::{Path, PathBuf};

use panel_spec::spec::PanelSpec;
use serde::{Deserialize, Serialize};

use crate::files::write_atomic;
use crate::project::MARKER_DIR;

/// The extension of a panel file.
pub const PANEL_EXTENSION: &str = "yaml";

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
    /// The panel's spec, as its file holds it, read into JSON values: an
    /// object whose `panel_id`, `title` and `description` are the fields
    /// above. It is checked against the catalog and the model before it is
    /// shown, not here.
    pub doc: serde_json::Value,
}

/// The key that marks a pipeui document, which is no longer a panel: a
/// builder that still writes one gets a panel that fails its check.
pub const PIPEUI_KEY: &str = "pipeui";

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
    /// The file is not a panel: bad YAML, or no `panel_id`.
    #[error("not a panel file: {0}")]
    Format(String),
    /// The id is not `[a-z0-9-]{1,64}`.
    #[error("panel id {0:?} must be 1-64 lowercase letters, digits or dashes")]
    Id(String),
    /// The id inside the file is not the file's name.
    #[error("the file {file}.yaml holds the panel {id}; a panel's file is named after its id")]
    Mismatch {
        /// The file's name, without `.yaml`.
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
    panels_dir(root, storage).join(format!("{id}.{PANEL_EXTENSION}"))
}

/// Whether `id` can name a panel: 1-64 lowercase ASCII letters, digits and
/// dashes, so it is a safe file name everywhere.
pub fn valid_panel_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The panel as its file holds it: canonical YAML. A spec that reads as one
/// is written in the spec's own field order; anything else (a spec that
/// does not check yet) is written as it is, so nothing in it is lost.
pub fn to_text(panel: &PanelFile) -> String {
    let mut document = panel.doc.as_object().cloned().unwrap_or_default();
    document.insert("panel_id".to_string(), panel.id.clone().into());
    document.insert("title".to_string(), panel.title.clone().into());
    match panel.description.is_empty() {
        true => document.remove("description"),
        false => document.insert("description".to_string(), panel.description.clone().into()),
    };
    let document = serde_json::Value::Object(document);
    match serde_json::from_value::<PanelSpec>(document.clone()) {
        Ok(spec) => panel_spec::to_canonical_yaml(&spec),
        Err(_) => panel_spec::yaml::to_yaml(&document),
    }
}

/// Read a panel from its file's text.
///
/// # Errors
///
/// [`PanelError::Format`] when the text is not YAML or names no panel, and
/// [`PanelError::Id`] when its id cannot name a panel.
pub fn from_text(text: &str) -> Result<PanelFile, PanelError> {
    let document: serde_json::Value =
        panel_spec::from_yaml(text).map_err(|e| PanelError::Format(e.message))?;
    let field = |key: &str| {
        document
            .get(key)
            .and_then(|v| v.as_str())
            .map(str::to_string)
    };
    // A pipeui document a builder still writes names itself by `id`.
    let named = field("panel_id").or_else(|| field("id").filter(|_| is_pipeui(&document)));
    let id = named.ok_or_else(|| PanelError::Format("missing field `panel_id`".to_string()))?;
    if !valid_panel_id(&id) {
        return Err(PanelError::Id(id));
    }
    Ok(PanelFile {
        title: field("title").unwrap_or_default(),
        description: field("description").unwrap_or_default(),
        id,
        doc: document,
    })
}

/// Every panel file in the project at `root`, committed and local, sorted by
/// id (committed first on a tie). A folder that does not exist holds none;
/// files that do not end in `.yaml` are skipped. A file that cannot be read,
/// is not a panel, or is not named after its id comes back as its error, so
/// the panel list can show it rather than lose it.
pub fn read_panels(root: &Path) -> Vec<(PanelStorage, Result<PanelFile, PanelError>)> {
    let mut found = Vec::new();
    for storage in [PanelStorage::Committed, PanelStorage::Local] {
        let Ok(entries) = std::fs::read_dir(panels_dir(root, storage)) else {
            continue;
        };
        for path in entries.filter_map(|entry| entry.ok().map(|e| e.path())) {
            let Some(stem) = panel_stem(&path) else {
                continue;
            };
            let read = read_panel(&path, &stem);
            found.push((stem, storage, read));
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
    write_atomic(&path, to_text(panel).as_bytes())?;
    Ok(path)
}

/// The name of `path` without `.yaml`, when it is a `.yaml` file.
pub fn panel_stem(path: &Path) -> Option<String> {
    // A name that is not UTF-8 reads lossily; it then fails as a bad id
    // rather than going unseen.
    let name = path.file_name()?.to_string_lossy();
    name.strip_suffix(".yaml").map(str::to_string)
}

/// Read the panel file at `path`, named `stem`.
///
/// # Errors
///
/// [`PanelError::Read`] when it can't be read, the errors of [`from_text`],
/// and [`PanelError::Mismatch`] when it is not named after its id.
pub fn read_panel(path: &Path, stem: &str) -> Result<PanelFile, PanelError> {
    let text = std::fs::read_to_string(path).map_err(|e| PanelError::Read {
        path: path.display().to_string(),
        message: e.to_string(),
    })?;
    let panel = from_text(&text)?;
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

    fn spec(id: &str) -> serde_json::Value {
        json!({
            "panel_id": id,
            "title": format!("Panel {id}"),
            "layout": "main",
            "components": [{"slot": "main", "component": "view.table",
                            "bind": {"items": ["note"]}}],
        })
    }

    fn panel(id: &str) -> PanelFile {
        PanelFile {
            id: id.to_string(),
            title: format!("Panel {id}"),
            description: "What it shows".to_string(),
            doc: spec(id),
        }
    }

    #[test]
    fn panels_live_under_polywright_committed_or_local() {
        let root = Path::new("/p");
        assert_eq!(
            panel_path(root, PanelStorage::Committed, "arch"),
            Path::new("/p/.polywright/panels/arch.yaml")
        );
        assert_eq!(
            panel_path(root, PanelStorage::Local, "arch"),
            Path::new("/p/.polywright/local/panels/arch.yaml")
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
    fn a_spec_round_trips_as_canonical_yaml() {
        let text = to_text(&panel("arch"));
        assert!(
            text.starts_with("panel_id: arch\ntitle: Panel arch\n"),
            "{text}"
        );
        assert!(text.contains("description: What it shows\n"), "{text}");
        let read = from_text(&text).unwrap();
        assert_eq!(to_text(&read), text);
        assert_eq!(read.id, "arch");
        assert_eq!(read.description, "What it shows");
        assert_eq!(read.doc["components"][0]["slot"], "main");
        // No description, no line for one; the file's own id and title win
        // over the document's.
        let bare = PanelFile {
            description: String::new(),
            doc: json!({"panel_id": "old", "title": "Old", "description": "gone",
                        "layout": "main"}),
            ..panel("bare")
        };
        let text = to_text(&bare);
        assert!(!text.contains("description"), "{text}");
        assert_eq!(from_text(&text).unwrap().id, "bare");
    }

    #[test]
    fn a_document_that_is_not_a_spec_yet_keeps_everything() {
        let rough = PanelFile {
            doc: json!({"pipeui": 1, "ui": {"kind": "text"}}),
            ..panel("rough")
        };
        assert!(is_pipeui(&rough.doc));
        let text = to_text(&rough);
        let read = from_text(&text).unwrap();
        assert_eq!(read.doc["pipeui"], 1);
        assert_eq!(read.doc["ui"]["kind"], "text");
        assert_eq!(read.title, "Panel rough");
        // A document that is no object still names the panel.
        let null = PanelFile {
            doc: serde_json::Value::Null,
            ..panel("null")
        };
        assert_eq!(from_text(&to_text(&null)).unwrap().id, "null");
        let legacy = from_text(r#"{"pipeui": 1, "id": "old"}"#).unwrap();
        assert_eq!(legacy.id, "old", "a builder's pipeui document names itself");
        assert!(from_text(r#"{"id": "old"}"#).is_err());
        let titled = from_text("panel_id: a\n").unwrap();
        assert_eq!(
            (titled.title, titled.description),
            (String::new(), String::new())
        );
    }

    #[test]
    fn a_file_that_is_not_a_panel_says_why() {
        let broken = from_text("a: [").unwrap_err().to_string();
        assert!(broken.starts_with("not a panel file: "), "{broken}");
        assert_eq!(
            from_text("title: A\n"),
            Err(PanelError::Format("missing field `panel_id`".to_string()))
        );
        assert_eq!(
            from_text("panel_id: Bad\n"),
            Err(PanelError::Id("Bad".to_string()))
        );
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
        let committed = panels_dir(root, PanelStorage::Committed);
        std::fs::write(committed.join("notes.txt"), "x").unwrap();
        // An old JSON panel is passed over.
        std::fs::write(committed.join("old.json"), r#"{"pipeui": 1, "id": "old"}"#).unwrap();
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
        std::fs::create_dir_all(panels.join("folder.yaml")).unwrap();
        std::fs::write(panels.join("broken.yaml"), "a: [").unwrap();
        std::fs::write(panels.join("other.yaml"), to_text(&panel("wrong"))).unwrap();
        let errors: Vec<PanelError> = read_panels(root)
            .into_iter()
            .map(|(_, p)| p.unwrap_err())
            .collect();
        assert!(
            errors[0].to_string().starts_with("not a panel file: "),
            "{errors:?}"
        );
        assert!(
            matches!(&errors[1], PanelError::Read { path, .. } if path.ends_with("folder.yaml")),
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
    fn only_yaml_files_name_panels() {
        assert_eq!(
            panel_stem(Path::new("/x/arch.yaml")),
            Some("arch".to_string())
        );
        assert_eq!(panel_stem(Path::new("/x/arch.json")), None);
        assert_eq!(panel_stem(Path::new("/")), None);
    }
}
