//! Per-user settings, kept outside every project in the OS config directory.

use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::decision::AutonomyLevel;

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
        }
    }
}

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
        unimplemented!("work package A implements settings files")
    }

    /// The settings file this store reads and writes.
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl SettingsStore for FileSettingsStore {
    fn load(&self) -> Result<UserSettings, SettingsError> {
        unimplemented!("work package A implements settings files")
    }

    fn save(&self, settings: &UserSettings) -> Result<(), SettingsError> {
        let _ = settings;
        unimplemented!("work package A implements settings files")
    }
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
