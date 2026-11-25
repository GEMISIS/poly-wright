//! Setting a project agent up as a hookup of a block: the agent maker's
//! task, from the ask to an agent saved in `.polywright/agents/` with
//! `schema = 2` ([`polywright_core::hookup`]).
//!
//! Two creators stand side by side. The agent creator designs a whole
//! graph ([`crate::designing`]). The agent maker
//! ([`polywright_agents::agent_maker`]) writes no graph at all: it chooses
//! one block PolyWright ships, names the pieces that fill its inputs and
//! writes its standing instructions. Which of the two an ask goes to is
//! decided by what the agent is asked to make, in code ([`route`]): one
//! block serves an agent that makes one picture, sound or clip of one
//! request's length, and every other agent is designed whole, as before.
//!
//! ```mermaid
//! flowchart TD
//!   ask["create_specialist, or an agent of an accepted structure"] --> rule{"does one block make its piece?"}
//!   rule -->|no| creator["the agent creator designs a whole graph, as before"]
//!   rule -->|yes| maker["the agent maker answers with a hookup"]
//!   maker --> check["read and checked against the kinds and the block"]
//!   check -->|holds| save["saved, or proposed to the user, as any new agent is"]
//!   check -->|refused| cap{"continued twice already?"}
//!   cap -->|no| again["the same run is continued, told every problem"]
//!   again --> maker
//!   cap -->|yes| report["whoever asked is told each answer's problems and what a hookup that holds looks like"]
//! ```
//!
//! What the maker is given is small and computed before it starts
//! ([`told`]): the project's kinds as lists of pieces, the agents it has,
//! and the request. The blocks it chooses between are part of its own
//! graph. Its answer is read and checked in code ([`validate`]); nothing in
//! it is rewritten. A hookup is checked against the kinds as they were
//! when the agent was asked for, and again, against the kinds as they are
//! then, before every run of the agent ([`crate::run`]).
//!
//! Once a hookup holds, the agent is saved or proposed exactly as a
//! designed one is ([`Service::propose_as`]): saved at once when the user
//! accepted it with a structure or their autonomy allows it, otherwise
//! proposed on its card, and kept until it is answered.

use std::sync::Arc;

use leviath_core::mime::MimeRegistry;
use polywright_agents::agent_maker::{AGENTS, KINDS, REFUSED, REQUEST};
use polywright_backend::tools::CreateSpecialistArgs;
use polywright_core::conversation::NoticeTone;
use polywright_core::hookup::Hookup;
use polywright_core::kind::KindCatalog;
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::task::{TaskRecord, TaskResult, TaskStatus};
use polywright_core::{ConversationId, TaskId};

use crate::design_check::design_key;
use crate::run::shortfall::{Cause, Told};
use crate::service::Service;
use crate::specialists::RETRY;
use crate::tasks::{After, Caller, Launch, LiveTask};

pub(crate) mod listed;
pub(crate) mod route;
pub(crate) mod told;
pub(crate) mod validate;

use route::Aim;

/// The most times the agent maker's run is continued with what was wrong
/// with its hookup.
pub(crate) const MAKE_CONTINUES: usize = 2;

/// What an agent maker's task that PolyWright holds no ask for is told: it
/// was asked for before PolyWright was last closed.
pub(crate) const LOST: &str = "PolyWright no longer holds what this agent was asked to be, so \
    the hookup it was given wasn't checked or saved.";

/// An agent one block serves, as it was asked for: the piece it makes, and
/// the project it is hooked up in.
#[derive(Debug, Clone)]
pub(crate) struct OneBlock {
    /// The piece its block's file lands on.
    pub(crate) aim: Aim,
    /// The project's kinds and the mime types it knows, as they were when
    /// the agent was asked for.
    kinds: Arc<(KindCatalog, MimeRegistry)>,
    /// The ids of the project's agents saved with a graph of their own.
    graphs: Vec<String>,
}

/// A hookup that holds, with the agent as the lists and its card show it.
#[derive(Debug, Clone)]
pub(crate) struct Made {
    /// What accepting it saves.
    pub(crate) hookup: Hookup,
    /// What it reads and makes, as any agent is listed.
    pub(crate) shown: ProjectSpecialist,
}

/// One ask of the agent maker, kept until its task ends.
#[derive(Debug, Clone)]
pub(crate) struct Making {
    /// What was asked for.
    asked: OneBlock,
    /// The id and name the agent was proposed under, when it was.
    named: Option<(String, String)>,
    /// What each refused answer had wrong, oldest first.
    refused: Vec<Vec<String>>,
    /// The hookup, once an answer holds.
    made: Option<Made>,
}

