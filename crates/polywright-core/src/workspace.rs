//! The generated workspace: the panels a project has beyond the built-in
//! pages.
//!
//! Each panel is a file of its own (see [`crate::panel`]), committed with
//! the project or kept on this machine only. `.polywright/workspace.toml`
//! keeps what the files do not: the panels' order, and whether the user
//! accepted each one. A workspace written before panels had files holds
//! them inline, as `views`; it is still read, and the next save moves each
//! one to its file.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::MARKER_DIR;
use crate::panel::{PanelError, PanelFile, PanelStorage, valid_panel_id};

/// The views generated for a project.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceManifest {
    /// The views, in display order.
    #[serde(default)]
    pub views: Vec<ViewSpec>,
}

/// One generated view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewSpec {
    /// A stable id, unique within the workspace, such as `open-todos`.
    pub id: String,
    /// The title shown in the Views list.
    pub title: String,
    /// What the view is for.
    #[serde(default)]
    pub description: String,
    /// The view's UI as an A2UI v0.9 subset document: `{"components": [...],
    /// "data": {...}}`. Validated by polywright-a2ui before it is stored or drawn.
    /// Stored as JSON text, so any JSON value (including `null`, which TOML
    /// cannot represent) survives a save.
    #[serde(serialize_with = "json_text", deserialize_with = "from_json_text")]
    pub a2ui: serde_json::Value,
    /// Whether the user accepted it. Proposed views are shown, marked as
    /// proposals, until accepted or removed.
    pub accepted: bool,
    /// Where its file is kept: committed with the project, or on this
    /// machine only.
    #[serde(default)]
    pub storage: PanelStorage,
    /// Why its file could not be read, for a panel whose file is broken. It
    /// stays in the list, saying so, until the file is fixed or the panel is
    /// removed; a save never rewrites a broken panel's file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl ViewSpec {
    /// The view as its panel file holds it.
    pub fn panel_file(&self) -> PanelFile {
        PanelFile {
            id: self.id.clone(),
            title: self.title.clone(),
            description: self.description.clone(),
            a2ui: self.a2ui.clone(),
        }
    }

    /// The view `panel`'s file holds, kept in `storage`.
    pub fn from_panel(panel: PanelFile, storage: PanelStorage, accepted: bool) -> Self {
        Self {
            id: panel.id,
            title: panel.title,
            description: panel.description,
            a2ui: panel.a2ui,
            accepted,
            storage,
            error: None,
        }
    }

    /// The panel whose file, `<id>.json` in `storage`, could not be read for
    /// `error`. It is titled by its id, which is all that is known of it.
    pub fn broken(id: &str, storage: PanelStorage, error: &PanelError, accepted: bool) -> Self {
        Self {
            id: id.to_string(),
            title: id.to_string(),
            description: String::new(),
            a2ui: serde_json::Value::Null,
            accepted,
            storage,
            error: Some(error.to_string()),
        }
    }
}

/// `.polywright/workspace.toml` as it is kept: each panel's place in the
/// list and whether it is accepted, the panels themselves being files.
/// `views` is the older form, every panel inline: it is read and never
/// written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct WorkspaceFile {
    /// The panels, in display order.
    #[serde(default)]
    pub(crate) panels: Vec<PanelEntry>,
    /// Panels kept inline by an older PolyWright.
    #[serde(default, skip_serializing)]
    pub(crate) views: Vec<ViewSpec>,
}

/// One panel's line in [`WorkspaceFile`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PanelEntry {
    /// The panel's id, which names its file.
    pub(crate) id: String,
    /// Whether the user accepted it.
    pub(crate) accepted: bool,
}

/// A panel file as it was found: its name (without `.json`), where it is
/// kept, and the panel, or why it could not be read.
pub(crate) type FoundPanel = (String, PanelStorage, Result<PanelFile, PanelError>);

impl WorkspaceFile {
    /// What `workspace.toml` keeps of `workspace`.
    pub(crate) fn of(workspace: &WorkspaceManifest) -> Self {
        Self {
            panels: workspace
                .views
                .iter()
                .map(|view| PanelEntry {
                    id: view.id.clone(),
                    accepted: view.accepted,
                })
                .collect(),
            views: Vec::new(),
        }
    }

