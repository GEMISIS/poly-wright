//! What PolyWright needs to be ready, and what is missing.

use serde::{Deserialize, Serialize};

use crate::capability::{ProviderAuth, ProviderInfo};
use crate::decision::AutonomyLevel;
use crate::panel::PanelStorage;
use crate::settings::CredentialSource;

/// Where an API key was found.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyOrigin {
    /// Leviath's own credentials file.
    LeviathFile,
    /// Leviath's item in the OS credential store.
    LeviathKeychain,
    /// PolyWright's own item in the OS credential store.
    PolyWrightKeychain,
    /// An environment variable, named here.
    Environment(String),
}

/// What PolyWright found for one provider's credential. Lives here, in the
/// lower crate, so the report and the backend's credential provider share it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum ProviderCredential {
    /// Nothing is set up for the provider.
    Missing {
        /// What the user can do about it.
        detail: String,
    },
    /// An API key is available.
    Key {
        /// Where it was found.
        origin: KeyOrigin,
    },
    /// A browser sign-in is granted.
    Grant {
        /// The signed-in account, when Leviath knows it.
        account: Option<String>,
        /// The subscription plan, when Leviath knows it.
        plan: Option<String>,
    },
    /// The credential store refused or is locked.
    StoreUnavailable {
        /// What the store said.
        detail: String,
    },
}

/// One provider as the Setup panel shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderReport {
    /// Leviath's id for the provider.
    pub id: String,
    /// The name to show.
    pub name: String,
    /// How it proves who the user is.
    pub auth: ProviderAuth,
    /// Whether it is connected.
    pub state: ProviderCredential,
    /// Whether it is the provider the Project Agent runs on.
    pub is_default: bool,
    /// Whether it is connected and in Leviath's provider preference, so
    /// specialists can run on it.
    pub is_ready_for_specialists: bool,
}

/// Where one provider stands in Leviath's preference for specialists.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SpecialistStanding {
    /// Leviath's id for the provider.
    pub provider: String,
    /// The name to show.
    pub name: String,
    /// Where it stands.
    pub standing: ProviderPreference,
}

/// What a report from before the provider catalog says is the default.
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

/// Where a provider stands in Leviath's provider preference, which decides
/// what a specialist's bare model name (one with no provider) runs on. The
/// preference is `provider_order`, or `default_provider` alone when that
/// order is empty, and a provider outside it never serves a bare name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum ProviderPreference {
    /// Not checked yet, or Leviath could not be asked.
    #[default]
    Unknown,
    /// Leviath has no key for the provider, or has it turned off: there is
    /// nothing for specialists to use yet.
    NotSetUp,
    /// It is in the preference, so specialists can run on it.
    Preferred {
        /// Whether PolyWright just made it Leviath's default provider,
        /// because it was the only provider set up and nothing else was
        /// preferred.
        #[serde(default)]
        made_default: bool,
    },
    /// It is set up, but the preference leaves it out, so a bare model name
    /// never lands on it.
    LeftOut {
        /// The providers that are preferred, best first.
        preference: Vec<String>,
    },
}

impl ProviderPreference {
    /// Where `provider` stands, from every provider Leviath knows and its
    /// preference, best first (`provider_order`, or the default provider
    /// alone when that is empty).
    pub fn of(provider: &str, providers: &[ProviderInfo], preference: &[String]) -> Self {
        let set_up = providers
            .iter()
            .any(|known| known.id == provider && known.configured);
        if !set_up {
            Self::NotSetUp
        } else if preference.iter().any(|name| name == provider) {
            Self::Preferred {
                made_default: false,
            }
        } else {
            Self::LeftOut {
                preference: preference.to_vec(),
            }
        }
    }

    /// The providers preferred instead, when the provider is set up but the
    /// preference leaves it out: what the user is offered to change.
    pub fn left_out(&self) -> Option<&[String]> {
        match self {
            Self::LeftOut { preference } => Some(preference),
            Self::Unknown | Self::NotSetUp | Self::Preferred { .. } => None,
        }
    }
}

