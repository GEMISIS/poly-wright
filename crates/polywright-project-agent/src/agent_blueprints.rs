//! PolyWright's built-in agents, installed into Leviath as blueprints and
//! started by name ([`polywright_core::blueprints`]).
//!
//! When a built-in's task is about to start (always from a user gesture:
//! dispatching it is one), its watcher works out where the installed copy
//! stands, before anything is spawned ([`session`]):
//!
//! - **Missing**: installed with `createBlueprint`, which never replaces
//!   anything, and recorded in the user's settings;
//! - **Current**: Leviath has this build's manifest, or the copy PolyWright
//!   installed with this build's graph under an older version;
//! - **Outdated**, **Modified** or **Foreign**: bringing it up to date
//!   would replace what is installed, so the task asks the user first, on
//!   its card (and in the terminal chat): replace it (or, for an outdated
//!   one, update every out-of-date agent at once), keep the installed one
//!   (remembered until either side changes), or deny, which cancels the
//!   task.
//!
//! The run then starts by the blueprint's name, pinned to the revision just
//! checked, when the graph PolyWright wants for it is exactly the shipped
//! blueprint's. A dispatch-time change (a review re-ordered for the
//! connected providers, the context tools server bound to one task, a job's
//! own graph) makes it differ: that run goes inline, as before, and is
//! never a reason to ask. Either way the task records how it ran
//! ([`TaskRecord::runs_as`](polywright_core::task::TaskRecord::runs_as)).
//! Nothing here fails a task on its own: Leviath unreadable, an install or
//! update refused, or an installed copy Leviath will not start all fall
//! back to inline, with a notice.

pub(crate) mod session;
pub(crate) mod settings;

use std::sync::{Arc, OnceLock};

use polywright_backend::{
    BackendError, BlueprintRef, InstalledBlueprint, ShippedBlueprint, TaskRequest, VERSION,
};
use polywright_core::TaskId;
use polywright_core::blueprints::{
    self, BlueprintState, Digests, InstalledAgent, KeptAgent, StageSummary,
};
use polywright_core::saved_agents;
use polywright_core::settings::UserSettings;
use polywright_core::task::{AnswerChoice, DENY, TaskAnswer};
use serde_json::Value;

use crate::service::Service;

/// Why a built-in's run went inline, as its task records it.
pub(crate) mod why {
    /// Its graph was changed before its task started, such as the bug
    /// filer's GitHub tools or a model a run showed can't do the work.
    pub(crate) const ADJUSTED: &str = "the agent was adjusted for this task";
    /// It was given a context tools server bound to this one task: an MCP
    /// server, declared on the graph, whose command line names the task's
    /// run and the project, which no launch setting can supply.
    pub(crate) const DESK: &str = "given a context tools server bound to this task";
    /// It runs a job's own graph.
    pub(crate) const JOB: &str = "runs a job's own graph";
    /// Its piece's length goes as a model parameter, which only a graph
    /// sent with the run can carry ([`crate::run::params`]).
    pub(crate) const PARAMS: &str = "its piece's length is sent as a model parameter";
    /// A review stage was re-ordered for the connected providers.
    pub(crate) const REVIEWS: &str = "review order adjusted for connected providers";
    /// Leviath's installed blueprints could not be read.
    pub(crate) const UNREAD: &str = "Leviath's installed agents couldn't be read";
    /// Installing it was refused.
    pub(crate) const NOT_INSTALLED: &str = "installing it in Leviath failed";
    /// Replacing it was refused.
    pub(crate) const NOT_UPDATED: &str = "updating it in Leviath failed";
    /// Leviath could not use the installed copy it was asked to start.
    pub(crate) const REFUSED: &str = "Leviath couldn't use the installed copy";
}

/// The built-ins this build ships, as blueprints, worked out once.
pub(crate) type Shipped = OnceLock<Vec<Arc<ShippedBlueprint>>>;

/// What a built-in task's run starts from, worked out as its task starts.
#[derive(Debug, Clone)]
pub(crate) struct Planned {
    /// The blueprint it ships as.
    pub(crate) shipped: Arc<ShippedBlueprint>,
    /// Why this run's graph differs from it, so it goes inline; `None`
    /// when it is exactly the blueprint's and starts by name.
    pub(crate) inline: Option<&'static str>,
}

/// The user's answer to a task's question about an installed copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Choice {
    /// Replace it with this build's.
    Replace,
    /// Update every out-of-date agent, this one with them.
    All,
    /// Keep the installed one.
    Keep,
    /// Cancel the task.
    Cancel,
}

/// What a run starts from once its agent's copy is settled: the installed
/// revision to start by name, or why it goes inline.
pub(crate) type Ready = Result<String, &'static str>;

/// Whether dispatch-time steps changed a built-in's graph from the one it
/// ships, and the first step that did.
pub(crate) struct Tracker {
    shipped: Option<Arc<ShippedBlueprint>>,
    why: Option<&'static str>,
}