    /// The workspace this file and the panel files `found` describe
    /// together, in this order: the panels the file lists that have a file;
    /// then the panels still inline, each under an id a file can take; then
    /// every other panel file, by name, accepted (it came with the project,
    /// or with a change the user applied). A name found both committed and
    /// local is the first one found.
    pub(crate) fn assemble(self, mut found: Vec<FoundPanel>) -> WorkspaceManifest {
        let mut views: Vec<ViewSpec> = Vec::new();
        for entry in &self.panels {
            if !listed(&views, &entry.id)
                && let Some(view) = take(&mut found, &entry.id, entry.accepted)
            {
                views.push(view);
            }
        }
        for mut view in self.views {
            view.id = file_id(&view.id);
            if !listed(&views, &view.id) {
                // A file of the same name is the newer copy.
                let file = take(&mut found, &view.id, view.accepted);
                views.push(file.unwrap_or(view));
            }
        }
        for (name, storage, panel) in found {
            if !listed(&views, &name) {
                views.push(view_of(&name, storage, panel, true));
            }
        }
        WorkspaceManifest { views }
    }
}

/// Whether `views` has the view `id` already.
fn listed(views: &[ViewSpec], id: &str) -> bool {
    views.iter().any(|view| view.id == id)
}

/// The first panel file named `name` in `found`, taken out of it, as a view.
fn take(found: &mut Vec<FoundPanel>, name: &str, accepted: bool) -> Option<ViewSpec> {
    let at = found.iter().position(|(stem, ..)| stem == name)?;
    let (stem, storage, panel) = found.remove(at);
    Some(view_of(&stem, storage, panel, accepted))
}

/// The view of the panel file named `name`: the panel, or its error.
fn view_of(
    name: &str,
    storage: PanelStorage,
    panel: Result<PanelFile, PanelError>,
    accepted: bool,
) -> ViewSpec {
    match panel {
        Ok(panel) => ViewSpec::from_panel(panel, storage, accepted),
        Err(error) => ViewSpec::broken(name, storage, &error, accepted),
    }
}

/// Where the files kept on this machine only go, relative to the project
/// root: `.polywright/local/`, which `.polywright/.gitignore` lists.
pub const LOCAL_FILES: &str = ".polywright/local/";

/// The committed file of the panel `id`, relative to the project root and
/// written with `/` on every system, as git names it in a task's changes.
pub fn panel_file(id: &str) -> String {
    format!("{MARKER_DIR}/panels/{id}.json")
}

/// The folders in `.polywright/` that are PolyWright's own: nothing a panel
/// binds in them moves with it.
const OWN_FOLDERS: [&str; 6] = [
    "agents",
    "conversations",
    "tasks",
    "worktrees",
    "panels",
    "local",
];

/// Where `path`, a file a panel binds, goes when the panel moves to
/// `storage` and takes its files with it: from under `docs/` or a folder of
/// `.polywright/` to the same place under [`LOCAL_FILES`], or back. `None`
/// for a file that stays where it is: one elsewhere in the project, one of
/// PolyWright's own, or one kept that way already.
pub fn moved_file(path: &str, storage: PanelStorage) -> Option<String> {
    match storage {
        PanelStorage::Local if path.starts_with("docs/") => Some(format!("{LOCAL_FILES}{path}")),
        PanelStorage::Local => path
            .strip_prefix(".polywright/")
            .filter(|rest| movable(rest))
            .map(|rest| format!("{LOCAL_FILES}{rest}")),
        PanelStorage::Committed => {
            let rest = path.strip_prefix(LOCAL_FILES)?;
            if rest.starts_with("docs/") {
                Some(rest.to_string())
            } else {
                movable(rest).then(|| format!(".polywright/{rest}"))
            }
        }
    }
}

/// Whether `rest`, a path inside `.polywright/`, is in a folder that is not
/// PolyWright's own.
fn movable(rest: &str) -> bool {
    rest.split_once('/')
        .is_some_and(|(folder, name)| !name.is_empty() && !OWN_FOLDERS.contains(&folder))
}

/// `id` as a panel file can be named: lowercase, every character a panel id
/// cannot hold made a dash, at most 64 characters, and `panel` when nothing
/// is left. A valid id stays as it is.
pub(crate) fn file_id(id: &str) -> String {
    if valid_panel_id(id) {
        return id.to_string();
    }
    let mut name: String = id
        .trim()
        .chars()
        .map(|c| match c.to_ascii_lowercase() {
            c @ ('a'..='z' | '0'..='9') => c,
            _ => '-',
        })
        .collect();
    // Every character is ASCII now, so this cuts between characters.
    name.truncate(64);
    if name.is_empty() {
        "panel".to_string()
    } else {
        name
    }
}

/// Serialize a JSON value as JSON text, for a TOML file.
pub(crate) fn json_text<S: Serializer>(
    value: &serde_json::Value,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&value.to_string())
}

/// Read a JSON value stored as JSON text by [`json_text`].
pub(crate) fn from_json_text<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<serde_json::Value, D::Error> {
    let text = String::deserialize(deserializer)?;
    serde_json::from_str(&text).map_err(serde::de::Error::custom)
}

#[cfg(test)]
mod tests;
