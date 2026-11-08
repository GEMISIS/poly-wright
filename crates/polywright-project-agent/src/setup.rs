//! Setup and settings: the setup report, the user's settings and API key,
//! git, project state, and the project's own autonomy level.
//!
//! Only LoadSetup probes the backend, which can mean starting Leviath's
//! sidecar, and reads where the user's Meta key stands in Leviath's provider
//! preference. Every other refresh reports the status from the last probe,
//! so a settings change answers with exactly one report. Two settings
//! changes reach Leviath: a key shared with specialists, through
//! [`Backend::share_key`](polywright_backend::Backend::share_key), and
//! letting specialists use it, through
//! [`Backend::prefer_provider`](polywright_backend::Backend::prefer_provider).

use std::sync::Arc;

use chrono::Utc;
use polywright_core::decision::{
    AutonomyLevel, DecidedBy, DecisionCategory, DecisionRecord, DecisionStatus, Door, Impact,
};
use polywright_core::manifest::ProjectManifest;
use polywright_core::settings::UserSettings;
use polywright_core::setup::{BackendStatus, ProviderPreference, SetupReport};
use polywright_core::worker::{Event, NoticeLevel, Subject};
use polywright_core::{DecisionId, MARKER_DIR, Secret};

use crate::service::Service;

/// The Leviath provider PolyWright's own key is for.
pub(crate) const META_PROVIDER: &str = "meta";

/// What the user is told when sharing their key made Meta Leviath's default
/// provider, since it was the only one set up.
pub(crate) const META_MADE_DEFAULT: &str = "Specialists will use Meta, your only provider.";

/// Why specialists still can't use the Meta key after the user asked.
pub(crate) const NOT_PREFERRED: &str =
    "Leviath didn't take the change, so specialists still can't use your Meta key";

/// How a model id ends when its provider trains on what is sent to it.
pub(crate) const CONTRIBUTOR_SUFFIX: &str = "-contributor";

/// Why a data-sharing model is refused without the user's consent.
pub(crate) const CONTRIBUTOR_REFUSED: &str =
    "That model lets Meta train on what you send. Confirm data sharing to use it.";

/// Why a project's name cannot be blank.
pub(crate) const NAME_REQUIRED: &str = "Give the project a name before saving.";

/// Why project settings cannot be saved before the project has state.
pub(crate) const SET_UP_FIRST: &str = "Set this project up first, then its settings can be saved.";

/// Why a project's own autonomy level cannot be set before it has state.
pub(crate) const NO_PROJECT_STATE: &str = "This project's own autonomy level is kept in \
    .polywright/project.toml. Choose \"Keep state here\" first, or change your default instead.";

/// What a provider command says until it is wired to Leviath.
pub(crate) const PROVIDER_NOT_WIRED: &str = "Connecting providers is not wired up yet.";

impl Service {
    /// LoadSetup: report at once with what is cheap to check, the backend as
    /// not checked yet, then probe the backend and report again, then say
    /// whether it has a GitHub MCP server.
    pub(crate) fn load_setup(self: &Arc<Self>) {
        self.spawn(Box::new(|service| {
            let report = service.setup_report(BackendStatus::Unknown);
            service.emit(Event::Setup(report.clone()));
            let backend = service.probe_backend();
            let meta_preference = service.read_meta_preference(&backend);
            service.emit(Event::Setup(SetupReport {
                backend: backend.clone(),
                meta_preference,
                ..report
            }));
            service.report_integrations(&backend);
        }));
    }

    /// Where the user's Meta key stands in Leviath's provider preference,
    /// read with the backend's `providers` (Leviath's `config` query, which
    /// needs no admin rights) once `backend` is ready, and remembered.
    fn read_meta_preference(&self, backend: &BackendStatus) -> ProviderPreference {
        let standing = match backend {
            BackendStatus::Ready { .. } => match self.runtime.block_on(self.backend.providers()) {
                Ok((providers, order)) => ProviderPreference::of(META_PROVIDER, &providers, &order),
                Err(error) => {
                    tracing::warn!(%error, "Leviath's provider preference could not be read");
                    ProviderPreference::Unknown
                }
            },
            _ => ProviderPreference::Unknown,
        };
        self.remember_meta(standing.clone());
        standing
    }

    /// Remember where the user's Meta key stands.
    fn remember_meta(&self, standing: ProviderPreference) {
        *self
            .meta_preference
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = standing;
    }

