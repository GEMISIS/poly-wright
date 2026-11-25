//! One agent's installed copy, worked out once for every task of that agent
//! that starts meanwhile.
//!
//! The first task of an agent to start owns its [`Session`]: it reads the
//! copy Leviath has, installs it when it is missing, and asks the user when
//! bringing it up to date would replace something. Every other task of the
//! same agent that starts before that is settled waits behind it, parked:
//! its request is kept on its live task, it says why it waits, and it holds
//! no thread. Whatever the owner settles (by itself, or by the user's
//! answer) applies to all of them at once, so nobody is asked twice about
//! the same copy. The owner leaving (stopped, or the user denying its
//! question) hands the same open question to the next task waiting; a
//! waiter leaving just leaves. Every step looks whether its task was
//! stopped meanwhile, and a stopped task never starts.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use polywright_backend::{
    InstalledBlueprint, Interaction, InteractionKind, ShippedBlueprint, TaskRequest,
};
use polywright_core::blueprints::{self, BlueprintState, InstalledAgent, Upkeep};
use polywright_core::decision::Door;
use polywright_core::task::{AnswerChoice, TaskAnswer};
use polywright_core::worker::{Event, NoticeLevel, Subject};
use polywright_core::{TaskId, TaskStatus};

use super::{Choice, Planned, Ready, changes, choice, state_of, unread_notice, why};
use crate::service::Service;
use crate::tasks::{Begin, NOT_RUNNING, answer_help};

/// Every agent being worked out now, by blueprint name.
pub(crate) type Sessions = Mutex<BTreeMap<String, Session>>;

/// One agent's copy, while a task works it out or asks about it.
#[derive(Debug, Clone)]
pub(crate) struct Session {
    /// The task working it out, or asking about it.
    pub(crate) owner: TaskId,
    /// The question, once it is asked, until it is answered.
    pub(crate) asked: Option<Question>,
    /// Tasks of the same agent waiting behind it, oldest first.
    pub(crate) waiters: Vec<TaskId>,
}

/// A question about an installed copy, as its tasks ask it.
#[derive(Debug, Clone)]
pub(crate) struct Question {
    /// Its id ([`blueprints::question_id`]).
    pub(crate) id: String,
    /// The question, with how to answer it.
    pub(crate) prompt: String,
    /// Its first line, which the asking task's status says.
    pub(crate) reason: String,
    /// The answers it offers, replacing first.
    pub(crate) choices: Vec<AnswerChoice>,
    /// The agent it is about.
    pub(crate) shipped: Arc<ShippedBlueprint>,
    /// The installed revision it would replace.
    pub(crate) installed: String,
    /// The other out-of-date agents an answer to update them all updates,
    /// each with its installed revision.
    pub(crate) others: Vec<(Arc<ShippedBlueprint>, String)>,
}

/// What resolving a built-in's blueprint came to.
#[derive(Debug)]
pub(crate) enum Resolved {
    /// Start this request.
    Go(Box<TaskRequest>),
    /// The task was stopped, or the user cancelled it.
    Cancelled,
    /// It waits, parked, for its agent's copy to be settled.
    Waiting,
}

/// How a task took its part in its agent's session.
enum Joined {
    /// It owns it, and works it out with this request.
    Owner(Box<TaskRequest>),
    /// It waits behind another.
    Waiting,
    /// It was stopped before it could wait.
    Stopped,
}

/// What working an agent's copy out came to.
enum Settled {
    /// Every task of it starts from this.
    Ready(Ready),
    /// The user decides first.
    Ask(Box<Question>),
    /// Its task was stopped.
    Stopped,
}