/// The key the ask `caller` made is kept under: its call, and the id of
/// the agent when a structure proposed it.
fn making_key(caller: &Caller) -> String {
    let id = match &caller.after {
        After::Starting(agent) => Some(agent.id.as_str()),
        _ => None,
    };
    design_key(&caller.call, id)
}

/// What ended an agent maker's run that did not succeed, in words:
/// `stopped` says PolyWright stopped it, for the user or the Project
/// Agent.
fn unfinished(status: &TaskStatus, stopped: bool) -> String {
    match (status, stopped) {
        (TaskStatus::Failed { message }, _) => format!(
            "The agent maker's run failed: {}",
            message.trim_end_matches('.')
        ),
        (_, true) => "The agent maker's run was stopped before it gave a hookup (you or the \
            Project Agent stopped it)"
            .to_owned(),
        (status, false) => format!(
            "The agent maker's run ended without a hookup ({})",
            crate::context::status_label(status)
        ),
    }
}

/// How a saved hookup is run, and what it reads and makes, for whoever
/// asked for the agent.
fn hooked_words(hookup: &Hookup) -> String {
    let reads: Vec<String> = hookup.inputs.values().map(ToString::to_string).collect();
    let lands: Vec<String> = hookup.outputs.values().map(ToString::to_string).collect();
    format!(
        "It is a hookup of the block {}: give it one {} item in `target`, and it reads {} and \
         lands its file on {}.",
        hookup.blueprint,
        hookup.for_kind,
        crate::hookup::listing(&reads, "the words it is started with"),
        lands.join(", ")
    )
}

impl Service {
    /// The agent `args` asks for, when one block serves it and the agent
    /// maker sets it up ([`route::route`]); `None` when the agent creator
    /// designs it whole, which is also what an agent gets when the
    /// project's kinds can't be read (the creator says so itself) and in a
    /// catalog whose agent maker has no graph. `id` is the id it was
    /// proposed under, when it was.
    pub(crate) fn one_block(
        &self,
        args: &CreateSpecialistArgs,
        id: Option<&str>,
    ) -> Option<OneBlock> {
        if self.catalog.agent_maker.graph.is_null() {
            return None;
        }
        let kinds = self.kinds().ok()?;
        let saved = self.project_specialists().into_iter();
        let graphs: Vec<String> = saved.map(|agent| agent.id).collect();
        match route::route((args, id), &kinds.0, &self.ceilings(), &graphs) {
            Ok(aim) => Some(OneBlock {
                aim,
                kinds: Arc::new(kinds),
                graphs,
            }),
            Err(whole) => {
                let why = whole.why();
                tracing::debug!(%why, "no one block serves this agent: the agent creator designs it");
                None
            }
        }
    }

    /// Start the agent maker on the agent `asked` describes, which `args`
    /// asks for under `named` (the id and name a structure proposed it
    /// with), for `call` in `conversation`: its task's end comes back to
    /// [`Service::hookup_made`] as `after` says. Returns the task, or why
    /// it can't start.
    pub(crate) fn begin_maker(
        self: &Arc<Self>,
        (conversation, call): (&ConversationId, &str),
        after: After,
        (args, named): (&CreateSpecialistArgs, Option<(&str, &str)>),
        asked: OneBlock,
    ) -> Result<TaskId, String> {
        let definition = self.catalog.agent_maker.clone();
        let request = told::request_text(args, &asked.aim, named);
        let project = crate::context::project_block(self.manifest().as_ref(), &self.project.name);
        let given = [
            ("project", project),
            (KINDS, told::kinds_text(&asked.kinds.0)),
            (AGENTS, told::agents_text(&self.makers())),
            (REQUEST, request.clone()),
        ];
        let title = match named {
            Some((_, name)) => format!("Set up the {name} agent"),
            None => "Set up an agent".to_owned(),
        };
        let caller = Caller {
            conversation: conversation.clone(),
            call: call.to_owned(),
            after,
        };
        let key = making_key(&caller);
        let making = Making {
            asked,
            named: named.map(|(id, name)| (id.to_owned(), name.to_owned())),
            refused: Vec::new(),
            made: None,
        };
        self.state().agent_makes.insert(key.clone(), making);
        let started = self.launch_task(Launch {
            args: crate::setup_flow::setup_args(&definition.id, &title, request),
            definition,
            conversation: conversation.clone(),
            caller: Some(caller),
            scout: None,
            context: given.map(|(name, text)| (name.to_owned(), text)).to_vec(),
            allow: Vec::new(),
            filing: false,
            resolving: None,
        });
        if started.is_err() {
            self.state().agent_makes.remove(&key);
        }
        started
    }