    /// Where the user's Meta key stood when it was last read or changed.
    fn last_meta(&self) -> ProviderPreference {
        self.meta_preference
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// LetSpecialistsUseMeta: the user confirmed adding Meta to the end of
    /// Leviath's provider preference (a one-way door that changes their
    /// Leviath setup), so their own order still wins wherever it serves a
    /// model. Reports the setup afterwards either way.
    pub(crate) fn let_specialists_use_meta(self: &Arc<Self>) {
        self.spawn(Box::new(|service| {
            let preferred = service
                .runtime
                .block_on(service.backend.prefer_provider(META_PROVIDER.to_string()));
            match preferred {
                Ok(standing) => service.remember_meta(standing),
                Err(error) => {
                    let message = format!("{NOT_PREFERRED}: {error}");
                    service.refuse_with(NoticeLevel::Warning, Subject::Settings, message);
                }
            }
            service.report_setup();
        }));
    }

    /// Report the setup again, on its own task, without probing the backend.
    pub(crate) fn refresh_setup(self: &Arc<Self>) {
        self.spawn(Box::new(|service| service.report_setup()));
    }

    /// Send the setup report, with the backend's status from its last probe.
    pub(crate) fn report_setup(&self) {
        let backend = self.last_backend();
        self.emit(Event::Setup(self.setup_report(backend)));
    }

    /// Probe the backend and remember what it said.
    pub(crate) fn probe_backend(&self) -> BackendStatus {
        let status = self.runtime.block_on(self.backend.probe());
        *self
            .backend_status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = status.clone();
        status
    }

    /// The backend's status at its last probe.
    fn last_backend(&self) -> BackendStatus {
        self.backend_status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn setup_report(&self, backend: BackendStatus) -> SetupReport {
        let settings = self.user_settings();
        let project_level = self
            .manifest()
            .and_then(|manifest| manifest.preferences.autonomy);
        let git_note = self
            .vcs
            .enclosing_repo()
            .map(|top| format!("inside the repository at {}", top.display()));
        SetupReport {
            credentials: self.credentials.status(settings.credentials),
            backend,
            model: settings.model,
            project_state: self.store.exists(),
            git_repo: self.vcs.is_repo(),
            show_version_control: self.shows_version_control(),
            git_note,
            autonomy: project_level.unwrap_or(settings.autonomy),
            autonomy_from_project: project_level.is_some(),
            default_autonomy: settings.autonomy,
            run_without_asking: settings.run_without_asking,
            meta_preference: self.last_meta(),
            panel_storage: settings.panel_storage,
            commit_landed: settings.commit_landed,
            providers: Vec::new(),
            default_provider: settings.default_provider,
            specialists: Vec::new(),
        }
    }

    /// Save `settings`; on failure, say so and refuse the settings command.
    fn save_settings(&self, settings: &UserSettings) -> bool {
        match self.settings.save(settings) {
            Ok(()) => true,
            Err(error) => {
                let message = format!("Could not save your settings: {error}");
                self.refuse_with(NoticeLevel::Error, Subject::Settings, message);
                false
            }
        }
    }

    /// Change the user's settings, save them and refresh setup. Returns
    /// whether they were saved.
    pub(crate) fn change_settings(
        self: &Arc<Self>,
        change: &mut dyn FnMut(&mut UserSettings),
    ) -> bool {
        let mut settings = self.user_settings();
        change(&mut settings);
        let saved = self.save_settings(&settings);
        self.refresh_setup();
        saved
    }

    /// SetModel: a model whose provider trains on what is sent to it is a
    /// one-way door, used only with the user's consent, which the ledger
    /// records.
    pub(crate) fn set_model(self: &Arc<Self>, model: &str, allow_data_sharing: bool) {
        let shares = model.trim().ends_with(CONTRIBUTOR_SUFFIX);
        if shares && !allow_data_sharing {
            return self.refuse(Subject::Settings, CONTRIBUTOR_REFUSED.to_string());
        }
        let saved = self.change_settings(&mut |settings| settings.model = model.to_string());
        if saved && shares {
            self.record_decision(&mut self.state(), data_sharing(model));
        }
    }

    /// SetProjectAutonomy: the project's own level, in its manifest.
    pub(crate) fn set_project_autonomy(self: &Arc<Self>, level: Option<AutonomyLevel>) {
        let mut manifest = match self.store.load_manifest() {
            Ok(Some(manifest)) => manifest,
            Ok(None) => return self.refuse(Subject::Settings, NO_PROJECT_STATE.to_string()),
            Err(error) => {
                let message = format!("Could not read this project's manifest: {error}");
                return self.refuse_with(NoticeLevel::Error, Subject::Settings, message);
            }
        };
        manifest.preferences.autonomy = level;
        if let Err(error) = self.store.save_manifest(&manifest) {
            let message = format!("Could not save this project's autonomy level: {error}");
            self.refuse_with(NoticeLevel::Error, Subject::Settings, message);
        }
        self.refresh_setup();
    }

    /// LoadProjectConfig: the project's manifest, or `None` when it has no
    /// state yet.
    pub(crate) fn load_project_config(&self) {
        match self.store.load_manifest() {
            Ok(manifest) => self.emit(Event::ProjectConfig(manifest)),
            Err(error) => self.warn(format!("Could not read this project's settings: {error}")),
        }
    }

    /// SaveProjectConfig: trim `manifest`, keep it in `project.toml`, show it
    /// as saved, and report the setup again, since its autonomy level may
    /// have changed.
    pub(crate) fn save_project_config(self: &Arc<Self>, manifest: ProjectManifest) {
        let saved = tidy(manifest);
        if saved.name.is_empty() {
            return self.refuse(Subject::Settings, NAME_REQUIRED.to_string());
        }
        if !self.store.exists() {
            return self.refuse(Subject::Settings, SET_UP_FIRST.to_string());
        }
        if let Err(error) = self.store.save_manifest(&saved) {
            tracing::warn!(%error, "could not save the project's settings");
            let message = "Could not save this project's settings. Check that the project folder \
                           can be written to, then try again."
                .to_string();
            return self.refuse_with(NoticeLevel::Error, Subject::Settings, message);
        }
        self.emit(Event::ProjectConfig(Some(saved)));
        self.refresh_setup();
    }

    /// StoreApiKey: store it as PolyWright's own, have the next turn read it
    /// instead of a key kept from before, hand it to Leviath for specialists
    /// when `share` is set, then report the setup once.
    pub(crate) fn store_key(self: &Arc<Self>, key: Secret, share: bool) {
        self.spawn(Box::new(move |service| {
            match service.credentials.store(&key) {
                Err(error) => {
                    let message = format!("Could not store the API key: {error}");
                    service.refuse_with(NoticeLevel::Error, Subject::Settings, message);
                }
                Ok(()) => {
                    service.reasoner.forget_credentials();
                    service.use_own_key();
                    if share {
                        service.share_key(key);
                    }
                }
            }
            service.report_setup();
        }));
    }

    /// The provider commands are accepted but not wired to Leviath yet: say
    /// so, which also clears the pending state the UI showed for them.
    pub(crate) fn provider_not_wired(&self) {
        self.refuse_with(
            NoticeLevel::Info,
            Subject::Settings,
            PROVIDER_NOT_WIRED.to_string(),
        );
    }

    /// Every stored key is PolyWright's own item, so read that item from now
    /// on.
    fn use_own_key(&self) {
        let mut settings = self.user_settings();
        if settings.use_own_key() {
            self.save_settings(&settings);
        }
    }

    /// Give `key` to Leviath for specialists, through the same passthrough a
    /// provider connected from a capability request takes (Leviath's own
    /// settings, whichever store it keeps keys in). An empty provider
    /// preference is filled with Meta in the same step, which the user is
    /// told about; a preference they have is left alone.
    fn share_key(&self, key: Secret) {
        let shared = self
            .runtime
            .block_on(self.backend.share_key(META_PROVIDER.to_string(), key));
        match shared {
            Ok(standing) => {
                if standing == (ProviderPreference::Preferred { made_default: true }) {
                    self.emit(Event::Notice {
                        level: NoticeLevel::Info,
                        text: META_MADE_DEFAULT.to_string(),
                    });
                }
                self.remember_meta(standing);
            }
            Err(error) => {
                let message = format!(
                    "Your key is saved for PolyWright, but Leviath didn't take it, so \
                     specialists can't use it yet: {error}"
                );
                self.refuse_with(NoticeLevel::Warning, Subject::Settings, message);
            }
        }
    }

    /// InitGit: the user confirmed it; report the setup afterwards.
    pub(crate) fn init_git(self: &Arc<Self>) {
        self.spawn(Box::new(|service| {
            if let Err(error) = service.vcs.init() {
                let message = format!("Could not make this folder a git repository: {error}");
                service.refuse_with(NoticeLevel::Error, Subject::Settings, message);
            }
            service.report_setup();
        }));
    }

    /// InitProjectState: the user agreed to `.polywright/`.
    pub(crate) fn init_project_state(self: &Arc<Self>) {
        let manifest = ProjectManifest::named(&self.project.name);
        if let Err(error) = self.init_state(&manifest) {
            let message = format!("Could not create {MARKER_DIR}/: {error}");
            self.refuse_with(NoticeLevel::Error, Subject::Settings, message);
        } else {
            self.load_project_config();
        }
        self.refresh_setup();
    }
}

/// `manifest` with its text fields trimmed: no blank kind, no blank tool
/// entries. The schema version and preferences are kept as they are.
fn tidy(manifest: ProjectManifest) -> ProjectManifest {
    let kind = manifest
        .kind
        .map(|kind| kind.trim().to_string())
        .filter(|kind| !kind.is_empty());
    let tools = manifest
        .tools
        .iter()
        .map(|entry| entry.trim().to_string())
        .filter(|entry| !entry.is_empty())
        .collect();
    ProjectManifest {
        name: manifest.name.trim().to_string(),
        description: manifest.description.trim().to_string(),
        kind,
        tools,
        ..manifest
    }
}

/// The ledger entry for the user's consent to a data-sharing model.
pub(crate) fn data_sharing(model: &str) -> DecisionRecord {
    DecisionRecord {
        id: DecisionId::generate(),
        at: Utc::now(),
        conversation: None,
        task: None,
        summary: format!("Use the data-sharing model {model}"),
        choice: format!("Use {model}, which lets Meta train on what PolyWright sends it"),
        rationale: "The user confirmed that Meta may train on what is sent to this model."
            .to_string(),
        door: Door::OneWay,
        category: DecisionCategory::Spending,
        impact: Impact::High,
        decided_by: DecidedBy::User,
        status: DecisionStatus::Accepted,
        revert: None,
    }
}