impl Service {
    /// The sessions, locked: always before the state, never inside it.
    fn sessions(&self) -> MutexGuard<'_, BTreeMap<String, Session>> {
        self.blueprint_sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Work out what `task`'s run starts from, before it starts: install,
    /// ask about or keep its built-in's blueprint, and name it on `request`
    /// when the run's graph is exactly the blueprint's.
    pub(crate) fn resolve_blueprint(
        self: &Arc<Self>,
        task: &TaskId,
        mut request: TaskRequest,
    ) -> Resolved {
        let planned = self
            .state()
            .tasks
            .get(task)
            .and_then(|l| l.blueprint.clone());
        let Some(planned) = planned else {
            return Resolved::Go(Box::new(request));
        };
        let name = planned.shipped.name.clone();
        // A run that goes inline needs the copy only to install it for the
        // runs that can use it: never once PolyWright installed it, nor
        // while another task works it out.
        let installed = self.user_settings().installed_agents.contains_key(&name);
        if let Some(why) = planned.inline
            && (installed || self.sessions().contains_key(&name))
        {
            self.runs_as(task, blueprints::inline_words(why));
            return Resolved::Go(Box::new(request));
        }
        // From here a stop is the resolver's to see, at its next step.
        self.set_resolving(task, true);
        let reason = blueprints::waiting_words(&planned.shipped.agent);
        request = match self.join(&name, task, request, &reason) {
            Joined::Owner(request) => *request,
            Joined::Waiting => return Resolved::Waiting,
            Joined::Stopped => return Resolved::Cancelled,
        };
        match self.settle_copy(task, &planned) {
            Settled::Ready(ready) => {
                self.close_session(&name, &ready);
                if self.is_stopping(task) {
                    return Resolved::Cancelled;
                }
                self.settle_request(task, &planned, &ready, &mut request);
                Resolved::Go(Box::new(request))
            }
            Settled::Ask(question) => self.ask_about_copy(task, request, *question),
            Settled::Stopped => {
                self.leave(&name, task);
                Resolved::Cancelled
            }
        }
    }

    /// Take `task`'s part in the session of the blueprint `name`: own it
    /// when nobody does (or it was handed to it), else wait behind its
    /// owner, parked with `request`, saying `reason`.
    fn join(&self, name: &str, task: &TaskId, request: TaskRequest, reason: &str) -> Joined {
        let mut sessions = self.sessions();
        match sessions.get_mut(name) {
            Some(session) if session.owner != *task => {
                if !self.park(task, request, reason) {
                    return Joined::Stopped;
                }
                session.waiters.push(task.clone());
                Joined::Waiting
            }
            Some(_) => Joined::Owner(Box::new(request)),
            None => {
                let session = Session {
                    owner: task.clone(),
                    asked: None,
                    waiters: Vec::new(),
                };
                sessions.insert(name.to_string(), session);
                Joined::Owner(Box::new(request))
            }
        }
    }

    /// Park `task` with `request`, saying `reason`, unless it was stopped:
    /// whether it was parked.
    fn park(&self, task: &TaskId, request: TaskRequest, reason: &str) -> bool {
        let mut parked = false;
        let mut request = Some(Box::new(request));
        self.update_task(task, &mut |live| {
            if live.stopping {
                return None;
            }
            live.waiting = request.take();
            // A stop now finds it waiting, not working.
            live.resolving = false;
            live.record.status = TaskStatus::NeedsAttention {
                reason: reason.to_string(),
            };
            parked = true;
            Some(format!("Waiting for you: {reason}"))
        });
        parked
    }

    /// Mark `task` as working its agent's copy out, or done with it.
    pub(crate) fn set_resolving(&self, task: &TaskId, on: bool) {
        let mut state = self.state();
        let live = state.tasks.get_mut(task).into_iter();
        live.for_each(|live| live.resolving = on);
    }

    /// Whether `task` was stopped, or is gone.
    fn is_stopping(&self, task: &TaskId) -> bool {
        self.state()
            .tasks
            .get(task)
            .is_none_or(|live| live.stopping)
    }