    /// The maker's `answer` read as the hookup of the agent `making` asks
    /// for ([`validate::hookup_of`]), or every problem with it.
    fn read_hookup(&self, answer: &str, making: &Making) -> Result<Made, Vec<String>> {
        let (catalog, registry) = &*making.asked.kinds;
        let named = making.named.as_ref();
        let asked = validate::Asked {
            aim: &making.asked.aim,
            named: named.map(|(id, name)| (id.as_str(), name.as_str())),
        };
        let held = validate::Held {
            catalog,
            registry,
            graphs: &making.asked.graphs,
            id_problem: &|id| self.id_problem(id),
        };
        let hookup = validate::hookup_of(answer, &asked, &held)?;
        let shown = listed::shown(&hookup, catalog, registry);
        Ok(Made { hookup, shown })
    }

    /// What the run of `live`'s task, which ended as `status` with
    /// `result`, is continued with, when it is the agent maker's and the
    /// hookup it answered with was refused: every problem, delivered to
    /// its `refused` region. Each refusal is kept for the report. `None`
    /// for every other task, for a hookup that holds (it is kept for
    /// [`Service::hookup_made`]), and once its run was continued
    /// [`MAKE_CONTINUES`] times: the task then ends, and whoever asked
    /// hears all of it.
    pub(crate) fn hookup_refused(
        &self,
        live: &LiveTask,
        status: &TaskStatus,
        result: Option<&TaskResult>,
    ) -> Option<Told> {
        let key = live.caller.as_ref().map(making_key).unwrap_or_default();
        let asked = self.state().agent_makes.get(&key).cloned();
        let maker = live.record.specialist == self.catalog.agent_maker.id;
        let making = asked.filter(|_| maker && *status == TaskStatus::Succeeded)?;
        let answer = result.map(|result| result.summary.as_str());
        let read = self.read_hookup(answer.unwrap_or_default(), &making);
        let mut state = self.state();
        let kept = state.agent_makes.entry(key).or_insert(making);
        let problems = match read {
            Ok(made) => {
                kept.made = Some(made);
                return None;
            }
            Err(problems) => problems,
        };
        let text = validate::refusal_text(&problems);
        kept.refused.push(problems);
        (kept.refused.len() <= MAKE_CONTINUES).then(|| Told {
            run: live.record.run_id.clone().unwrap_or_default(),
            text,
            region: Some(REFUSED.to_owned()),
            cause: Cause::Answer,
        })
    }

    /// The agent maker's task `record` ended, for `caller`: save or
    /// propose the agent its hookup makes, or say in full why there is
    /// none. `stopped` says PolyWright stopped its run.
    pub(crate) fn hookup_made(
        self: &Arc<Self>,
        caller: &Caller,
        (record, stopped): (&TaskRecord, bool),
    ) {
        let making = self.state().agent_makes.remove(&making_key(caller));
        let Some(making) = making else {
            return self.design_failed(caller, format!("{LOST} {RETRY}"));
        };
        if record.status != TaskStatus::Succeeded {
            let why = unfinished(&record.status, stopped);
            let last = making.refused.last().map_or_else(String::new, |problems| {
                format!(" Its last answer was refused for: {}.", problems.join("; "))
            });
            let problem = format!("{why}, so there is no new agent.{last} {RETRY}");
            return self.answer_design(caller, problem, true);
        }
        match making.made {
            Some(made) => self.hooked_up(caller, made),
            None => {
                let report = validate::report_text(&making.asked.aim, &making.refused);
                self.design_failed(caller, format!("{report}\n{RETRY}"));
            }
        }
    }

    /// Save or propose the agent `made` hooks up, for `caller`, as a
    /// designed agent is ([`Service::propose_as`]), saying how it is run
    /// and, when its block has no model to run on yet, that too.
    fn hooked_up(self: &Arc<Self>, caller: &Caller, made: Made) {
        let Made { hookup, shown } = made;
        let mut routing = hooked_words(&hookup);
        if let Err(why) = self.hooked_start(&hookup) {
            routing.push_str(&format!(" It can't run yet: {why}"));
            let text = format!("The {} agent can't run yet: {why}", hookup.name);
            self.design_notice(caller, text, NoticeTone::Warning);
        }
        self.propose_as(caller, shown, routing, Some(hookup));
    }
}

#[cfg(test)]
mod tests;