impl Tracker {
    /// Note that `graph` is as the step `why` left it.
    pub(crate) fn note(&mut self, graph: &Value, why: &'static str) {
        let changed = self.shipped.as_ref().is_some_and(|s| s.graph != *graph);
        if self.why.is_none() && changed {
            self.why = Some(why);
        }
    }

    /// What the run starts from, once every step is done.
    pub(crate) fn planned(self) -> Option<Planned> {
        let inline = self.why;
        self.shipped.map(|shipped| Planned { shipped, inline })
    }
}

impl Service {
    /// The built-ins this build ships, as blueprints.
    pub(crate) fn shipped_blueprints(&self) -> &[Arc<ShippedBlueprint>] {
        self.shipped
            .get_or_init(|| {
                let shipped = self.catalog.blueprints(VERSION);
                shipped.into_iter().map(Arc::new).collect()
            })
            .as_slice()
    }

    /// A tracker for the task of `specialist` starting with `graph`: one
    /// that follows nothing for a backend that keeps no blueprints, a
    /// project agent, or a specialist that ships none.
    pub(crate) fn track_blueprint(&self, specialist: &str, graph: &Value) -> Tracker {
        let built_in =
            self.backend.keeps_blueprints() && self.project_specialist(specialist).is_none();
        let mut shipped = match built_in {
            true => self.shipped_blueprints().iter(),
            false => [].iter(),
        };
        let shipped = shipped.find(|shipped| shipped.specialist == specialist);
        let mut tracker = Tracker {
            shipped: shipped.cloned(),
            why: None,
        };
        tracker.note(graph, why::ADJUSTED);
        tracker
    }

    /// The start of `request` by name failed because Leviath could not use
    /// the installed copy it named: say so, and start it inline instead.
    /// `None` for a request that was inline already, or any other failure,
    /// which fails the task as an inline start's would.
    pub(crate) fn inline_instead(
        &self,
        task: &TaskId,
        request: &TaskRequest,
        error: &BackendError,
    ) -> Option<TaskRequest> {
        let named = request.blueprint.as_ref()?;
        // Only a built-in has its own copy: an installed agent's start
        // fails as it is.
        if !matches!(error, BackendError::Blueprint(_)) || !saved_agents::is_built_in(&named.name) {
            return None;
        }
        self.warn(format!(
            "Leviath couldn't use the installed agent {} ({error}), so PolyWright sent this \
             task's own copy instead.",
            named.name
        ));
        self.runs_as(task, blueprints::inline_words(why::REFUSED));
        Some(TaskRequest {
            blueprint: None,
            ..request.clone()
        })
    }

    /// Record on `task` how its agent runs.
    pub(crate) fn runs_as(&self, task: &TaskId, words: String) {
        self.update_task(task, &mut |live| {
            live.record.runs_as = Some(words.clone());
            None
        });
    }

    /// Name `ready` on `request`, the task `task`'s, whose plan is
    /// `planned`, and record how it runs.
    fn settle_request(
        &self,
        task: &TaskId,
        planned: &Planned,
        ready: &Ready,
        request: &mut TaskRequest,
    ) {
        match (ready.as_ref().map_err(|why| *why), planned.inline) {
            (Ok(digest), None) => {
                let name = &planned.shipped.name;
                self.runs_as(task, blueprints::by_name_words(name, digest));
                request.blueprint = Some(BlueprintRef {
                    name: name.clone(),
                    digest: digest.clone(),
                });
            }
            (Ok(_), Some(why)) | (Err(why), _) => {
                self.runs_as(task, blueprints::inline_words(why));
            }
        }
    }

    /// Install `shipped`, recording it: the digest to run, or why it runs
    /// inline, said in a notice.
    pub(crate) fn install_shipped(&self, shipped: &ShippedBlueprint) -> Ready {
        let made = self.runtime.block_on(
            self.backend
                .install_blueprint(shipped.name.clone(), shipped.manifest.clone()),
        );
        self.wrote(shipped, made, why::NOT_INSTALLED, "install")
    }

    /// Replace the installed revision `digest` of `shipped` with this
    /// build's, as [`Service::install_shipped`] installs it.
    pub(crate) fn replace_shipped(&self, shipped: &ShippedBlueprint, digest: &str) -> Ready {
        let made = self.runtime.block_on(self.backend.update_blueprint(
            shipped.name.clone(),
            digest.to_string(),
            shipped.manifest.clone(),
        ));
        self.wrote(shipped, made, why::NOT_UPDATED, "update")
    }

    /// Record a write of `shipped` that `made`, or say it failed: the
    /// digest to run, or `why` it runs inline.
    fn wrote(
        &self,
        shipped: &ShippedBlueprint,
        made: Result<InstalledBlueprint, BackendError>,
        why: &'static str,
        verb: &str,
    ) -> Ready {
        match made {
            Ok(installed) => {
                self.record_installed(shipped, &installed.digest);
                Ok(installed.digest)
            }
            Err(error) => {
                self.warn(format!(
                    "PolyWright couldn't {verb} the {} agent in Leviath ({error}); its tasks send \
                     their own copy of it until it can.",
                    shipped.agent
                ));
                Err(why)
            }
        }
    }

