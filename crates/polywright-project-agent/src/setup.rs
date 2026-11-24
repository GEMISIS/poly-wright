//! Setup and settings: the setup report, the user's settings and API key,
//! git, project state, and the project's own autonomy level.
//!
//! Only LoadSetup and CheckSetup probe the backend, which can mean starting
//! Leviath's sidecar, and read what Leviath says about providers: every
//! provider it knows, its provider preference, and each browser sign-in's
//! state. CheckSetup is the user's own Check again: it also gives Leviath,
//! once it can serve, every key only PolyWright's own item keeps. Every
//! other refresh reports the status from the last probe, so a settings
//! change answers with exactly one report. A provider change that reaches
//! Leviath (see [`crate::provider_setup`]) reads Leviath's side again
//! before it reports.

use std::sync::Arc;

use polywright_core::clock::Timestamp;
use polywright_core::decision::{
    AutonomyLevel, DecidedBy, DecisionCategory, DecisionRecord, DecisionStatus, Door, Impact,
};
use polywright_core::manifest::ProjectManifest;
use polywright_core::provider_view::{self, LeviathView};
use polywright_core::settings::UserSettings;
use polywright_core::setup::{BackendStatus, SetupReport};
use polywright_core::worker::{Event, NoticeLevel, Subject};
use polywright_core::{DecisionId, MARKER_DIR};

use crate::service::Service;

/// How a model id ends when its provider trains on what is sent to it.
pub(crate) const CONTRIBUTOR_SUFFIX: &str = "-contributor";

/// Why a data-sharing model is refused without the user's consent.
pub(crate) const CONTRIBUTOR_REFUSED: &str =
    "That model lets its provider train on what you send. Confirm data sharing to use it.";

/// Why a project's name cannot be blank.
pub(crate) const NAME_REQUIRED: &str = "Give the project a name before saving.";

/// Why project settings cannot be saved before the project has state.
pub(crate) const SET_UP_FIRST: &str = "Set this project up first, then its settings can be saved.";

/// Why a project's own autonomy level cannot be set before it has state.
pub(crate) const NO_PROJECT_STATE: &str = "This project's own autonomy level is kept in \
    .polywright/project.toml. Choose \"Keep state here\" first, or change your default instead.";

impl Service {
    /// LoadSetup: report at once with what is cheap to check, the backend as
    /// not checked yet, then probe the backend, read what Leviath says about
    /// providers, and report again, then say whether it has a GitHub MCP
    /// server. With `gesture` (CheckSetup, the user's own Check again), a
    /// Leviath that can serve is first given every key only PolyWright's own
    /// item keeps, and probed again when it took one. The gesture also drops
    /// what the credential store answered before: a read it refused is
    /// kept, and this is how the user has it asked again.
    pub(crate) fn load_setup(self: &Arc<Self>, gesture: bool) {
        self.spawn(Box::new(move |service| {
            if gesture {
                service.credentials.refresh();
            }
            service.emit(Event::Setup(service.setup_report(BackendStatus::Unknown)));
            service.probe_backend();
            if gesture && service.offer_own_keys() {
                service.reasoner.forget_credentials();
                service.probe_backend();
            }
            // What the probe said, or what an offer refused for showed.
            let backend = service.last_backend();
            service.read_leviath(&backend);
            // What Leviath has installed, read now, so the first turn has
            // it: a read is no change.
            service.first_leviath_read();
            service.emit(Event::Setup(service.setup_report(backend.clone())));
            service.report_integrations(&backend);
        }));
    }

    /// What Leviath says about providers, read with the backend's
    /// `read_providers` (Leviath's `config` query and its sign-in states,
    /// which need no admin rights) once `backend` can serve, and
    /// remembered. A Leviath short of a provider is read too, on a server
    /// that needs no doctor, so its standings show.
    pub(crate) fn read_leviath(&self, backend: &BackendStatus) {
        let view = match backend.serves() {
            true => self.leviath_view(),
            false => LeviathView::default(),
        };
        *self
            .leviath
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = view;
    }

