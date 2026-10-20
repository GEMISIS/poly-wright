//! A [`StateStore`] over JSON files.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{port_error, read_file, write_atomic};
use crate::host::{PortError, PortErrorKind, StateKey, StateStore, Storage};
use crate::path::ProjectPath;

/// What an attached value's folder name ends with.
const ATTACHED: &str = ".d";

/// State as pretty-printed JSON files under one folder:
///
/// - `<dir>/<local|shared>/state/<panel>/<key>.json`;
/// - `<dir>/<local|shared>/attached/<path>.d/<panel>--<key>.json` for a
///   value attached to the project file `<path>`, which moves with it.
///
/// Writes are atomic but not debounced. `orphans` checks attached files
/// against the project root.
#[derive(Debug, Clone)]
pub struct JsonStateStore {
    /// Where the files go.
    dir: PathBuf,
    /// The project root, to tell whether an attached file still exists.
    project: PathBuf,
}

impl JsonStateStore {
    /// State in `dir`, for the project at `project`.
    pub fn new(dir: impl Into<PathBuf>, project: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            project: project.into(),
        }
    }

    /// The folder for `storage`.
    fn storage(&self, storage: Storage) -> PathBuf {
        let name = match storage {
            Storage::Local => "local",
            Storage::Shared => "shared",
        };
        self.dir.join(name)
    }

    /// Where values attached to `path` go.
    fn attached(&self, storage: Storage, path: &ProjectPath) -> PathBuf {
        let folder = format!("{path}{ATTACHED}");
        self.storage(storage).join("attached").join(folder)
    }

    /// Where `key`'s value goes.
    fn file(&self, key: &StateKey) -> PathBuf {
        match &key.attach {
            Some(path) => {
                let name = format!("{}--{}.json", key.panel, key.key);
                self.attached(key.storage, path).join(name)
            }
            None => self
                .storage(key.storage)
                .join("state")
                .join(&key.panel)
                .join(format!("{}.json", key.key)),
        }
    }
}

/// The attached folders under `dir`, as the project paths they belong to
/// (`a/b.json.d` is `a/b.json`).
fn attached_folders(dir: &Path, prefix: &str, out: &mut Vec<(ProjectPath, PathBuf)>) {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    for entry in entries.filter(|entry| entry.path().is_dir()) {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = format!("{prefix}{name}");
        match path.strip_suffix(ATTACHED).map(ProjectPath::new) {
            Some(Ok(project)) => out.push((project, entry.path())),
            _ => attached_folders(&entry.path(), &format!("{path}/"), out),
        }
    }
}

impl StateStore for JsonStateStore {
    fn load(&self, key: &StateKey) -> Result<Option<Value>, PortError> {
        let Some(data) = read_file(&self.file(key))? else {
            return Ok(None);
        };
        serde_json::from_slice(&data).map(Some).map_err(|e| {
            let message = format!("the stored value for {:?} is not JSON: {e}", key.key);
            PortError::new(PortErrorKind::Invalid, message)
        })
    }

    fn save(&self, key: &StateKey, value: &Value) -> Result<(), PortError> {
        let mut text = serde_json::to_vec_pretty(value).unwrap_or_default();
        text.push(b'\n');
        write_atomic(&self.file(key), &text)
    }

    fn remove(&self, key: &StateKey) -> Result<(), PortError> {
        match fs::remove_file(self.file(key)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(port_error(&error)),
            _ => Ok(()),
        }
    }

    fn rename(&self, from: &ProjectPath, to: &ProjectPath) -> Result<(), PortError> {
        for storage in [Storage::Local, Storage::Shared] {
            let (old, new) = (self.attached(storage, from), self.attached(storage, to));
            if old.is_dir() {
                let parent = new.parent().unwrap_or(Path::new("."));
                fs::create_dir_all(parent)
                    .and_then(|()| fs::rename(&old, &new))
                    .map_err(|e| port_error(&e))?;
            }
        }
        Ok(())
    }

    fn orphans(&self, panel: &str) -> Result<Vec<StateKey>, PortError> {
        let mut keys = Vec::new();
        for storage in [Storage::Local, Storage::Shared] {
            let mut folders = Vec::new();
            attached_folders(&self.storage(storage).join("attached"), "", &mut folders);
            let gone = folders
                .into_iter()
                .filter(|(path, _)| !self.project.join(path.as_str()).exists());
            for (path, folder) in gone {
                let names = fs::read_dir(folder).into_iter().flatten().flatten();
                for name in names.map(|entry| entry.file_name().to_string_lossy().into_owned()) {
                    let key = name
                        .strip_suffix(".json")
                        .and_then(|stem| stem.split_once("--"))
                        .filter(|(owner, _)| *owner == panel)
                        .map(|(_, key)| key.to_owned());
                    keys.extend(key.map(|key| StateKey {
                        panel: panel.to_owned(),
                        key,
                        attach: Some(path.clone()),
                        storage,
                    }));
                }
            }
        }
        keys.sort_by(|a, b| (&a.attach, &a.key).cmp(&(&b.attach, &b.key)));
        Ok(keys)
    }
}
