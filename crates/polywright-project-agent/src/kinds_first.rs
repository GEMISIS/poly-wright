//! Kinds first: a panel request that needs kinds the project lacks goes to
//! the model designer, then back to the panel designer, once.
//!
//! The panel designer's plan stage never plans a panel over a kind the
//! project doesn't keep: it says which kinds are missing (`items__no_plan`)
//! and its task fails saying so ([`crate::panels::NEEDS_KINDS`]). When the
//! Project Agent dispatched it on the user's request, PolyWright carries the
//! request on from there, one round:
//!
//! ```mermaid
//! flowchart TD
//!   panel["Panel designer: no plan, kinds missing"] --> design["Model designer designs the missing kinds"]
//!   design -->|approved and checked beside the project's kinds| ask["The user is asked to add them"]
//!   design -->|failed, not approved or refused| report["One report to the asker"]
//!   ask -->|Add them| save["The kinds are saved"]
//!   save --> again["Panel designer runs again on the request"]
//!   save -->|couldn't be saved| report
//!   ask -->|Not now| report
//!   again -->|still missing kinds| report
//!   again -->|planned| card["Its card says what it added"]
//! ```
//!
//! The user's panel request is the gesture that starts a route: a panel
//! task picked up after a restart, one setting up started, or the second
//! run never starts one. The kinds are a change to the data model, a one-way
//! door the decision policy always asks about
//! ([`polywright_core::decision::DecisionCategory::always_one_way`]), so
//! the user is asked under every autonomy level.
//!
//! Each route is kept in [`ROUTES_FILE`] by the panel task that started it,
//! with the step it is at. A step moves on only when its own task ends or
//! the user answers its question, each taken once, so a restart neither
//! loses a route nor runs a step again. Every stop ends in one report,
//! posted where the request was made, which the Project Agent takes up:
//! what was asked, what was tried, and why it stopped. Nothing is retried.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use polywright_backend::SpecialistDefinition;
use polywright_backend::tools::{DispatchArgs, ModelDesigned, ModelVerdict, ProposedKind};
use polywright_core::capability::limits::ceiling_of;
use polywright_core::conversation::{MessageContent, NoticeTone, Question, QuestionOption, Role};
use polywright_core::decision::{DecisionCategory, DecisionStatus, Door, Impact};
use polywright_core::files::write_atomic;
use polywright_core::kind::{KindDef, PartSlot};
use polywright_core::store::TranscriptRecord;
use polywright_core::task::{TaskRecord, TaskStatus};
use polywright_core::{ConversationId, MARKER_DIR, QuestionId, TaskId};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::context_mcp::NoPlan;
use crate::conversation::new_message;
use crate::generate::NO_DESIGNER;
use crate::model_design::finding_lines;
use crate::panels::{PANEL_DESIGNER, join};
use crate::service::Service;
use crate::setup_flow::{answer, setup_args};
use crate::starting::model_problems_beside;
use crate::tasks::{After, Caller, Launch};
use crate::turn::conversation;

/// Where the routes under way are kept, relative to `.polywright/`.
pub(crate) const ROUTES_FILE: &str = "local/kinds_first.json";

/// How the model designer's task begins when it adds kinds to a project:
/// its desk then holds the project's kinds, which its model is checked
/// beside ([`Service::model_desk`]).
pub(crate) const ADD_KINDS_LEAD: &str =
    "Add to this project's model the kinds a panel request needs";

/// What the model designer is asked when it adds kinds to a project.
pub(crate) const ADD_KINDS_TASK: &str = "Add to this project's model the kinds a panel request \
    needs and the project lacks: `sketch` names them, and `request` says what was asked and \
    lists the project's kinds. Design only those new kinds: every part's contract and complete \
    spec, their fields, and their links, to each other or to the project's kinds by id. Your \
    model lists only the new kinds: the project's kinds stay as they are, and check_model \
    checks yours beside them. Then review them against the request, and hand them back once \
    they are approved.";

/// What the model designer is told when no model designer is in the build.
pub(crate) const NO_MODEL_DESIGNER: &str = "There is no model designer in this build.";