/// What one change to Leviath's provider preference came to.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PreferenceChange {
    /// Where the provider asked about stands afterwards.
    pub standing: ProviderPreference,
    /// The providers PolyWright put into the preference in this change,
    /// which the caller records in
    /// [`UserSettings::preferred_by_polywright`](crate::settings::UserSettings::preferred_by_polywright)
    /// so a later change may reorder them, and only them.
    pub added: Vec<String>,
}

impl PreferenceChange {
    /// A change that added nothing and left the provider at `standing`.
    pub fn unchanged(standing: ProviderPreference) -> Self {
        Self {
            standing,
            added: Vec::new(),
        }
    }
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
    /// Whether the project folder is the root of a git repository: optional,
    /// since tasks land without one, but committing landed tasks needs it.
    pub git_repo: bool,
    /// Whether version control is worth showing for this project: the
    /// folder is already in a repository, or the work is code (its
    /// [domains](crate::project_map::domains) say so). A film edit or a
    /// manuscript with no repository never sees it. Reports from before
    /// this was known show it.
    #[serde(default = "shown")]
    pub show_version_control: bool,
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
    /// The user's default autonomy level, which projects without their own
    /// follow.
    #[serde(default)]
    pub default_autonomy: AutonomyLevel,
    /// Whether specialists run commands without asking (see
    /// [`UserSettings::run_without_asking`](crate::settings::UserSettings::run_without_asking)).
    #[serde(default)]
    pub run_without_asking: bool,
    /// Where the user's Meta key stands in Leviath's provider preference,
    /// which decides whether specialists can run on it.
    #[serde(default)]
    pub meta_preference: ProviderPreference,
    /// Where the user keeps new panels' files by default (see
    /// [`UserSettings::panel_storage`](crate::settings::UserSettings::panel_storage)).
    #[serde(default)]
    pub panel_storage: PanelStorage,
    /// Whether each landed task is committed to git (see
    /// [`UserSettings::commit_landed`](crate::settings::UserSettings::commit_landed)).
    #[serde(default)]
    pub commit_landed: bool,
    /// Every provider PolyWright shows, with what was found for each. The
    /// provider catalog's replacement for `credentials` and `meta_preference`.
    #[serde(default)]
    pub providers: Vec<ProviderReport>,
    /// The provider the Project Agent runs on.
    #[serde(default = "crate::settings::default_provider")]
    pub default_provider: String,
    /// Where each shown provider stands for specialists.
    #[serde(default)]
    pub specialists: Vec<SpecialistStanding>,
}

