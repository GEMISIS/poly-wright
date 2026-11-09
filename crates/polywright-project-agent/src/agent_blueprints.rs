//! PolyWright's built-in agents, installed into Leviath as blueprints and
//! started by name ([`polywright_core::blueprints`]).
//!
//! When a built-in's task is about to start (always from a user gesture:
//! dispatching it is one), its watcher works out where the installed copy
//! stands, before anything is spawned:
//!
//! - **Missing**: installed with `createBlueprint`, which never replaces
//!   anything, and recorded in the user's settings;
//! - **Current**: Leviath has exactly this build's manifest;
//! - **Outdated**, **Modified** or **Foreign**: bringing it up to date
//!   would replace what is installed, so the task asks the user first, on
//!   its card (and in the terminal chat), and waits: replace it, keep the
//!   installed one (remembered until either side changes), or deny, which
//!   cancels the task.
//!
//! The run then starts by the blueprint's name, pinned to the revision just
//! checked, when the graph PolyWright wants for it is exactly the shipped
//! blueprint's. A dispatch-time change (a review re-ordered for the
//! connected providers, the context tools a task is given, a job's own
//! graph) makes it differ: that run goes inline, as before, and is never
//! a reason to ask. Either way the task records how it ran
//! ([`TaskRecord::runs_as`](polywright_core::task::TaskRecord::runs_as)).
//! Nothing here ever fails a task: Leviath unreadable, an install or update
//! refused, or a start by name refused all fall back to inline, with a
//! notice.

pub(crate) mod settings;

use std::collections::BTreeMap;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use polywright_backend::{
    BackendError, BlueprintRef, InstalledBlueprint, Interaction, InteractionKind, ShippedBlueprint,
    TaskRequest, VERSION,
};
use polywright_core::blueprints::{self, BlueprintState, InstalledAgent, KeptAgent};
use polywright_core::task::{AnswerChoice, DENY, TaskAnswer};
use polywright_core::worker::{Event, NoticeLevel, Subject};
use polywright_core::{TaskId, TaskStatus};
use serde_json::Value;

use crate::service::Service;
use crate::tasks::{NOT_RUNNING, answer_help};

/// How often a task waiting on the user's answer looks whether PolyWright
/// is closing.
pub(crate) const WAIT_POLL: Duration = Duration::from_millis(200);

/// Why a built-in's run went inline, as its task records it.
pub(crate) mod why {
    /// Its graph was changed before its task started, such as the bug
    /// filer's GitHub tools or a model a run showed can't do the work.
    pub(crate) const ADJUSTED: &str = "the agent was adjusted for this task";
    /// It was given PolyWright's context tools for this task.
    pub(crate) const DESK: &str = "given PolyWright's context tools for this task";
    /// It runs a job's own graph.
    pub(crate) const JOB: &str = "runs a job's own graph";
    /// Its models were renamed to their bare names.
    pub(crate) const NAMES: &str = "its models named by their bare names";
    /// A review stage was re-ordered for the connected providers.
    pub(crate) const REVIEWS: &str = "review order adjusted for connected providers";
    /// Leviath's installed blueprints could not be read.
    pub(crate) const UNREAD: &str = "Leviath's installed agents couldn't be read";
    /// Installing it was refused.
    pub(crate) const NOT_INSTALLED: &str = "installing it in Leviath failed";
    /// Replacing it was refused.
    pub(crate) const NOT_UPDATED: &str = "updating it in Leviath failed";
    /// Leviath refused to start the installed copy by name.
    pub(crate) const REFUSED: &str = "Leviath refused to start the installed copy";
}

/// The built-ins this build ships, as blueprints, worked out once.
pub(crate) type Shipped = OnceLock<Vec<Arc<ShippedBlueprint>>>;

/// One lock per blueprint name, held while a task resolves it.
pub(crate) type Locks = Mutex<BTreeMap<String, Arc<Mutex<()>>>>;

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
    /// Keep the installed one.
    Keep,
    /// Cancel the task.
    Cancel,
    /// PolyWright is closing: the task is left as it is.
    Closing,
}

/// A task's question about an installed copy, while it waits.
#[derive(Debug, Clone)]
pub(crate) struct Asking {
    /// The question's id ([`blueprints::question_id`]).
    pub(crate) id: String,
    /// The answers it offers, replacing first.
    pub(crate) choices: Vec<AnswerChoice>,
    /// Where the answer goes. Dropping it cancels the task.
    pub(crate) reply: Sender<Choice>,
}