    /// Read the copy Leviath has of `planned`'s agent and settle it, or
    /// say what to ask.
    fn settle_copy(&self, task: &TaskId, planned: &Planned) -> Settled {
        let shipped = &planned.shipped;
        let names = vec![shipped.name.clone()];
        let installed = match self.runtime.block_on(self.backend.blueprints(names)) {
            Ok(listed) => listed.into_iter().find(|b| b.name == shipped.name),
            Err(error) => {
                self.warn(unread_notice(&shipped.agent, &error));
                return Settled::Ready(Err(why::UNREAD));
            }
        };
        if self.is_stopping(task) {
            return Settled::Stopped;
        }
        let settings = self.user_settings();
        let state = state_of(shipped, installed.as_ref(), &settings);
        let recorded = settings.installed_agents.get(&shipped.name);
        let ready = match (state, installed) {
            // Nothing installed is always classified missing.
            (BlueprintState::Missing, _) | (_, None) => self.install_shipped(shipped),
            (BlueprintState::Current, Some(installed)) => {
                if recorded.map(|r| r.digest.as_str()) != Some(installed.digest.as_str()) {
                    self.record_installed(shipped, &installed.digest);
                }
                Ok(installed.digest)
            }
            (_, Some(installed)) => match planned.inline {
                // Only a run by name is worth asking for.
                Some(why) => Err(why),
                // A block is rendered for this machine, so the copy
                // PolyWright last wrote follows it without a question:
                // nothing of the user's is in it ([`crate::blocks`]). So
                // is a project agent's own blueprint, whose source is the
                // project's file ([`crate::own_blueprint`]).
                None if state.rendered_upkeep() == Upkeep::Update
                    && (polywright_agents::blocks::block(&shipped.specialist).is_some()
                        || blueprints::is_project_manifest(&shipped.manifest)) =>
                {
                    self.replace_shipped(shipped, &installed.digest)
                }
                None if settings.keeps_agent(
                    &shipped.name,
                    &installed.digest,
                    &shipped.graph_digest,
                ) =>
                {
                    Ok(installed.digest)
                }
                None => {
                    let question = self.question(shipped, state, &installed, recorded);
                    return Settled::Ask(Box::new(question));
                }
            },
        };
        Settled::Ready(ready)
    }

    /// The question about the copy of `shipped` that is `installed`, in
    /// `state`, which PolyWright `recorded` installing.
    fn question(
        &self,
        shipped: &Arc<ShippedBlueprint>,
        state: BlueprintState,
        installed: &InstalledBlueprint,
        recorded: Option<&InstalledAgent>,
    ) -> Question {
        let others = match state {
            BlueprintState::Outdated => self.outdated_besides(shipped),
            _ => Vec::new(),
        };
        let lines = changes(state, installed, recorded, shipped);
        let text = blueprints::question(&shipped.agent, state, &lines);
        let choices = blueprints::choices(state, others.len() + 1);
        let asked = Interaction {
            id: blueprints::question_id(&shipped.name),
            kind: InteractionKind::Choice,
            prompt: text.clone(),
            options: choices.iter().map(|choice| choice.label.clone()).collect(),
            tool: None,
            call: None,
            answer_options: Vec::new(),
        };
        Question {
            prompt: format!("{text}{}", answer_help(&asked)),
            reason: text.lines().next().unwrap_or_default().to_string(),
            id: asked.id,
            choices,
            shipped: Arc::clone(shipped),
            installed: installed.digest.clone(),
            others,
        }
    }

    /// The built-ins other than `shipped` that PolyWright installed and this
    /// build has a newer graph of, and the user did not keep, each with its
    /// installed revision. None when Leviath can't say.
    fn outdated_besides(&self, shipped: &ShippedBlueprint) -> Vec<(Arc<ShippedBlueprint>, String)> {
        let others: Vec<Arc<ShippedBlueprint>> = self
            .shipped_blueprints()
            .iter()
            .filter(|other| other.name != shipped.name)
            .cloned()
            .collect();
        let names = others.iter().map(|other| other.name.clone()).collect();
        let Ok(listed) = self.runtime.block_on(self.backend.blueprints(names)) else {
            return Vec::new();
        };
        let settings = self.user_settings();
        others
            .into_iter()
            .filter_map(|other| {
                let installed = listed.iter().find(|b| b.name == other.name)?;
                let outdated =
                    state_of(&other, Some(installed), &settings) == BlueprintState::Outdated;
                let kept =
                    settings.keeps_agent(&other.name, &installed.digest, &other.graph_digest);
                (outdated && !kept).then(|| (other, installed.digest.clone()))
            })
            .collect()
    }