/// How the Project Agent is told of a route's report.
pub(crate) const REPORT_LEAD: &str = "[PolyWright] A panel request needed kinds the project \
    lacks, and carrying it on through the model designer has stopped.";

/// The option that adds the kinds.
pub(crate) const ADD_THEM: &str = "Add them";

/// The option that declines them.
pub(crate) const NOT_NOW: &str = "Not now";

/// What a resumed panel task's title ends with.
pub(crate) const RESUMED: &str = " (resumed)";

/// Where a route stands.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "step")]
pub(crate) enum Step {
    /// The model designer's task designs the missing kinds.
    Designing {
        /// Its task.
        task: TaskId,
    },
    /// The user is asked to add `kinds`.
    Asked {
        /// The question.
        question: QuestionId,
        /// The kinds it adds, as the model designer handed them back.
        kinds: Vec<ProposedKind>,
    },
    /// The panel designer runs again with the kinds added.
    Resumed {
        /// Its task.
        task: TaskId,
    },
}

impl Step {
    /// The task the step waits on, when it waits on one.
    fn task(&self) -> Option<&TaskId> {
        match self {
            Self::Designing { task } | Self::Resumed { task } => Some(task),
            Self::Asked { .. } => None,
        }
    }
}

/// A panel request carried on through the model designer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Route {
    /// The panel task that found the kinds missing.
    pub(crate) first: TaskId,
    /// The conversation the request was made in.
    pub(crate) conversation: ConversationId,
    /// The panel request, as the panel designer was given it.
    pub(crate) args: DispatchArgs,
    /// The user's words it was asked in.
    pub(crate) request: String,
    /// The kinds the panel designer found missing.
    pub(crate) missing: Vec<String>,
    /// What was tried so far, a sentence each, for the report.
    pub(crate) tried: Vec<String>,
    /// Where it stands.
    pub(crate) step: Step,
}

/// The routes under way, by the panel task that started each: kept in
/// memory, and in [`ROUTES_FILE`] so they outlive a restart.
#[derive(Debug)]
pub(crate) struct Routes {
    /// The file.
    path: PathBuf,
    /// The routes, read from the file when the project opened.
    held: Mutex<BTreeMap<String, Route>>,
}

impl Routes {
    /// The routes of the project at `root`; none when the file is missing
    /// or can't be read.
    pub(crate) fn new(root: &Path) -> Self {
        let path = root.join(MARKER_DIR).join(ROUTES_FILE);
        let held = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            path,
            held: Mutex::new(held),
        }
    }

    /// The routes, locked.
    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, Route>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keep `held` in the file. One that can't be written is said in the
    /// log: the routes still go on in memory until the app closes.
    fn save(&self, held: &BTreeMap<String, Route>) {
        let saved = serde_json::to_vec_pretty(held)
            .map_err(std::io::Error::other)
            .and_then(|text| write_atomic(&self.path, &text));
        if let Err(error) = saved {
            tracing::warn!(%error, "the panel requests waiting on kinds couldn't be kept");
        }
    }

    /// Keep `route`, over the one it replaces.
    pub(crate) fn put(&self, route: Route) {
        let mut held = self.lock();
        held.insert(route.first.0.clone(), route);
        self.save(&held);
    }

    /// Keep the route `launch` starts, holding the routes while it starts
    /// its step's task: that task's end, however soon, finds it kept.
    pub(crate) fn start(
        &self,
        launch: impl FnOnce() -> Result<Route, String>,
    ) -> Result<Route, String> {
        let mut held = self.lock();
        let route = launch()?;
        held.insert(route.first.0.clone(), route.clone());
        self.save(&held);
        Ok(route)
    }

    /// Forget the route started by `first`: it ended.
    pub(crate) fn end(&self, first: &TaskId) {
        let mut held = self.lock();
        if held.remove(&first.0).is_some() {
            self.save(&held);
        }
    }

    /// The route whose step waits on `task`.
    pub(crate) fn of_task(&self, task: &TaskId) -> Option<Route> {
        let held = self.lock();
        let route = held.values().find(|route| route.step.task() == Some(task));
        route.cloned()
    }

    /// Whether `question` asks to add a route's kinds.
    pub(crate) fn asks(&self, question: &QuestionId) -> bool {
        self.lock()
            .values()
            .any(|route| asked_by(route, question).is_some())
    }

    /// The route `question` asks about, taken out with its kinds: it is
    /// answered once.
    pub(crate) fn take_asked(&self, question: &QuestionId) -> Option<(Route, Vec<ProposedKind>)> {
        let mut held = self.lock();
        let found = held.iter().find_map(|(key, route)| {
            asked_by(route, question).map(|kinds| (key.clone(), kinds.to_vec()))
        });
        let (key, kinds) = found?;
        let route = held.remove(&key)?;
        self.save(&held);
        Some((route, kinds))
    }
}

