//! Setting a project agent up as a hookup of a block: the agent maker's
//! task, from the ask to an agent saved in `.polywright/agents/` with
//! `schema = 2` ([`polywright_core::hookup`]).
//!
//! Every agent is a hookup of a block, and nothing writes a graph. Which
//! block serves an ask is decided by what the agent is asked to make, in
//! code ([`route`]). One that makes a piece goes to the agent maker
//! ([`polywright_agents::agent_maker`]), which chooses the block, names the
//! pieces that fill its inputs and writes its standing instructions. One
//! that makes no piece (it reads the project and reports, or changes its
//! files) is hooked up by PolyWright itself ([`project`]). One no block
//! serves is refused, saying why.
//!
//! ```mermaid
//! flowchart TD
//!   ask["create_specialist, or an agent of an accepted structure"] --> rule{"which block serves it?"}
//!   rule -->|none| refused["refused, saying why and what is valid"]
//!   rule -->|"work on the whole project"| project["hooked up by PolyWright to the text or code block"]
//!   project --> save
//!   rule -->|"a block for its piece"| maker["the agent maker answers with a hookup"]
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
//!
//! An agent one block can't serve gets a short blueprint of its own beside
//! its hookup ([`own`], [`crate::own_blueprint`]): one that makes several
//! pieces a block each makes goes to the maker for one, and the maker may
//! answer with one for any agent whose work needs a step no block takes.
//! Its refusals continue the same run, capped the same way, and end in a
//! report the same way.

use std::sync::Arc;

use leviath_core::mime::MimeRegistry;
use polywright_agents::agent_maker::{AGENTS, KINDS, PREFIX, REFUSED, REQUEST};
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
pub(crate) mod own;
pub(crate) mod project;
pub(crate) mod route;
pub(crate) mod shape;
pub(crate) mod told;
pub(crate) mod validate;

use route::{Aim, Routed};

/// How an agent asked for is set up ([`Service::set_up`]).
#[derive(Debug, Clone)]
pub(crate) enum SetUp {
    /// By the agent maker, as a hookup of the block that makes its piece,
    /// or with a blueprint of its own.
    Maker(OneBlock),
    /// By PolyWright, as this hookup for work on the whole project
    /// ([`project`]).
    Project(Box<Made>),
    /// Not at all, for this reason.
    Refused(String),
}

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
    /// The other pieces it makes, of the same kind, when it makes several:
    /// then one block can't, and it needs a blueprint of its own
    /// ([`own::several`]).
    pub(crate) others: Vec<Aim>,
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
    /// Its own blueprint, as it was written, when it has one: saved beside
    /// its hookup.
    pub(crate) manifest: Option<String>,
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
    /// What the name of its blueprint starts with, should it need one.
    prefix: String,
    /// Whether an answer came with a blueprint of the agent's own.
    own: bool,
}

impl Making {
    /// The id and name the agent was proposed under, when it was.
    fn named(&self) -> Option<(&str, &str)> {
        let named = self.named.as_ref();
        named.map(|(id, name)| (id.as_str(), name.as_str()))
    }
}

impl OneBlock {
    /// Every piece it makes, the first first.
    pub(crate) fn aims(&self) -> Vec<Aim> {
        let mut aims = vec![self.aim.clone()];
        aims.extend(self.others.iter().cloned());
        aims
    }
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
    let Some(for_kind) = &hookup.for_kind else {
        return format!(
            "It is a hookup of the block {}: it works on the project as a whole, so run it \
             with no target, saying what to do in the task; any items you name are told to it \
             in words.",
            hookup.blueprint
        );
    };
    // Every piece it reads, each piece of an input filled from several.
    let reads = hookup.inputs.values().flat_map(|pieces| pieces.pieces());
    let reads: Vec<String> = reads.map(ToString::to_string).collect();
    let lands: Vec<String> = hookup.outputs.values().map(ToString::to_string).collect();
    format!(
        "It is a hookup of the block {}: give it {for_kind} items in `items`, and it reads {} \
         and lands what it makes on {}.",
        hookup.blueprint,
        crate::hookup::listing(&reads, "the words it is started with"),
        lands.join(", ")
    )
}

