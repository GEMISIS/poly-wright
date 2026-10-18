//! What PolyWright needs to be ready, and what is missing.

use serde::{Deserialize, Serialize};

use crate::settings::CredentialSource;

/// Where an API key was found.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyOrigin {
    /// Leviath's item in the OS credential store.
    LeviathKeychain,
    /// PolyWright's own item in the OS credential store.
    PolyWrightKeychain,
    /// An environment variable, named here.
    Environment(String),
}

/// Whether the model API key is available.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CredentialStatus {
    /// Where PolyWright looks for the key.
    pub source: CredentialSource,
    /// Where the key was found, or `None` when there is none.
    pub found: Option<KeyOrigin>,
    /// What the user can do about a missing key, or a note about the one found.
    pub detail: String,
}

/// Whether Leviath is installed and usable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum BackendStatus {
    /// Not checked yet.
    Unknown,
    /// Ready to run specialist tasks.
    Ready {
        /// The backend's version, such as `lev 0.6.4`.
        version: String,
    },
    /// Not installed, or not found on the user's PATH.
    NotInstalled {
        /// How to install it.
        hint: String,
    },
    /// Installed but not usable until the user acts, for example because the
    /// running daemon is a different build that starting PolyWright's sidecar
    /// would replace.
    NeedsAttention {
        /// What is wrong.
        problem: String,
        /// What to do about it.
        remedy: String,
    },
}

/// Everything the Setup panel shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupReport {
    /// The model API key.
    pub credentials: CredentialStatus,
    /// Leviath, which runs specialist tasks.
    pub backend: BackendStatus,
    /// The model the Project Agent uses.
    pub model: String,
    /// Whether the project has a `.polywright/` directory yet.
    pub project_state: bool,
    /// Whether the project is a git repository, which task branches need.
    pub git_repo: bool,
}