/// The kinds `route` asks the user to add, when `question` asks it.
fn asked_by<'a>(route: &'a Route, question: &QuestionId) -> Option<&'a [ProposedKind]> {
    match &route.step {
        Step::Asked {
            question: asked,
            kinds,
        } if asked == question => Some(kinds),
        _ => None,
    }
}

impl Service {
    /// The routes under way.
    pub(crate) fn kind_routes(&self) -> &Routes {
        &self.panels.routes
    }

    /// The task `record` ended, its result posted as the card of the
    /// Project Agent's dispatch when `asked`: a route's step moves on, and
    /// a panel request the Project Agent dispatched that found kinds
    /// missing starts a route.
    pub(crate) fn route_ended(self: &Arc<Self>, record: &TaskRecord, asked: bool) {
        match self.kind_routes().of_task(&record.id) {
            Some(route) => match &route.step {
                Step::Designing { .. } => self.kinds_designed(route, record),
                _ => self.route_resumed(route, record),
            },
            None if asked => self.start_route(record),
            None => {}
        }
    }

    /// What the panel designer's task `record` found missing, when it
    /// failed for want of kinds.
    fn missing_kinds(&self, record: &TaskRecord) -> Option<NoPlan> {
        let failed = matches!(record.status, TaskStatus::Failed { .. });
        if record.specialist != PANEL_DESIGNER || !failed {
            return None;
        }
        let said = crate::context_mcp::no_plan_of(&self.project.root, &record.id.0)?;
        (!said.missing_kinds.is_empty()).then_some(said)
    }

    /// The panel task `record` found kinds missing: have the model designer
    /// design them, and say the panel waits on them.
    fn start_route(self: &Arc<Self>, record: &TaskRecord) {
        let (Some(said), Some(home)) = (self.missing_kinds(record), &record.conversation) else {
            return;
        };
        let request =
            crate::context::latest_requests(&conversation(&mut self.state(), home).records);
        let kinds = kinds_words(&said.missing_kinds);
        let route = Route {
            first: record.id.clone(),
            conversation: home.clone(),
            args: DispatchArgs {
                constraints: record.constraints.clone(),
                ..setup_args(PANEL_DESIGNER, &record.title, record.instructions.clone())
            },
            request,
            missing: said.missing_kinds.clone(),
            tried: vec![format!(
                "The panel designer planned no panel: the project has no {kinds}. {}",
                said.why.trim()
            )],
            step: Step::Designing {
                task: record.id.clone(),
            },
        };
        let draft = route.clone();
        let started = self.kind_routes().start(|| {
            let task = self.design_kinds(&route, &said)?;
            Ok(Route {
                step: Step::Designing { task },
                ..route
            })
        });
        let Err(why) = started else {
            let it = if said.missing_kinds.len() == 1 {
                "it"
            } else {
                "them"
            };
            let text = format!(
                "The panel \"{}\" is waiting on new kinds: the project has no {kinds}. The model \
                 designer is designing {it} first; once you add {it}, the panel designer runs \
                 again on this request.",
                record.title
            );
            let mut waiting = record.clone();
            let result = waiting.result.get_or_insert_with(Default::default);
            result.notes.push(text.clone());
            self.save_and_show(&waiting);
            return self.route_notice(home, text, NoticeTone::Warning);
        };
        self.route_stopped(draft, format!("the model designer couldn't start: {why}"));
    }