    /// Ask `question` on `task`'s card: it waits, parked with `request`.
    fn ask_about_copy(
        self: &Arc<Self>,
        task: &TaskId,
        request: TaskRequest,
        question: Question,
    ) -> Resolved {
        let name = question.shipped.name.clone();
        let parked = {
            let mut sessions = self.sessions();
            let parked = self.park(task, request, &question.reason);
            if let Some(session) = sessions.get_mut(&name).filter(|_| parked) {
                session.asked = Some(question.clone());
            }
            parked
        };
        if !parked {
            self.leave(&name, task);
            return Resolved::Cancelled;
        }
        self.show_question(task, &question);
        Resolved::Waiting
    }

    /// Show `question` on `task`'s card, and in the terminal chat.
    fn show_question(&self, task: &TaskId, question: &Question) {
        self.emit(Event::TaskNeedsInput {
            task: task.clone(),
            interaction: question.id.clone(),
            prompt: question.prompt.clone(),
            // Replacing what is installed is a one-way door.
            door: Door::OneWay,
            options: question.choices.clone(),
            call: None,
        });
    }

    /// `task` leaves the session of the blueprint `name`: a waiter just
    /// goes; its owner hands it to the next task waiting, which asks the
    /// same open question, or works the copy out again when nothing was
    /// asked yet. With nobody left, the session ends.
    pub(crate) fn leave(self: &Arc<Self>, name: &str, task: &TaskId) {
        let next = {
            let mut sessions = self.sessions();
            let left = sessions.get_mut(name).and_then(|session| {
                session.waiters.retain(|waiter| waiter != task);
                (session.owner == *task).then(|| {
                    let next = (!session.waiters.is_empty()).then(|| session.waiters.remove(0));
                    next.map(|next| {
                        session.owner = next.clone();
                        (next, session.asked.clone())
                    })
                })
            });
            // Its owner left, with nobody behind it.
            if matches!(left, Some(None)) {
                sessions.remove(name);
            }
            left.flatten()
        };
        match next {
            Some((next, Some(question))) => {
                self.update_task(&next, &mut |live| {
                    live.record.status = TaskStatus::NeedsAttention {
                        reason: question.reason.clone(),
                    };
                    None
                });
                self.show_question(&next, &question);
            }
            Some((next, None)) => {
                let request = self
                    .state()
                    .tasks
                    .get_mut(&next)
                    .and_then(|l| l.waiting.take());
                request
                    .into_iter()
                    .for_each(|request| self.watch(next.clone(), Begin::Start(request)));
            }
            None => {}
        }
    }

    /// End the session of the blueprint `name`, if there is one: every task
    /// in it that waits starts from `ready`.
    pub(crate) fn close_session(self: &Arc<Self>, name: &str, ready: &Ready) {
        let session = self.sessions().remove(name);
        let tasks = session
            .into_iter()
            .flat_map(|session| std::iter::once(session.owner).chain(session.waiters));
        for task in tasks {
            // The task resolving it now is not parked, nor is one stopped.
            let parked = {
                let mut state = self.state();
                let live = state.tasks.get_mut(&task);
                live.and_then(|live| live.waiting.take().zip(live.blueprint.clone()))
            };
            let Some((request, planned)) = parked else {
                continue;
            };
            let mut request = *request;
            self.settle_request(&task, &planned, ready, &mut request);
            self.update_task(&task, &mut |live| {
                live.record.status = TaskStatus::Starting;
                None
            });
            self.watch(task, Begin::Ready(Box::new(request)));
        }
    }

    /// The copy of `name` that was the revision `replaced` was settled
    /// outside its tasks' question (by Settings, or by updating every
    /// agent): the tasks asking about it start from `ready`.
    pub(crate) fn settled_elsewhere(self: &Arc<Self>, name: &str, replaced: &str, ready: &Ready) {
        let asked = self.sessions().get(name).and_then(|s| s.asked.clone());
        if asked.is_some_and(|question| question.installed == replaced) {
            self.close_session(name, ready);
        }
    }