    /// Ask the backend what it knows about providers, in one read. One
    /// that cannot be made leaves every standing unknown.
    ///
    /// A read cut short because PolyWright is closing is not a problem
    /// with Leviath: the service is marked closing ([`Service::close`])
    /// before its runtime shuts down, and the runtime shutting down under
    /// the read fails it with whatever step it had reached (in the live
    /// check of issue #246, spawning `lev --version`, reported as
    /// "PolyWright could not run lev"). So it is only noted then.
    pub(crate) fn leviath_view(&self) -> LeviathView {
        match self.runtime.block_on(self.backend.read_providers()) {
            Ok(((known, order), states)) => LeviathView {
                states,
                ..LeviathView::of(known, order)
            },
            Err(error) if self.closing.load(std::sync::atomic::Ordering::SeqCst) => {
                tracing::debug!(%error, "Leviath's providers were not read: PolyWright is closing");
                LeviathView::default()
            }
            Err(error) => {
                tracing::warn!(%error, "Leviath's providers could not be read");
                LeviathView::default()
            }
        }
    }

    /// What Leviath said about providers when it was last read.
    fn last_leviath(&self) -> LeviathView {
        self.leviath
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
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
    pub(crate) fn last_backend(&self) -> BackendStatus {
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
        let found = |provider: &str| self.credentials.provider_status(provider);
        let view = self.last_leviath();
        let providers = provider_view::reports(&found, &settings.default_provider, &view);
        SetupReport {
            backend: provider_view::leviath_status(backend, &providers),
            model_override: settings.model_override().map(str::to_string),
            project_state: self.store.exists(),
            git_repo: self.vcs.is_repo(),
            show_version_control: self.shows_version_control(),
            git_note,
            autonomy: project_level.unwrap_or(settings.autonomy),
            autonomy_from_project: project_level.is_some(),
            default_autonomy: settings.autonomy,
            run_without_asking: settings.run_without_asking,
            panel_storage: settings.panel_storage,
            commit_landed: settings.commit_landed,
            connected: providers.connected.is_some(),
            providers: providers.providers,
            default_provider: settings.default_provider,
            specialists: providers.specialists,
        }
    }

    /// Save `settings`; on failure, say so and refuse the settings command.
    pub(crate) fn save_settings(&self, settings: &UserSettings) -> bool {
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
        let saved = {
            let _held = self
                .settings_lock
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut settings = self.user_settings();
            change(&mut settings);
            self.save_settings(&settings)
        };
        self.refresh_setup();
        saved
    }

    /// Record `what` PolyWright did in the user's settings, as `change`
    /// says, under the lock every settings change takes, so two records
    /// at once, or a record and the user's own change, never lose one
    /// another. Settings that can't be read are never written over: the
    /// record is skipped, and the user told.
    pub(crate) fn record_in_settings(&self, what: &str, change: &mut dyn FnMut(&mut UserSettings)) {
        self.record_if(what, &mut |settings| {
            change(settings);
            true
        });
    }

    /// [`Service::record_in_settings`], written only when `change` says it
    /// changed something. Whether it did, and was saved.
    pub(crate) fn record_if(
        &self,
        what: &str,
        change: &mut dyn FnMut(&mut UserSettings) -> bool,
    ) -> bool {
        let _held = self
            .settings_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let saved = self.settings.load().and_then(|mut settings| {
            let changed = change(&mut settings);
            match changed {
                true => self.settings.save(&settings).map(|()| true),
                false => Ok(false),
            }
        });
        saved.unwrap_or_else(|error| {
            self.warn(format!(
                "PolyWright couldn't record {what} in your settings: {error}"
            ));
            false
        })
    }

    /// SetModel: a model whose provider trains on what is sent to it is a
    /// one-way door, used only with the user's consent, which the ledger
    /// records.
    pub(crate) fn set_model(self: &Arc<Self>, model: &str, allow_data_sharing: bool) {
        let shares = model.trim().ends_with(CONTRIBUTOR_SUFFIX);
        if shares && !allow_data_sharing {
            return self.refuse(Subject::Settings, CONTRIBUTOR_REFUSED.to_string());
        }
        // An empty model clears the override: PolyWright picks again.
        let chosen = model.trim();
        let saved = self.change_settings(&mut |settings| settings.model = chosen.to_string());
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
        at: Timestamp::now(),
        conversation: None,
        task: None,
        summary: format!("Use the data-sharing model {model}"),
        choice: format!("Use {model}, which lets its provider train on what PolyWright sends it"),
        rationale: "The user confirmed that the model's provider may train on what is sent to it."
            .to_string(),
        door: Door::OneWay,
        category: DecisionCategory::Spending,
        impact: Impact::High,
        decided_by: DecidedBy::User,
        status: DecisionStatus::Accepted,
        revert: None,
    }
}