impl Service {
    /// How the agent `args` asks for, under `named` (the id and name a
    /// structure proposed it with) when it was, is set up
    /// ([`route::route`]): by the agent maker when a block makes the piece
    /// it makes, or several pieces of one kind a blueprint of its own
    /// hands to blocks; by PolyWright itself when it makes no piece; and
    /// not at all, saying why, when no block serves it or the project's
    /// kinds can't be read.
    pub(crate) fn set_up(&self, args: &CreateSpecialistArgs, named: Option<(&str, &str)>) -> SetUp {
        let kinds = match self.kinds() {
            Ok(kinds) => kinds,
            Err(problem) => {
                return SetUp::Refused(format!("the project's kinds can't be read: {problem}"));
            }
        };
        let ceilings = self.ceilings();
        let aims = match route::route(args, &kinds.0, &ceilings) {
            Ok(Routed::Piece(aim)) => vec![aim],
            Ok(Routed::Project(work)) => {
                let (id, name) = match named {
                    Some((id, name)) => (id.to_owned(), name.to_owned()),
                    None => {
                        let name = project::name_of(&args.purpose);
                        let taken = |id: &str| self.id_problem(id).is_some() || self.taken(id);
                        (project::id_of(&name, &taken), name)
                    }
                };
                let made = project::made(args, work, (&id, &name), (&kinds.0, &kinds.1));
                return SetUp::Project(Box::new(made));
            }
            // Several pieces a block each makes: a blueprint of its own.
            Err(route::Whole::Several(_))
                if let Some(aims) = own::several(args, &kinds.0, &ceilings) =>
            {
                aims
            }
            Err(whole) => return SetUp::Refused(whole.why()),
        };
        let saved = self.project_specialists().into_iter();
        let graphs: Vec<String> = saved.map(|agent| agent.id).collect();
        let mut aims = aims.into_iter();
        let aim = aims
            .next()
            .expect("an agent the maker sets up makes a piece");
        SetUp::Maker(OneBlock {
            aim,
            others: aims.collect(),
            kinds: Arc::new(kinds),
            graphs,
        })
    }

    /// Whether `id` is one of the project's own agents already.
    fn taken(&self, id: &str) -> bool {
        self.makers().iter().any(|agent| agent.id == id)
    }