    /// AnswerTask, for the question about an installed copy that `task`
    /// asks: settle it as the user says, for every task of that agent. An
    /// answer it does not offer is refused, and the question is shown again.
    pub(crate) fn answer_blueprint(
        self: &Arc<Self>,
        task: &TaskId,
        interaction: &str,
        answer: TaskAnswer,
    ) {
        let question = self
            .sessions()
            .values()
            .filter(|session| session.owner == *task)
            .filter_map(|session| session.asked.clone())
            .find(|question| question.id == interaction);
        let Some(question) = question else {
            let subject = Subject::Task(task.clone());
            return self.refuse_with(NoticeLevel::Warning, subject, NOT_RUNNING.to_string());
        };
        let note = match &answer {
            TaskAnswer::Allow { note: Some(note) } if !note.trim().is_empty() => {
                Some(note.trim().to_string())
            }
            _ => None,
        };
        let picked = match choice(&question.choices, answer) {
            Some(Choice::Cancel) => return self.cancel_asker(task, &question),
            Some(picked) => picked,
            None => {
                let say: Vec<String> = question
                    .choices
                    .iter()
                    .map(|choice| format!("/approve {}", choice.id))
                    .collect();
                let message = format!(
                    "That answer isn’t one this question offers. Say {}, or /deny to cancel.",
                    say.join(", ")
                );
                self.refuse_with(NoticeLevel::Warning, Subject::Task(task.clone()), message);
                return self.show_question(task, &question);
            }
        };
        if let Some(note) = note {
            self.update_task(task, &mut |_| Some(format!("You said: {note}")));
        }
        // Answered: a second answer finds nothing to answer.
        let name = question.shipped.name.clone();
        let mut sessions = self.sessions();
        let session = sessions.get_mut(&name).into_iter();
        session.for_each(|session| session.asked = None);
        drop(sessions);
        self.spawn(Box::new(move |service| {
            let ready = service.decide_copy(&question, picked);
            service.close_session(&name, &ready);
        }));
    }

    /// Do what the user picked about `question`'s copy: what its tasks
    /// start from.
    fn decide_copy(self: &Arc<Self>, question: &Question, picked: Choice) -> Ready {
        match picked {
            Choice::Keep => {
                self.keep_installed(&question.shipped, &question.installed);
                Ok(question.installed.clone())
            }
            Choice::All => {
                for (other, installed) in &question.others {
                    let ready = self.replace_shipped(other, installed);
                    self.settled_elsewhere(&other.name, installed, &ready);
                }
                self.replace_shipped(&question.shipped, &question.installed)
            }
            // Cancelling never comes this far.
            Choice::Replace | Choice::Cancel => {
                self.replace_shipped(&question.shipped, &question.installed)
            }
        }
    }

    /// The user denied `task`'s question: it ends, cancelled, and the next
    /// task of the agent asks the same question.
    fn cancel_asker(self: &Arc<Self>, task: &TaskId, question: &Question) {
        let parked = self
            .state()
            .tasks
            .get_mut(task)
            .and_then(|l| l.waiting.take());
        self.leave(&question.shipped.name, task);
        // A task stopped meanwhile ended already.
        parked
            .into_iter()
            .for_each(|_| self.cancelled_unstarted(task, &question.shipped.agent));
    }

    /// `task`, which never started, ends cancelled, saying so.
    fn cancelled_unstarted(self: &Arc<Self>, task: &TaskId, agent: &str) {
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
                 {agent} agent in Leviath."
            ),
        });
        let task = task.clone();
        self.spawn(Box::new(move |service| {
            service.task_finished(&task, TaskStatus::Cancelled, None);
        }));
    }

    /// StopTask for a task that has not started because its agent's copy is
    /// being settled: one waiting ends at once, cancelled; one working it
    /// out ends at its next step. Whether `task` was such a task.
    pub(crate) fn stop_unstarted(self: &Arc<Self>, task: &TaskId) -> bool {
        let found = self.state().tasks.get_mut(task).map(|live| {
            let name = live.blueprint.as_ref().map(|p| Arc::clone(&p.shipped));
            (live.waiting.take(), live.resolving, name)
        });
        match found.unwrap_or_default() {
            (Some(_), _, Some(shipped)) => {
                self.leave(&shipped.name, task);
                self.cancelled_unstarted(task, &shipped.agent);
                true
            }
            (_, resolving, _) => resolving,
        }
    }
}
