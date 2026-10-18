//! Per-user settings, kept outside every project in the OS config directory.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::decision::AutonomyLevel;
use crate::files;

/// Where the API key comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CredentialSource {
    /// Share Leviath's key through the OS credential store (the default).
    #[default]
    Leviath,
    /// Keep a separate key for PolyWright.
    PolyWright,
}

/// The model PolyWright's own agents use by default.
pub const DEFAULT_MODEL: &str = "muse-spark-1.3";

/// The directory under the OS config directory that holds PolyWright's
/// per-user files.
pub const CONFIG_DIR_NAME: &str = "dev.polywright.app";

/// The settings file's name inside [`CONFIG_DIR_NAME`].
pub const SETTINGS_FILE_NAME: &str = "settings.toml";

/// The user's settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserSettings {
    /// The default autonomy level for projects that do not set their own.
    #[serde(default)]
    pub autonomy: AutonomyLevel,
    /// Where the API key comes from.
    #[serde(default)]
    pub credentials: CredentialSource,
    /// The model the Project Agent uses.
    #[serde(default = "default_model")]
    pub model: String,
    /// The reasoning effort the Project Agent asks for, such as `low`.
    #[serde(default = "default_effort")]
    pub effort: String,
    /// The folder new projects are created in, or `None` for the default,
    /// `~/Projects` (see [`default_projects_folder`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projects_folder: Option<PathBuf>,
}

fn default_model() -> String {
    DEFAULT_MODEL.to_string()
}

fn default_effort() -> String {
    "low".to_string()
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            autonomy: AutonomyLevel::default(),
            credentials: CredentialSource::default(),
            model: default_model(),
            effort: default_effort(),
            projects_folder: None,
        }
    }
}

impl UserSettings {
    /// The folder new projects are created in: the one the user chose, else
    /// [`default_projects_folder`].
    pub fn effective_projects_folder(&self) -> PathBuf {
        self.projects_folder
            .clone()
            .unwrap_or_else(default_projects_folder)
    }
}

/// The folder new projects are created in until the user chooses another:
/// `Projects` in the user's home directory.
pub fn default_projects_folder() -> PathBuf {
    projects_folder_in(dirs::home_dir())
}

/// `Projects` inside `home`, or a bare `Projects` (relative to wherever
/// PolyWright is run) when the OS reports no home directory.
fn projects_folder_in(home: Option<PathBuf>) -> PathBuf {
    home.map_or_else(
        || PathBuf::from(PROJECTS_DIR_NAME),
        |home| home.join(PROJECTS_DIR_NAME),
    )
}

/// The default projects folder's name inside the home directory.
const PROJECTS_DIR_NAME: &str = "Projects";

/// Why settings could not be read or written.
#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    /// The settings file could not be read or written.
    #[error("could not access {}: {source}", path.display())]
    Io {
        /// The settings file.
        path: PathBuf,
        /// The underlying error.
        #[source]
        source: std::io::Error,
    },
    /// The settings file is not valid TOML for these settings.
    #[error("{} is not a valid settings file: {message}", path.display())]
    Invalid {
        /// The settings file.
        path: PathBuf,
        /// What is wrong with it.
        message: String,
    },
}

/// Loads and saves [`UserSettings`].
pub trait SettingsStore: Send + Sync {
    /// The current settings, or the defaults when none are saved.
    fn load(&self) -> Result<UserSettings, SettingsError>;
    /// Save `settings`.
    fn save(&self, settings: &UserSettings) -> Result<(), SettingsError>;
}

/// Settings in a TOML file, by default `<config dir>/dev.polywright.app/settings.toml`.
pub struct FileSettingsStore {
    path: PathBuf,
}

impl FileSettingsStore {
    /// A store for the settings file at `path`.
    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    /// The default settings path for this user, if the OS has a config directory.
    pub fn default_path() -> Option<PathBuf> {
        dirs::config_dir().map(|dir| dir.join(CONFIG_DIR_NAME).join(SETTINGS_FILE_NAME))
    }

    /// The settings file this store reads and writes.
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    fn io_error(&self, source: std::io::Error) -> SettingsError {
        SettingsError::Io {
            path: self.path.clone(),
            source,
        }
    }
}

impl SettingsStore for FileSettingsStore {
    /// A missing file loads the defaults; a file that is not valid settings
    /// TOML is [`SettingsError::Invalid`], and the caller decides whether to
    /// fall back to the defaults.
    fn load(&self) -> Result<UserSettings, SettingsError> {
        let text = files::read_if_exists(&self.path).map_err(|e| self.io_error(e))?;
        match text {
            Some(text) => parse(&self.path, &text),
            None => Ok(UserSettings::default()),
        }
    }

    /// Writes atomically, creating the settings directory if needed.
    fn save(&self, settings: &UserSettings) -> Result<(), SettingsError> {
        let text =
            toml::to_string_pretty(settings).expect("user settings always serialize to TOML");
        files::write_atomic(&self.path, text.as_bytes()).map_err(|e| self.io_error(e))
    }
}

fn parse(path: &Path, text: &str) -> Result<UserSettings, SettingsError> {
    toml::from_str(text).map_err(|e| SettingsError::Invalid {
        path: path.to_path_buf(),
        message: e.to_string().trim().to_string(),
    })
}

/// Settings held in memory, for tests and for a session that should not persist.
#[derive(Default)]
pub struct MemorySettingsStore {
    settings: Mutex<UserSettings>,
}

impl MemorySettingsStore {
    /// A store holding `settings`.
    pub fn with(settings: UserSettings) -> Self {
        Self {
            settings: Mutex::new(settings),
        }
    }
}

impl SettingsStore for MemorySettingsStore {
    fn load(&self) -> Result<UserSettings, SettingsError> {
        Ok(self
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone())
    }

    fn save(&self, settings: &UserSettings) -> Result<(), SettingsError> {
        *self.settings.lock().unwrap_or_else(|e| e.into_inner()) = settings.clone();
        Ok(())
    }
}

#[cfg(test)]
mod tests;