    /// Start the model designer on `route`'s missing kinds, which the plan
    /// stage said were missing as `said`.
    fn design_kinds(self: &Arc<Self>, route: &Route, said: &NoPlan) -> Result<TaskId, String> {
        if !self.designs_models() {
            return Err(NO_MODEL_DESIGNER.to_string());
        }
        let definition = self.catalog.model_designer.clone();
        let kinds = kinds_words(&route.missing);
        let title = format!("Design the {kinds} for \"{}\"", route.args.title);
        let args = setup_args(&definition.id, &title, ADD_KINDS_TASK.to_string());
        let sketch: Vec<serde_json::Value> = route
            .missing
            .iter()
            .map(|kind| json!({"id": kind, "name": named(kind), "description": ""}))
            .collect();
        let mut contracts = panel_spec::contract::schemas();
        contracts["limits"] = self.known_limits();
        let request = format!(
            "A panel was asked for: \"{}\"\n{}\n\nThe user's words:\n{}\n\nThe panel designer \
             couldn't plan it: the project has no {kinds}. {}\n\nThe project's kinds, which \
             stay as they are:\n{}",
            route.args.title,
            route.args.task,
            route.request,
            said.why.trim(),
            self.kinds_text()
        );
        let context = vec![
            ("request".to_string(), request),
            ("sketch".to_string(), json!(sketch).to_string()),
            ("contracts".to_string(), contracts.to_string()),
        ];
        self.launch_step(route, args, definition, context)
    }

    /// Start `definition` on `args` for `route`, in its conversation, as
    /// the Project Agent's dispatch does: its card is its result.
    fn launch_step(
        self: &Arc<Self>,
        route: &Route,
        args: DispatchArgs,
        definition: SpecialistDefinition,
        mut context: Vec<(String, String)>,
    ) -> Result<TaskId, String> {
        if let Some(problem) = self.run_problem() {
            return Err(problem);
        }
        let project = crate::context::project_block(self.manifest().as_ref(), &self.project.name);
        context.push(("project".to_string(), project));
        self.launch_task(Launch {
            args,
            definition,
            conversation: route.conversation.clone(),
            caller: Some(Caller {
                conversation: route.conversation.clone(),
                call: format!("kinds-{}", route.first.0),
                after: After::Report,
            }),
            scout: None,
            context,
            allow: Vec::new(),
            filing: false,
            resolving: None,
        })
    }

    /// The model designer's task `record` for `route` ended: ask the user
    /// to add the kinds it designed, once they are approved and check
    /// beside the project's; otherwise stop, saying why.
    fn kinds_designed(self: &Arc<Self>, mut route: Route, record: &TaskRecord) {
        let Some(designed) = answer::<ModelDesigned>(record) else {
            let ended = crate::context::status_label(&record.status);
            route.tried.push(format!(
                "The model designer was asked to design them, and handed back no kinds ({ended})."
            ));
            return self.route_stopped(route, "the model designer didn't design the kinds".into());
        };
        let mut problems = finding_lines(&designed.findings);
        let approved = designed.verdict == ModelVerdict::Approve;
        if approved {
            let kept = self.store.load_kinds().unwrap_or_default();
            let ceilings = self.ceilings();
            let ceiling = |kind: &KindDef, slot: &PartSlot| ceiling_of(&ceilings, kind, slot);
            problems.extend(model_problems_beside(&kept, &designed.kinds, &ceiling).1);
        }
        if designed.kinds.is_empty() {
            problems.push("no kind was designed".to_string());
        }
        let named = kind_names(&designed.kinds);
        if !approved || !problems.is_empty() {
            route.tried.push(format!(
                "The model designer designed {named}, but they weren't approved:\n  - {}",
                problems.join("\n  - ")
            ));
            return self.route_stopped(route, "the model designer's kinds weren't approved".into());
        }
        route.tried.push(format!(
            "The model designer designed {named}, and its review approved them."
        ));
        let question = kinds_question(&route.args.title, &designed.kinds);
        let home = route.conversation.clone();
        // Kept before it is asked, so its answer always finds it.
        self.kind_routes().put(Route {
            step: Step::Asked {
                question: question.id.clone(),
                kinds: designed.kinds,
            },
            ..route
        });
        let message = new_message(Role::Agent, MessageContent::Question(question));
        let mut state = self.state();
        match state.conversations.get_mut(&home) {
            Some(open) => self.post_message(&home, open, message),
            // Not open since a restart: it is there when it opens.
            None => self.save_record(&home, &TranscriptRecord::Message { message }),
        }
    }

