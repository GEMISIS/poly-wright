//! Per-user settings, kept outside every project in the OS config directory.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::blueprints::{InstalledAgent, KeptAgent};
use crate::capability::limits::Limits;
use crate::capability::purposes::Learned;
use crate::capability::routing::Retired;
use crate::decision::AutonomyLevel;
use crate::files;
use crate::panel::PanelStorage;
use crate::providers;
use crate::saved_agents::SavedAgent;
use crate::setup::{PreferenceChange, Withdrawal};

/// The model PolyWright's own agents use by default.
pub const DEFAULT_MODEL: &str = "muse-spark-1.3";

/// The directory under the OS config directory that holds PolyWright's
/// per-user files.
pub const CONFIG_DIR_NAME: &str = "dev.polywright.app";

/// The settings file's name inside [`CONFIG_DIR_NAME`].
pub const SETTINGS_FILE_NAME: &str = "settings.toml";

/// The version of first-run setup this build walks new users through. A user
/// whose settings record an older version, or none, is shown it.
pub const ONBOARDING_VERSION: u32 = 1;

/// The user's settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UserSettings {
    /// The default autonomy level for projects that do not set their own.
    #[serde(default)]
    pub autonomy: AutonomyLevel,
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
    /// The version of first-run setup the user finished, or `None` before
    /// they have (see [`ONBOARDING_VERSION`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onboarding: Option<u32>,
    /// Whether specialists run commands, and use every other tool, without
    /// asking first: fastest, but a mistaken command runs too. Off by
    /// default. It applies to runs started after it changes; the Project
    /// Agent's one-way doors still ask.
    #[serde(default)]
    pub run_without_asking: bool,
    /// Where new panels' files are kept: committed with the project (the
    /// default), or on this machine only. A project can choose for itself
    /// (see [`ProjectManifest::panel_storage`](crate::manifest::ProjectManifest::panel_storage)).
    #[serde(default)]
    pub panel_storage: PanelStorage,
    /// Whether each landed task is committed to git, on the project's
    /// current branch, in a project that uses git. Off by default: without
    /// it PolyWright never touches a project's `.git`.
    #[serde(default)]
    pub commit_landed: bool,
    /// The routing rules PolyWright once kept for the user
    /// ([`crate::capability::routing`]). They are no longer applied: they
    /// are read only so the notice that drops them can list them, and are
    /// never written back.
    #[serde(default, skip_serializing)]
    pub routing: Retired,
    /// The models the user connected through the provider scout, with the
    /// purposes each is made for, which PolyWright reads alongside its
    /// bundled table ([`crate::capability::purposes`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub purposes: Vec<Learned>,
    /// What the media models PolyWright ran were seen to make at most
    /// ([`crate::capability::limits`]): a sound or clip that landed shorter
    /// than its spec asked, by the bare model name, for every project on
    /// this machine. Only landing writes it, only on such a shortfall.
    #[serde(default, skip_serializing_if = "Limits::is_empty")]
    pub limits: Limits,
    /// The provider the Project Agent runs on when more than one is
    /// connected (see [`crate::providers`]).
    #[serde(
        default = "default_provider",
        skip_serializing_if = "is_default_provider"
    )]
    pub default_provider: String,
    /// The providers PolyWright itself put in Leviath's provider preference,
    /// so it can take back only what it added.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub preferred_by_polywright: Vec<String>,
    /// The provider PolyWright filled Leviath's `default_provider` with (on
    /// a first fill of an empty preference, see
    /// [`crate::setup::PreferenceChange`]), as opposed to the user or
    /// Leviath naming it. Only while the default still names it may
    /// PolyWright move that default when the provider's key is forgotten.
    /// Missing means none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_filled_by_polywright: Option<String>,
    /// The built-in agents PolyWright installed into Leviath as
    /// blueprints, by blueprint name: what it installed, so it can tell
    /// its own copy from one changed since ([`crate::blueprints`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub installed_agents: BTreeMap<String, InstalledAgent>,
    /// The installed blueprints the user chose to keep rather than replace
    /// with PolyWright's, by blueprint name, until either side changes.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub kept_agents: BTreeMap<String, KeptAgent>,
    /// The project agents the user saved into Leviath as blueprints, by
    /// blueprint name: what PolyWright saved, so it offers to remove only
    /// those ([`crate::saved_agents`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub saved_agents: BTreeMap<String, SavedAgent>,
}

pub(crate) fn default_provider() -> String {
    providers::DEFAULT_PROVIDER.to_string()
}

/// Whether `provider` is the built-in default, which is then not written, so
/// an untouched setting is never kept as an explicit choice.
fn is_default_provider(provider: &String) -> bool {
    provider == providers::DEFAULT_PROVIDER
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
            model: default_model(),
            effort: default_effort(),
            projects_folder: None,
            onboarding: None,
            run_without_asking: false,
            panel_storage: PanelStorage::Committed,
            commit_landed: false,
            routing: Retired::default(),
            purposes: Vec::new(),
            limits: Limits::new(),
            default_provider: default_provider(),
            preferred_by_polywright: Vec::new(),
            default_filled_by_polywright: None,
            installed_agents: BTreeMap::new(),
            kept_agents: BTreeMap::new(),
            saved_agents: BTreeMap::new(),
        }
    }
}