    /// Save or propose the agent `made`, set up by PolyWright itself, for
    /// `caller`, the create_specialist call that waits for it: once that
    /// call is held as waiting, as a maker's task holds it, so its answer
    /// comes as any agent's does.
    pub(crate) fn hook_up_later(self: &Arc<Self>, caller: Caller, made: Made) {
        {
            let mut state = self.state();
            let conversation = crate::turn::conversation(&mut state, &caller.conversation);
            conversation
                .outstanding
                .push(crate::conversation::Outstanding {
                    call: caller.call.clone(),
                    asked: None,
                });
        }
        self.spawn(Box::new(move |service| service.hooked_up(&caller, made)));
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
        let request = told::request_for(args, &asked.aims(), named);
        let project = crate::context::project_block(self.manifest().as_ref(), &self.project.name);
        let prefix = self.agent_prefix();
        let given = [
            ("project", project),
            (KINDS, told::kinds_text(&asked.kinds.0)),
            (AGENTS, self.agents_told()),
            (PREFIX, prefix.clone()),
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
            prefix,
            own: false,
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
        if own::manifest_in(answer).is_some() {
            return self.read_own(answer, making);
        }
        if !making.asked.others.is_empty() {
            return Err(vec![own::needs_blueprint(&making.asked.aims())]);
        }
        let asked = validate::Asked {
            aim: &making.asked.aim,
            named: making.named(),
        };
        let held = validate::Held {
            catalog,
            registry,
            graphs: &making.asked.graphs,
            id_problem: &|id| self.id_problem(id),
        };
        let hookup = validate::hookup_of(answer, &asked, &held)?;
        let shown = listed::shown(&hookup, catalog, registry);
        Ok(Made {
            hookup,
            shown,
            manifest: None,
        })
    }

    /// The blocks, and the project's own agents with blueprints of their
    /// own, a stage of an agent's own blueprint may hand work to, by the
    /// names they are installed under.
    pub(crate) fn own_workers(&self) -> Vec<String> {
        let blocks = polywright_agents::agent_maker::workers().into_iter();
        let mut workers: Vec<String> = blocks.map(|block| block.blueprint_name()).collect();
        workers.extend(self.own_agent_blueprints());
        workers
    }

    /// The names the project's agents with blueprints of their own are
    /// installed under.
    fn own_agent_blueprints(&self) -> Vec<String> {
        let hooked = self.hooked_agents().into_iter();
        let own = hooked.filter(|hookup| self.own_manifest(hookup).is_some());
        own.map(|hookup| hookup.blueprint).collect()
    }

    /// The agent maker's `agents` region: the project's agents
    /// ([`told::agents_text`]), and the names of those with blueprints of
    /// their own, which a stage of a new one may hand work to.
    fn agents_told(&self) -> String {
        let mut told = told::agents_text(&self.makers());
        let own = self.own_agent_blueprints();
        if !own.is_empty() {
            told.push_str(&format!(
                "\n\nAgents with blueprints of their own, which a stage may hand work to by these \
                 names: {}.",
                own.join(", ")
            ));
        }
        told
    }

    /// The maker's `answer`, which carries a blueprint of the agent's own,
    /// read as the agent `making` asks for ([`own::blueprint_of`]), or
    /// every problem with it.
    fn read_own(&self, answer: &str, making: &Making) -> Result<Made, Vec<String>> {
        let (catalog, registry) = &*making.asked.kinds;
        let aims = making.asked.aims();
        let wanted = own::Wanted {
            aims: &aims,
            named: making.named(),
        };
        let held = validate::Held {
            catalog,
            registry,
            graphs: &making.asked.graphs,
            id_problem: &|id| self.id_problem(id),
        };
        let workers = self.own_workers();
        let machine = own::Machine {
            prefix: &making.prefix,
            workers: &workers,
            leviath: &|shipped| self.leviath_problems(shipped),
        };
        let (hookup, manifest) = own::blueprint_of(answer, &wanted, &held, &machine)?;
        let shown = listed::shown(&hookup, catalog, registry);
        Ok(Made {
            hookup,
            shown,
            manifest: Some(manifest),
        })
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
        let own = own::manifest_in(answer.unwrap_or_default()).is_some();
        let mut state = self.state();
        let kept = state.agent_makes.entry(key).or_insert(making);
        kept.own |= own;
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
                let report = match making.own || !making.asked.others.is_empty() {
                    true => {
                        let aims = making.asked.aims();
                        own::report_text(&aims, &making.refused, &self.own_workers())
                    }
                    false => validate::report_text(&making.asked.aim, &making.refused),
                };
                self.design_failed(caller, format!("{report}\n{RETRY}"));
            }
        }
    }

    /// Save or propose the agent `made` hooks up, for `caller`, as a
    /// designed agent is ([`Service::propose_as`]), saying how it is run
    /// and, when its block has no model to run on yet, that too.
    pub(crate) fn hooked_up(self: &Arc<Self>, caller: &Caller, made: Made) {
        let Made {
            hookup,
            shown,
            manifest,
        } = made;
        let mut routing = hooked_words(&hookup);
        if let Err(why) = self.hooked_start(&hookup) {
            routing.push_str(&format!(" It can't run yet: {why}"));
            let text = format!("The {} agent can't run yet: {why}", hookup.name);
            self.design_notice(caller, text, NoticeTone::Warning);
        }
        self.propose_as(caller, shown, routing, Some(hookup), manifest);
    }
}

#[cfg(test)]
pub(crate) mod tests;