    /// The user answered the question `asked` in `id` about a route's
    /// kinds with its option `index`, `choice` in words: add them and run
    /// the panel designer again, or stop with the report.
    pub(crate) fn kinds_answered(
        self: &Arc<Self>,
        id: &ConversationId,
        asked: &Question,
        index: usize,
        choice: &str,
    ) {
        let Some((mut route, kinds)) = self.kind_routes().take_asked(&asked.id) else {
            return;
        };
        if index == 0 {
            self.decided(id, asked, choice, DecisionStatus::Accepted);
            // Saving the kinds and starting the designer run git: not on
            // the dispatcher.
            return self.spawn(Box::new(move |service| {
                service.kinds_accepted(route, &kinds);
            }));
        }
        self.decided(id, asked, choice, DecisionStatus::Rejected);
        let named = kind_names(&kinds);
        route.tried.push(format!(
            "You were asked to add {named}, and chose \"{choice}\"."
        ));
        self.route_stopped(route, "you chose not to add the kinds".into());
    }

    /// The user added `kinds` for `route`: save them, and run the panel
    /// designer again on the request.
    fn kinds_accepted(self: &Arc<Self>, mut route: Route, kinds: &[ProposedKind]) {
        let named = kind_names(kinds);
        if let Err(error) = self.save_kinds(kinds, false) {
            route.tried.push(format!(
                "You added {named}, and they couldn't be saved: {error}"
            ));
            return self.route_stopped(route, "the kinds couldn't be saved".into());
        }
        route
            .tried
            .push(format!("You added {named} to the project."));
        let draft = route.clone();
        let resumed = self.kind_routes().start(|| {
            let task = self.resume_panels(&route)?;
            Ok(Route {
                step: Step::Resumed { task },
                ..route
            })
        });
        match resumed {
            Ok(route) => {
                let text = format!(
                    "Added {named}. The panel \"{}\" resumed: the panel designer is running \
                     again on the request.",
                    route.args.title
                );
                self.route_notice(&route.conversation, text, NoticeTone::Success);
            }
            Err(why) => {
                let why = format!("the panel designer couldn't start again: {why}");
                self.route_stopped(draft, why);
            }
        }
    }

    /// Start the panel designer again on `route`'s request.
    fn resume_panels(self: &Arc<Self>, route: &Route) -> Result<TaskId, String> {
        let designer = self.catalog.specialist(PANEL_DESIGNER).cloned();
        let definition = designer.ok_or(NO_DESIGNER.to_string())?;
        let args = DispatchArgs {
            title: format!("{}{RESUMED}", route.args.title),
            ..route.args.clone()
        };
        let context = vec![("request".to_string(), route.request.clone())];
        self.launch_step(route, args, definition, context)
    }

    /// The panel designer's second task `record` for `route` ended: the
    /// route is over, with a report when it still found kinds missing.
    /// Otherwise its card says what it added.
    fn route_resumed(self: &Arc<Self>, mut route: Route, record: &TaskRecord) {
        self.kind_routes().end(&route.first);
        let Some(said) = self.missing_kinds(record) else {
            return;
        };
        route.tried.push(format!(
            "The panel designer ran again with them, and still found no {}. {}",
            kinds_words(&said.missing_kinds),
            said.why.trim()
        ));
        let why = "the panel designer still found kinds missing once they were added";
        self.route_stopped(route, why.into());
    }

    /// Post `text` in the conversation `id`, with `tone`.
    fn route_notice(&self, id: &ConversationId, text: String, tone: NoticeTone) {
        let mut state = self.state();
        let content = MessageContent::Notice { text, tone };
        self.post(id, conversation(&mut state, id), Role::System, content);
    }