/// What a report from before a field was known says: show it.
fn shown() -> bool {
    true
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
            show_version_control: true,
            git_note: Some("inside the repository at /code/app".to_string()),
            autonomy: AutonomyLevel::GuideMe,
            autonomy_from_project: true,
            default_autonomy: AutonomyLevel::Autonomous,
            run_without_asking: true,
            meta_preference: ProviderPreference::LeftOut {
                preference: vec!["anthropic".to_string()],
            },
            panel_storage: PanelStorage::Local,
            commit_landed: true,
            providers: vec![ProviderReport {
                id: "codex".to_string(),
                name: "ChatGPT (OpenAI)".to_string(),
                auth: ProviderAuth::SignIn,
                state: ProviderCredential::Grant {
                    account: Some("me@example.com".to_string()),
                    plan: None,
                },
                is_default: false,
                is_ready_for_specialists: true,
            }],
            default_provider: "codex".to_string(),
            specialists: vec![SpecialistStanding {
                provider: "codex".to_string(),
                name: "ChatGPT (OpenAI)".to_string(),
                standing: ProviderPreference::Preferred {
                    made_default: false,
                },
            }],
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
        for field in [
            "git_note",
            "autonomy",
            "autonomy_from_project",
            "default_autonomy",
            "run_without_asking",
            "meta_preference",
            "panel_storage",
            "commit_landed",
            "show_version_control",
            "providers",
            "default_provider",
            "specialists",
        ] {
            fields.remove(field);
        }
        assert_eq!(
            serde_json::from_value::<SetupReport>(json).unwrap(),
            SetupReport {
                git_note: None,
                autonomy: AutonomyLevel::Balanced,
                autonomy_from_project: false,
                default_autonomy: AutonomyLevel::Balanced,
                run_without_asking: false,
                meta_preference: ProviderPreference::Unknown,
                panel_storage: PanelStorage::Committed,
                commit_landed: false,
                providers: Vec::new(),
                default_provider: "openrouter".to_string(),
                specialists: Vec::new(),
                ..report()
            }
        );
    }

    #[test]
    fn an_unchanged_preference_added_nothing() {
        let change = PreferenceChange::unchanged(ProviderPreference::NotSetUp);
        assert_eq!(change.standing, ProviderPreference::NotSetUp);
        assert!(change.added.is_empty());
    }

    #[test]
    fn every_credential_state_reads_as_its_state() {
        let all = [
            ProviderCredential::Missing {
                detail: "add a key".to_string(),
            },
            ProviderCredential::Key {
                origin: KeyOrigin::LeviathFile,
            },
            ProviderCredential::Grant {
                account: None,
                plan: Some("plus".to_string()),
            },
            ProviderCredential::StoreUnavailable {
                detail: "locked".to_string(),
            },
        ];
        for state in all {
            let json = serde_json::to_value(&state).unwrap();
            assert!(json["state"].is_string());
            assert_eq!(
                serde_json::from_value::<ProviderCredential>(json).unwrap(),
                state
            );
        }
        assert_eq!(
            serde_json::to_value(KeyOrigin::LeviathFile).unwrap(),
            "leviath_file"
        );
    }

    fn provider(id: &str, configured: bool) -> ProviderInfo {
        ProviderInfo {
            id: id.to_string(),
            name: id.to_string(),
            auth: crate::capability::ProviderAuth::ApiKey,
            configured,
        }
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_provider_is_preferred_when_the_preference_names_it() {
        let providers = [provider("anthropic", true), provider("meta", true)];
        assert_eq!(
            ProviderPreference::of("meta", &providers, &names(&["anthropic", "meta"])),
            ProviderPreference::Preferred {
                made_default: false
            }
        );
    }

    #[test]
    fn a_provider_the_preference_leaves_out_says_what_is_preferred() {
        let providers = [provider("anthropic", true), provider("meta", true)];
        let found = ProviderPreference::of("meta", &providers, &names(&["anthropic"]));
        assert_eq!(
            found,
            ProviderPreference::LeftOut {
                preference: names(&["anthropic"])
            }
        );
        assert_eq!(found.left_out(), Some(names(&["anthropic"]).as_slice()));
    }

    #[test]
    fn a_provider_not_set_up_or_turned_off_has_nothing_to_use() {
        let off = [provider("meta", false)];
        assert_eq!(
            ProviderPreference::of("meta", &off, &names(&["meta"])),
            ProviderPreference::NotSetUp
        );
        assert_eq!(
            ProviderPreference::of("meta", &[provider("anthropic", true)], &[]),
            ProviderPreference::NotSetUp
        );
        for nothing in [
            ProviderPreference::NotSetUp,
            ProviderPreference::Unknown,
            ProviderPreference::Preferred { made_default: true },
        ] {
            assert_eq!(nothing.left_out(), None);
        }
    }

    #[test]
    fn a_preference_reads_as_its_state() {
        let made = ProviderPreference::Preferred { made_default: true };
        let json = serde_json::to_value(&made).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "state": "preferred", "made_default": true })
        );
        let old = serde_json::json!({ "state": "preferred" });
        assert_eq!(
            serde_json::from_value::<ProviderPreference>(old).unwrap(),
            ProviderPreference::Preferred {
                made_default: false
            }
        );
    }
}