    /// Record that PolyWright installed `shipped` as the revision
    /// `digest`, which any earlier choice to keep another one no longer
    /// concerns.
    pub(crate) fn record_installed(&self, shipped: &ShippedBlueprint, digest: &str) {
        self.forget_leviath();
        let what = format!("that it installed the {} agent", shipped.agent);
        self.record_in_settings(&what, &mut |settings| {
            settings.kept_agents.remove(&shipped.name);
            settings.installed_agents.insert(
                shipped.name.clone(),
                InstalledAgent {
                    digest: digest.to_string(),
                    graph: shipped.graph_digest.clone(),
                    version: VERSION.to_string(),
                    stages: shipped.stages.clone(),
                },
            );
        });
    }

    /// Remember that the user keeps the installed revision `digest` rather
    /// than `shipped`.
    fn keep_installed(&self, shipped: &ShippedBlueprint, digest: &str) {
        let what = format!("that you keep your {} agent", shipped.agent);
        self.record_in_settings(&what, &mut |settings| {
            settings.kept_agents.insert(
                shipped.name.clone(),
                KeptAgent {
                    installed: digest.to_string(),
                    shipped: shipped.graph_digest.clone(),
                },
            );
        });
    }
}

/// Where `installed` stands against `shipped`, with what `settings`
/// recorded of it.
pub(crate) fn state_of(
    shipped: &ShippedBlueprint,
    installed: Option<&InstalledBlueprint>,
    settings: &UserSettings,
) -> BlueprintState {
    let recorded = settings.installed_agents.get(&shipped.name);
    BlueprintState::classify(
        installed.map(|b| b.digest.as_str()),
        Digests {
            manifest: &shipped.digest,
            graph: &shipped.graph_digest,
        },
        recorded.map(|r| Digests {
            manifest: &r.digest,
            graph: &r.graph,
        }),
    )
}

/// What a newer `shipped` changes from the `installed` copy PolyWright
/// `recorded` installing, for an outdated one: its version, then each
/// stage's changes. Nothing for a copy changed outside PolyWright.
fn changes(
    state: BlueprintState,
    installed: &InstalledBlueprint,
    recorded: Option<&InstalledAgent>,
    shipped: &ShippedBlueprint,
) -> Vec<String> {
    if state != BlueprintState::Outdated {
        return Vec::new();
    }
    // Leviath's word for the installed version, or PolyWright's own record.
    let version = match (installed.version.as_str(), recorded) {
        ("", Some(recorded)) => recorded.version.as_str(),
        (version, _) => version,
    };
    let mut lines = vec![format!("Version {version} → {VERSION}.")];
    // Stages are compared only with what PolyWright recorded installing.
    let stages: &[StageSummary] = recorded.map_or(&[], |recorded| &recorded.stages);
    if stages.is_empty() {
        return lines;
    }
    let changed = blueprints::stage_changes(stages, &shipped.stages);
    match changed.is_empty() {
        true => lines.push("No stage’s models, effort or prompts changed.".to_string()),
        false => lines.extend(changed),
    }
    lines
}

/// The user's `answer` among `choices`, replacing first: by its word, by its
/// label, or by the first word of its label (`/approve keep`). Allow
/// without a note takes the default, the first; with one, it takes the
/// option the note starts with (`keep, I edited it`). A note that names none
/// is no answer, never a replacement. Deny cancels.
fn choice(choices: &[AnswerChoice], answer: TaskAnswer) -> Option<Choice> {
    let by_word = |word: &str| {
        let word = word.trim().to_lowercase();
        let word = word.trim_end_matches([',', '.', ':', ';', '!']).to_string();
        choices
            .iter()
            .find(|choice| {
                let label = choice.label.to_lowercase();
                choice.id == word
                    || label == word
                    || label.split_whitespace().next() == Some(word.as_str())
            })
            .map(|choice| match choice.id.as_str() {
                blueprints::REPLACE_ID => Choice::Replace,
                blueprints::ALL_ID => Choice::All,
                _ => Choice::Keep,
            })
    };
    match answer {
        TaskAnswer::Deny { .. } => Some(Choice::Cancel),
        TaskAnswer::Option { id, .. } if id.starts_with(DENY) => Some(Choice::Cancel),
        TaskAnswer::Option { id, .. } => by_word(&id),
        TaskAnswer::Choose { option } => by_word(&option),
        TaskAnswer::Allow { note: Some(note) } if !note.trim().is_empty() => {
            let first = note.split_whitespace().next().unwrap_or_default();
            by_word(&note).or_else(|| by_word(first))
        }
        TaskAnswer::Allow { .. } => Some(Choice::Replace),
    }
}

/// What the user is told when Leviath's blueprints could not be read for
/// `agent`'s task.
fn unread_notice(agent: &str, error: &BackendError) -> String {
    format!(
        "PolyWright couldn't read the agents installed in Leviath ({error}), so the {agent} \
         task sends its own copy of the agent instead."
    )
}

#[cfg(test)]
mod tests;