/// What resolving a built-in's blueprint came to.
#[derive(Debug)]
pub(crate) enum Resolved {
    /// Start this request.
    Go(Box<TaskRequest>),
    /// The user cancelled the task.
    Cancelled,
    /// PolyWright is closing.
    Closing,
}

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

    /// Work out what `task`'s run starts from, before it starts: install,
    /// ask about or keep its built-in's blueprint, and name it on `request`
    /// when the run's graph is exactly the blueprint's.
    pub(crate) fn resolve_blueprint(&self, task: &TaskId, mut request: TaskRequest) -> Resolved {
        let planned = {
            let mut state = self.state();
            let live = state.tasks.get_mut(task);
            live.and_then(|live| live.blueprint.take())
        };
        let Some(Planned { shipped, inline }) = planned else {
            return Resolved::Go(Box::new(request));
        };
        // One task at a time per blueprint: tasks of one agent started
        // together install it once, and ask about it once.
        let lock = {
            let mut locks = self
                .blueprint_locks
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            Arc::clone(locks.entry(shipped.name.clone()).or_default())
        };
        let _resolving = lock.lock().unwrap_or_else(PoisonError::into_inner);
        let installed = match self.runtime.block_on(self.backend.blueprints()) {
            Ok(listed) => listed.into_iter().find(|b| b.name == shipped.name),
            Err(error) => {
                self.warn(unread_notice(&shipped.agent, &error));
                self.runs_as(task, blueprints::inline_words(why::UNREAD));
                return Resolved::Go(Box::new(request));
            }
        };
        let settings = self.user_settings();
        let recorded = settings.installed_agents.get(&shipped.name);
        let installed_digest = installed.as_ref().map(|b| b.digest.as_str());
        let recorded_digest = recorded.map(|r| r.digest.as_str());
        let state = BlueprintState::classify(installed_digest, &shipped.digest, recorded_digest);
        let ready = match (state, installed) {
            // Nothing installed is always classified missing.
            (BlueprintState::Missing, _) | (_, None) => self.install_shipped(&shipped),
            (BlueprintState::Current, _) => {
                if recorded_digest != Some(shipped.digest.as_str()) {
                    self.record_installed(&shipped, &shipped.digest);
                }
                Ok(shipped.digest.clone())
            }
            (_, Some(installed)) => match inline {
                // Only a run by name is worth asking for.
                Some(why) => Err(why),
                None if settings.keeps_agent(&shipped.name, &installed.digest, &shipped.digest) => {
                    Ok(installed.digest)
                }
                None => match self.ask_blueprint(task, &shipped, state, &installed, recorded) {
                    Choice::Replace => self.replace_shipped(&shipped, &installed.digest),
                    Choice::Keep => {
                        self.keep_installed(&shipped, &installed.digest);
                        Ok(installed.digest)
                    }
                    Choice::Cancel => return self.cancelled(task, &shipped),
                    Choice::Closing => return Resolved::Closing,
                },
            },
        };
        match (ready, inline) {
            (Ok(digest), None) => {
                self.runs_as(task, blueprints::by_name_words(&shipped.name, &digest));
                request.blueprint = Some(BlueprintRef {
                    name: shipped.name.clone(),
                    digest,
                });
            }
            (Ok(_), Some(why)) | (Err(why), _) => {
                self.runs_as(task, blueprints::inline_words(why));
            }
        }
        Resolved::Go(Box::new(request))
    }

    /// The start of `request` by name was refused: say so, and start it
    /// inline instead. `None` for a request that was inline already.
    pub(crate) fn inline_instead(
        &self,
        task: &TaskId,
        request: &TaskRequest,
        error: &BackendError,
    ) -> Option<TaskRequest> {
        let named = request.blueprint.as_ref()?;
        if !matches!(error, BackendError::Rejected(_)) {
            return None;
        }
        self.warn(format!(
            "Leviath wouldn't start the installed agent {} ({error}), so PolyWright sent this \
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
    fn runs_as(&self, task: &TaskId, words: String) {
        self.update_task(task, &mut |live| {
            live.record.runs_as = Some(words.clone());
            None
        });
    }

    /// Install `shipped`, recording it: the digest to run, or why it runs
    /// inline, said in a notice.
    fn install_shipped(&self, shipped: &ShippedBlueprint) -> Result<String, &'static str> {
        let made = self.runtime.block_on(
            self.backend
                .install_blueprint(shipped.name.clone(), shipped.manifest.clone()),
        );
        self.wrote(shipped, made, why::NOT_INSTALLED, "install")
    }

    /// Replace the installed revision `digest` of `shipped` with this
    /// build's, as [`Service::install_shipped`] installs it.
    fn replace_shipped(
        &self,
        shipped: &ShippedBlueprint,
        digest: &str,
    ) -> Result<String, &'static str> {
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
    ) -> Result<String, &'static str> {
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
        let mut settings = self.user_settings();
        settings.kept_agents.remove(&shipped.name);
        settings.installed_agents.insert(
            shipped.name.clone(),
            InstalledAgent {
                digest: digest.to_string(),
                version: VERSION.to_string(),
                stages: shipped.stages.clone(),
            },
        );
        self.save_settings(&settings);
    }

    /// Remember that the user keeps the installed revision `digest` rather
    /// than `shipped`.
    fn keep_installed(&self, shipped: &ShippedBlueprint, digest: &str) {
        let mut settings = self.user_settings();
        settings.kept_agents.insert(
            shipped.name.clone(),
            KeptAgent {
                installed: digest.to_string(),
                shipped: shipped.digest.clone(),
            },
        );
        self.save_settings(&settings);
    }

    /// Ask the user, on `task`'s card, whether to replace the copy of
    /// `shipped` that is `installed`, in `state`, and wait for the answer.
    fn ask_blueprint(
        &self,
        task: &TaskId,
        shipped: &ShippedBlueprint,
        state: BlueprintState,
        installed: &InstalledBlueprint,
        recorded: Option<&InstalledAgent>,
    ) -> Choice {
        let changes = changes(state, installed, recorded, shipped);
        let question = blueprints::question(&shipped.agent, state, &changes);
        let choices = blueprints::choices(state);
        let asked = Interaction {
            id: blueprints::question_id(&shipped.name),
            kind: InteractionKind::Choice,
            prompt: question.clone(),
            options: choices.iter().map(|choice| choice.label.clone()).collect(),
            tool: None,
            answer_options: Vec::new(),
        };
        let (reply, answers) = mpsc::channel();
        let first = question.lines().next().unwrap_or_default().to_string();
        self.emit(Event::TaskNeedsInput {
            task: task.clone(),
            interaction: asked.id.clone(),
            prompt: format!("{question}{}", answer_help(&asked)),
            // Replacing what is installed is a one-way door.
            door: polywright_core::decision::Door::OneWay,
            options: choices.clone(),
        });
        self.update_task(task, &mut |live| {
            live.asking = Some(Asking {
                id: asked.id.clone(),
                choices: choices.clone(),
                reply: reply.clone(),
            });
            live.record.status = TaskStatus::NeedsAttention {
                reason: first.clone(),
            };
            Some(format!("Waiting for you: {first}"))
        });
        drop(reply);
        loop {
            match answers.recv_timeout(WAIT_POLL) {
                Ok(choice) => return choice,
                Err(RecvTimeoutError::Timeout) if self.is_closing() => return Choice::Closing,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Choice::Cancel,
            }
        }
    }

    /// Whether PolyWright is closing.
    fn is_closing(&self) -> bool {
        self.closing.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// `task` was cancelled rather than answered: say why.
    fn cancelled(&self, task: &TaskId, shipped: &ShippedBlueprint) -> Resolved {
        let title = self
            .state()
            .tasks
            .get(task)
            .map(|live| live.record.title.clone())
            .unwrap_or_default();
        self.emit(Event::Notice {
            level: NoticeLevel::Info,
            text: format!(
                "“{title}” didn't start: it was cancelled before you chose what to do with the \
                 {} agent in Leviath.",
                shipped.agent
            ),
        });
        Resolved::Cancelled
    }

    /// AnswerTask, for a task's question about an installed copy: pass the
    /// user's choice to the task waiting on it. An answer it does not offer
    /// is refused, and the question waits on.
    pub(crate) fn answer_blueprint(&self, task: &TaskId, interaction: &str, answer: TaskAnswer) {
        let asking = {
            let mut state = self.state();
            let live = state.tasks.get_mut(task);
            let asking = live.and_then(|live| live.asking.take());
            asking.filter(|asking| asking.id == interaction)
        };
        let Some(asking) = asking else {
            let subject = Subject::Task(task.clone());
            return self.refuse_with(NoticeLevel::Warning, subject, NOT_RUNNING.to_string());
        };
        let Some(choice) = choice(&asking.choices, answer) else {
            let message = "That answer isn’t one this question offers; it may have changed. \
                           Try again."
                .to_string();
            if let Some(live) = self.state().tasks.get_mut(task) {
                live.asking = Some(asking);
            }
            return self.refuse_with(NoticeLevel::Warning, Subject::Task(task.clone()), message);
        };
        self.update_task(task, &mut |live| {
            live.record.status = TaskStatus::Starting;
            None
        });
        // The task waits on the other end; one that ended meanwhile has
        // dropped it.
        let _ = asking.reply.send(choice);
    }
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
    let stages = recorded.map_or(&[][..], |recorded| recorded.stages.as_slice());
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
/// label, or by the first word of its label (`/approve keep`); Allow
/// without one replaces, and Deny cancels.
fn choice(choices: &[AnswerChoice], answer: TaskAnswer) -> Option<Choice> {
    let by_word = |word: &str| {
        let word = word.trim().to_lowercase();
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
                _ => Choice::Keep,
            })
    };
    match answer {
        TaskAnswer::Deny { .. } => Some(Choice::Cancel),
        TaskAnswer::Option { id, .. } if id.starts_with(DENY) => Some(Choice::Cancel),
        TaskAnswer::Option { id, .. } => by_word(&id),
        TaskAnswer::Choose { option } => by_word(&option),
        TaskAnswer::Allow { note: Some(note) } if !note.trim().is_empty() => by_word(&note),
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
