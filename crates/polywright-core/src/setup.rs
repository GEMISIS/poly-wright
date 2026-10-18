//! What PolyWright needs to be ready, and what is missing.

use serde::{Deserialize, Serialize};

use crate::decision::AutonomyLevel;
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
    /// Whether the project folder is the root of a git repository, which
    /// task branches need.
    pub git_repo: bool,
    /// Why git is not usable as it is, such as "inside the repository at
    /// /code/app": a folder nested in another repository is not its own
    /// repository, and tasks would run on the parent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_note: Option<String>,
    /// The autonomy level in effect for this project.
    #[serde(default)]
    pub autonomy: AutonomyLevel,
    /// Whether that level is the project's own (from its manifest) rather
    /// than the user's default.
    #[serde(default)]
    pub autonomy_from_project: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> SetupReport {
        SetupReport {
            credentials: CredentialStatus {
                source: CredentialSource::Leviath,
                found: Some(KeyOrigin::Environment("META_AI_API_KEY".to_string())),
                detail: "found in the environment".to_string(),
            },
            backend: BackendStatus::Ready {
                version: "lev 0.6.4".to_string(),
            },
            model: "muse-spark-1.3".to_string(),
            project_state: true,
            git_repo: false,
            git_note: Some("inside the repository at /code/app".to_string()),
            autonomy: AutonomyLevel::GuideMe,
            autonomy_from_project: true,
        }
    }

    #[test]
    fn a_report_round_trips_with_its_git_note_and_autonomy() {
        let report = report();
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["git_note"], "inside the repository at /code/app");
        assert_eq!(json["autonomy"], "guide_me");
        assert_eq!(json["autonomy_from_project"], true);
        assert_eq!(serde_json::from_value::<SetupReport>(json).unwrap(), report);
    }

    #[test]
    fn a_report_without_a_git_note_leaves_it_out() {
        let report = SetupReport {
            git_note: None,
            ..report()
        };
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json.get("git_note"), None);
    }

    #[test]
    fn a_report_from_before_the_new_fields_takes_their_defaults() {
        let mut json = serde_json::to_value(report()).unwrap();
        let fields = json.as_object_mut().unwrap();
        for field in ["git_note", "autonomy", "autonomy_from_project"] {
            fields.remove(field);
        }
        assert_eq!(
            serde_json::from_value::<SetupReport>(json).unwrap(),
            SetupReport {
                git_note: None,
                autonomy: AutonomyLevel::Balanced,
                autonomy_from_project: false,
                ..report()
            }
        );
    }
}