impl UserSettings {
    /// The folder new projects are created in: the one the user chose, else
    /// `default` (the sandbox's own `Projects` folder, say).
    pub fn projects_folder_or(&self, default: PathBuf) -> PathBuf {
        self.projects_folder.clone().unwrap_or(default)
    }

    /// The model the user picked to override the ranked defaults, or `None`
    /// when [`UserSettings::model`] is empty or still the legacy
    /// [`DEFAULT_MODEL`] every older install carries.
    pub fn model_override(&self) -> Option<&str> {
        override_of(&self.model)
    }

    /// Note that PolyWright put `added` into Leviath's provider preference,
    /// each once, so a later change may move them and nothing else.
    /// Returns whether the settings changed and need saving.
    pub fn record_preferred(&mut self, added: &[String]) -> bool {
        let before = self.preferred_by_polywright.len();
        for provider in added {
            if !self.preferred_by_polywright.contains(provider) {
                self.preferred_by_polywright.push(provider.clone());
            }
        }
        self.preferred_by_polywright.len() != before
    }

    /// Record `change` to Leviath's provider preference: what PolyWright
    /// added ([`UserSettings::record_preferred`]), and whether it filled
    /// the default provider ([`PreferenceChange::filled_default`]).
    /// Returns whether the settings changed and need saving.
    pub fn record_change(&mut self, change: &PreferenceChange) -> bool {
        let added = self.record_preferred(&change.added);
        let filled = change
            .filled_default()
            .then(|| change.added.first().cloned())
            .flatten();
        self.record_default(filled) || added
    }

    /// Note that PolyWright filled the default provider with `provider`
    /// (`None`: it did not fill it). Returns whether the settings changed
    /// and need saving.
    fn record_default(&mut self, provider: Option<String>) -> bool {
        let moved = provider.is_some() && self.default_filled_by_polywright != provider;
        if moved {
            self.default_filled_by_polywright = provider;
        }
        moved
    }

    /// What PolyWright added to Leviath's preference, when it filled the
    /// default and the default is `provider`'s: the only providers it may
    /// promote to default if `provider` goes. `None` when it did not.
    /// Without a record (a default filled before it was kept), a provider
    /// PolyWright added is taken as the one it filled the default with.
    pub fn own_default_for(&self, provider: &str) -> Option<Vec<String>> {
        let ours = &self.preferred_by_polywright;
        let filled = match &self.default_filled_by_polywright {
            Some(named) => named == provider,
            None => ours.iter().any(|name| name == provider),
        };
        filled.then(|| ours.clone())
    }

    /// Note what `withdrawal` of `provider` from Leviath's preference came
    /// to: `provider` left it, and the default moved to a provider
    /// PolyWright added. Returns whether the settings changed and need
    /// saving.
    pub fn record_withdrawal(&mut self, provider: &str, withdrawal: &Withdrawal) -> bool {
        let dropped = withdrawal.removed && self.drop_preferred(provider);
        let moved = match &withdrawal.promoted {
            Some(promoted) => {
                let added = self.record_preferred(std::slice::from_ref(promoted));
                self.record_default(Some(promoted.clone())) || added
            }
            None => false,
        };
        dropped || moved
    }

    /// Whether the user chose to keep the blueprint `name` while Leviath
    /// has the revision `installed` and PolyWright ships `shipped`.
    pub fn keeps_agent(&self, name: &str, installed: &str, shipped: &str) -> bool {
        self.kept_agents
            .get(name)
            .is_some_and(|kept| kept.installed == installed && kept.shipped == shipped)
    }

    /// Note that PolyWright took `provider` back out of Leviath's provider
    /// preference. Returns whether the settings changed and need saving.
    pub fn drop_preferred(&mut self, provider: &str) -> bool {
        let before = self.preferred_by_polywright.len();
        self.preferred_by_polywright.retain(|name| name != provider);
        self.preferred_by_polywright.len() != before
    }
}

/// The override `model` names, as typed or stored: `None` when it is
/// empty or the legacy [`DEFAULT_MODEL`], which mean PolyWright picks.
pub fn override_of(model: &str) -> Option<&str> {
    let model = model.trim();
    (!model.is_empty() && model != DEFAULT_MODEL).then_some(model)
}

/// Whether first-run setup is still to do for a user who finished version
/// `done` of it: never finished, or finished in an older version than
/// [`ONBOARDING_VERSION`].
pub fn onboarding_due(done: Option<u32>) -> bool {
    done.is_none_or(|done| done < ONBOARDING_VERSION)
}

/// The folder new projects are created in until the user chooses another:
/// `Projects` in the user's home directory.
pub fn default_projects_folder() -> PathBuf {
    projects_folder_in(dirs::home_dir())
}

/// `Projects` inside `home`, or a bare `Projects` (relative to wherever
/// PolyWright is run) when the OS reports no home directory.
pub(crate) fn projects_folder_in(home: Option<PathBuf>) -> PathBuf {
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