    /// `route` stopped, for `why`: it ends, and whoever asked gets one
    /// report of what was asked, what was tried and why it stopped, which
    /// the Project Agent takes up; with its conversation closed, the user
    /// hears.
    fn route_stopped(self: &Arc<Self>, route: Route, why: String) {
        self.kind_routes().end(&route.first);
        let text = report_text(&route, &why);
        if !self.post_report(&route.conversation, REPORT_LEAD, &text) {
            self.warn(text.lines().next().unwrap_or_default().to_string());
        }
    }
}

/// The report on `route`, stopped for `why`.
pub(crate) fn report_text(route: &Route, why: &str) -> String {
    let tried: Vec<String> = route.tried.iter().map(|line| format!("- {line}")).collect();
    format!(
        "The panel \"{}\" wasn't made: {why}. Nothing more runs for it on its own.\n\nAsked: \
         {}\n\nTried, once:\n{}\n\nTo go on, change the request, or say which kinds the project \
         should keep, and ask again.",
        route.args.title,
        route.args.task.trim(),
        tried.join("\n")
    )
}

/// The question that asks to add `kinds` for the panel `title`.
pub(crate) fn kinds_question(title: &str, kinds: &[ProposedKind]) -> Question {
    let these = if kinds.len() == 1 {
        "this kind"
    } else {
        "these kinds"
    };
    let lines: Vec<String> = kinds.iter().map(kind_line).collect();
    Question {
        id: QuestionId::generate(),
        prompt: format!(
            "Add {these} to the project, so the panel designer can make \"{title}\"?\n\n{}",
            lines.join("\n")
        ),
        options: vec![
            QuestionOption {
                label: ADD_THEM.to_string(),
                description: "Save them with the project's kinds, then run the panel designer \
                              again on your request."
                    .to_string(),
            },
            QuestionOption {
                label: NOT_NOW.to_string(),
                description: "Don't add them: the panel request stops here, with a report of \
                              what was tried."
                    .to_string(),
            },
        ],
        recommended: Some(0),
        allow_free_text: false,
        long_answer: false,
        door: Door::OneWay,
        category: DecisionCategory::Data,
        impact: Impact::High,
    }
}

/// `kind` in a line: its name, id and description, then its fields, its
/// parts with their contracts, and its links.
fn kind_line(kind: &ProposedKind) -> String {
    let mut line = format!("- {} ({})", kind.name, kind.id);
    let description = kind.description.trim();
    if !description.is_empty() {
        line.push_str(&format!(": {description}"));
    }
    let fields: Vec<&str> = kind
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    let parts: Vec<String> = kind
        .parts
        .iter()
        .map(|part| match part.contract.trim() {
            "" => part.name.clone(),
            contract => format!("{} ({contract})", part.name),
        })
        .collect();
    let links: Vec<String> = kind
        .refs
        .iter()
        .map(|link| format!("{} to {}", link.name, link.kind))
        .collect();
    for (what, listed) in [("fields", fields.join(", ")), ("parts", parts.join(", "))] {
        if !listed.is_empty() {
            line.push_str(&format!("; {what}: {listed}"));
        }
    }
    if !links.is_empty() {
        line.push_str(&format!("; links: {}", links.join(", ")));
    }
    line
}

/// The kinds `missing` in a phrase: "level kind", "level and tileset
/// kinds".
pub(crate) fn kinds_words(missing: &[String]) -> String {
    let kinds: Vec<&str> = missing.iter().map(String::as_str).collect();
    let what = if kinds.len() == 1 { "kind" } else { "kinds" };
    format!("{} {what}", join(&kinds))
}

/// `kinds` by name, in a phrase: "the Level kind", "the Level and Tile
/// set kinds", or "no kind".
fn kind_names(kinds: &[ProposedKind]) -> String {
    let names: Vec<&str> = kinds.iter().map(|kind| kind.name.as_str()).collect();
    match names.as_slice() {
        [] => "no kind".to_string(),
        [one] => format!("the {one} kind"),
        names => format!("the {} kinds", join(names)),
    }
}

/// A name for the kind `id`: its first letter capitalised, its dashes and
/// underscores spaces.
fn named(id: &str) -> String {
    let words = id.replace(['-', '_'], " ");
    let mut chars = words.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;
