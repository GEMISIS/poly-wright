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
//!   design -->|approved, every missing id, checked beside the project's kinds| ask["The user is asked to add them"]
//!   design -->|failed, not approved, refused or other ids| report["One report to the asker"]
//!   ask -->|Add them| check["Checked again beside the project's kinds as they are now"]
//!   check -->|new, and they check| save["The kinds are saved"]
//!   check -->|the project has them now| again
//!   check -->|taken another way, or no longer check| report
//!   save --> again["Panel designer runs again on the request as it was made"]
//!   save -->|couldn't be saved| report
//!   ask -->|Not now| report
//!   again -->|still missing kinds| report
//!   again -->|planned| card["Its card says what it added"]
//! ```
//!
//! The user's panel request is the gesture that starts a route: it is noted
//! when the Project Agent dispatches it, with the user's words then
//! ([`Dispatched`]), and a panel task picked up after a restart, one setting
//! up started, or the second run never starts one. After a route ends in a
//! conversation, another starts there only once the user has written again,
//! so the Project Agent taking up a report can't start one on its own. The
//! kinds are a change to the data model, a one-way door the decision policy
//! always asks about
//! ([`polywright_core::decision::DecisionCategory::always_one_way`]), so
//! the user is asked under every autonomy level, and a kind the project
//! keeps is never replaced.
//!
//! Each route is kept in [`ROUTES_FILE`] by the panel task that started it,
//! with the step it is at. Each step is kept before its task starts, and a
//! step moves on only when its own task ends or the user answers its
//! question, each taken once, so a restart neither loses a route nor runs a
//! step again; a route a restart finds cut short between its steps
//! (answered, or a task starting) launches nothing and is reported. Every
//! stop ends in one report, posted where the request was made (or kept in
//! its transcript while it is closed), which the Project Agent takes up:
//! what was asked, what was tried, and why it stopped. Nothing is retried.

use std::sync::Arc;

use polywright_backend::SpecialistDefinition;
use polywright_backend::tools::{DispatchArgs, ModelDesigned, ModelVerdict, ProposedKind};
use polywright_core::capability::limits::ceiling_of;
use polywright_core::conversation::{MessageContent, NoticeTone, Question, Role};
use polywright_core::decision::DecisionStatus;
use polywright_core::kind::{KindDef, PartSlot};
use polywright_core::store::TranscriptRecord;
use polywright_core::task::{TaskRecord, TaskStatus};
use polywright_core::{ConversationId, TaskId};
use serde_json::json;

use crate::context_mcp::NoPlan;
use crate::conversation::new_message;
use crate::generate::NO_DESIGNER;
use crate::model_design::finding_lines;
use crate::panels::PANEL_DESIGNER;
use crate::service::Service;
use crate::setup_flow::{answer, setup_args};
use crate::starting::model_problems_beside;
use crate::tasks::{After, Caller, Launch};
use crate::turn::conversation;

mod routes;
mod words;

pub(crate) use routes::{Dispatched, Route, Routes, Step};
pub(crate) use words::*;

/// Where the routes under way are kept, relative to `.polywright/`.
pub(crate) const ROUTES_FILE: &str = "local/kinds_first.json";

/// What the model designer is asked when it adds kinds to a project.
pub(crate) const ADD_KINDS_TASK: &str = "Add to this project's model the kinds a panel request \
    needs and the project lacks: `sketch` names them, and `request` says what was asked and \
    lists the project's kinds. Design only those new kinds, each with exactly the id `sketch` \
    gives it: every part's contract and complete spec, their fields, and their links, to each \
    other or to the project's kinds by id. Your model lists only the new kinds: the project's \
    kinds stay as they are, and check_model checks yours beside them. Then review them against \
    the request, and hand them back once they are approved.";

/// Why a route can't start when the build has no model designer.
pub(crate) const NO_MODEL_DESIGNER: &str = "There is no model designer in this build.";

/// How the Project Agent is told of a route's report.
pub(crate) const REPORT_LEAD: &str = "[PolyWright] A panel request needed kinds the project \
    lacks, and carrying it on through the model designer has stopped. Don't dispatch the panel \
    designer for this panel again unless the user asks you to.";

/// The option that adds the kinds.
pub(crate) const ADD_THEM: &str = "Add them";

/// The option that declines them.
pub(crate) const NOT_NOW: &str = "Not now";

/// What a resumed panel task's request says before the ids of the kinds
/// added for it.
pub(crate) const ADDED_FOR_IT: &str =
    "The kinds added to the project for this request, to bind by exactly these ids:";

/// What a resumed panel task's title ends with.
pub(crate) const RESUMED: &str = " (resumed)";

impl Service {
    /// The routes under way.
    pub(crate) fn kind_routes(&self) -> &Routes {
        &self.panels.routes
    }

    /// The task `record` ended, its result going where `after` says: the
    /// step of a route that waits on it moves on, and a panel request the
    /// Project Agent dispatched that found kinds missing starts a route.
    pub(crate) fn route_ended(self: &Arc<Self>, record: &TaskRecord, after: Option<&After>) {
        let routes = self.kind_routes();
        let dispatched = routes.take_dispatched(&record.id);
        let first = match after {
            Some(After::Kinds(first)) => Some(first),
            _ => None,
        };
        match (routes.waiting_on(first, &record.id), dispatched) {
            (Some(route), _) => match &route.step {
                Step::Designing { .. } => self.kinds_designed(route, record),
                _ => self.route_resumed(route, record),
            },
            (None, Some(dispatched)) => self.start_route(record, dispatched),
            (None, None) => {}
        }
    }

    /// Whether the panel designer's task `record`, as it ended, carries its
    /// request on through the model designer when [`Service::route_ended`]
    /// runs: the Project Agent dispatched it this session, it failed for
    /// want of kinds, and a route may start in its conversation. The route
    /// then speaks for that failure, starting or with its report.
    pub(crate) fn routes_on(&self, record: &TaskRecord) -> bool {
        let home = self.kind_routes().dispatched_home(&record.id);
        let home = home.filter(|_| self.missing_kinds(record).is_some());
        home.is_some_and(|home| self.kind_routes().may_start(&home, self.said_in(&home)))
    }

    /// What the panel designer's task `record` found missing, when it
    /// failed for want of kinds, each read as a kind id. Not when it named
    /// one that reads as none: nothing can be designed from it.
    fn missing_kinds(&self, record: &TaskRecord) -> Option<NoPlan> {
        let failed = matches!(record.status, TaskStatus::Failed { .. });
        if record.specialist != PANEL_DESIGNER || !failed {
            return None;
        }
        let said = crate::context_mcp::no_plan_of(&self.project.root, &record.id.0)?;
        (!said.missing_kinds.is_empty() && said.unread.is_empty()).then_some(said)
    }

    /// Whether the panel designer's task `record`, gathered as `gathered`,
    /// hands its request on to the model designer when it ends: it added no
    /// panel, its plan found kinds missing, each read as an id, the Project
    /// Agent dispatched it on the user's request, and a route may start in
    /// that conversation, with a model designer to run.
    pub(crate) fn hands_on(&self, record: &TaskRecord, gathered: &crate::panels::Gathered) -> bool {
        let said = gathered.no_plan.as_ref();
        let missing =
            said.is_some_and(|said| !said.missing_kinds.is_empty() && said.unread.is_empty());
        let home = self.kind_routes().dispatched_home(&record.id);
        let may = home.is_some_and(|home| self.kind_routes().may_start(&home, self.said_in(&home)));
        gathered.added.is_empty() && missing && may && self.designs_models()
    }

    /// How many messages the user has sent in the conversation `id`.
    fn said_in(&self, id: &ConversationId) -> usize {
        let open = self
            .state()
            .conversations
            .get(id)
            .map(|c| c.records.clone());
        let records = open.unwrap_or_else(|| self.store.load_transcript(id).unwrap_or_default());
        let messages = crate::context::messages(&records);
        messages.iter().filter(|m| m.role == Role::User).count()
    }

    /// The panel task `record`, the request `dispatched`, found kinds
    /// missing: have the model designer design them, and say the panel
    /// waits on them. Not when a route ended in its conversation since the
    /// user last wrote there.
    fn start_route(self: &Arc<Self>, record: &TaskRecord, dispatched: Dispatched) {
        let Some(said) = self.missing_kinds(record) else {
            return;
        };
        let home = dispatched.conversation.clone();
        if !self.kind_routes().may_start(&home, self.said_in(&home)) {
            return;
        }
        let kinds = kinds_words(&said.missing_kinds);
        let route = Route {
            first: record.id.clone(),
            conversation: home.clone(),
            args: dispatched.args,
            request: dispatched.request.latest,
            earlier: dispatched.request.earlier,
            missing: said.missing_kinds.clone(),
            tried: vec![format!(
                "The panel designer planned no panel: the project has no {kinds}. {}",
                said.why.trim()
            )],
            step: Step::Designing { task: None },
        };
        // Kept before its task starts, so the task's end always finds it.
        self.kind_routes().put(route.clone());
        let task = match self.design_kinds(&route, &said) {
            Ok(task) => task,
            Err(why) => {
                let why = format!("the model designer couldn't start: {why}");
                return self.route_stopped(route, why);
            }
        };
        self.kind_routes().started(&route.first, &task);
        let text = format!(
            "The panel \"{}\" is waiting on new kinds: the project has no {kinds}. The model \
             designer is designing the {kinds} first; once you add them, the panel designer \
             runs again on this request.",
            record.title
        );
        let mut waiting = record.clone();
        let result = waiting.result.get_or_insert_with(Default::default);
        result.notes.push(text.clone());
        self.save_and_show(&waiting);
        self.route_notice(&home, text, NoticeTone::Warning);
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
        let project = crate::context::project_block(self.manifest().as_ref(), &self.project.name);
        let context = vec![
            ("project".to_string(), project),
            ("request".to_string(), request),
            ("sketch".to_string(), json!(sketch).to_string()),
            ("contracts".to_string(), contracts.to_string()),
        ];
        self.launch_step(route, args, definition, context)
    }

    /// Start `definition` on `args` with `context` for `route`, in its
    /// conversation, as the Project Agent's dispatch does: its card is its
    /// result, and its end is the route's ([`After::Kinds`]).
    fn launch_step(
        self: &Arc<Self>,
        route: &Route,
        args: DispatchArgs,
        definition: SpecialistDefinition,
        context: Vec<(String, String)>,
    ) -> Result<TaskId, String> {
        if let Some(problem) = self.run_problem() {
            return Err(problem);
        }
        self.launch_task(Launch {
            args,
            definition,
            conversation: route.conversation.clone(),
            caller: Some(Caller {
                conversation: route.conversation.clone(),
                call: format!("kinds-{}", route.first.0),
                after: After::Kinds(route.first.clone()),
            }),
            scout: None,
            context,
            allow: Vec::new(),
            filing: false,
            resolving: None,
        })
    }

    /// The model designer's task `record` for `route` ended: ask the user
    /// to add the kinds it designed, once they are approved, are each kind
    /// that was missing, and check beside the project's; otherwise stop,
    /// saying why.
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
            problems.extend(self.problems_beside(&kept, &designed.kinds));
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
        let ids: Vec<&str> = designed.kinds.iter().map(|kind| kind.id.trim()).collect();
        // The model designer owns naming: `enemies` asked for is `enemy`
        // designed ([`matched`]).
        let (pairs, lacking) = matched(&route.missing, &ids);
        if !lacking.is_empty() {
            route.tried.push(format!(
                "The model designer designed {named} ({}), and none of them is the {} the panel \
                 needs.",
                ids.join(", "),
                kinds_words(&lacking)
            ));
            let why = "the model designer's kinds aren't the ones that were missing";
            return self.route_stopped(route, why.into());
        }
        route.tried.push(format!(
            "The model designer designed {named}, and its review approved them."
        ));
        let renamed: Vec<(String, String)> = pairs
            .iter()
            .filter(|(asked, made)| asked != made)
            .cloned()
            .collect();
        // From here on the route carries the designed ids, each once.
        let mut seen = std::collections::BTreeSet::new();
        route.missing = pairs
            .into_iter()
            .map(|(_, made)| made)
            .filter(|made| seen.insert(made.clone()))
            .collect();
        let question = kinds_question(&route.args.title, &designed.kinds, &renamed);
        let home = route.conversation.clone();
        // Kept before it is asked, so its answer always finds it.
        self.kind_routes().put(Route {
            step: Step::Asked {
                question: question.id.clone(),
                kinds: designed.kinds,
            },
            ..route
        });
        self.post_or_keep(
            &home,
            new_message(Role::Agent, MessageContent::Question(question)),
        );
    }

    /// What is wrong with `kinds` beside the project's `kept` kinds.
    fn problems_beside(&self, kept: &[KindDef], kinds: &[ProposedKind]) -> Vec<String> {
        let ceilings = self.ceilings();
        let ceiling = |kind: &KindDef, slot: &PartSlot| ceiling_of(&ceilings, kind, slot);
        model_problems_beside(kept, kinds, &ceiling).1
    }

    /// Post `message` in the conversation `home`, or, while it is closed,
    /// keep it in its transcript, where it shows when it opens.
    fn post_or_keep(&self, home: &ConversationId, message: polywright_core::conversation::Message) {
        let mut state = self.state();
        match state.conversations.get_mut(home) {
            Some(open) => self.post_message(home, open, message),
            None => self.save_record(home, &TranscriptRecord::Message { message }),
        }
    }

    /// The user answered the question `asked` in `id` about a route's
    /// kinds with its option `index`, `choice` in words: add them and run
    /// the panel designer again, or stop with the report. The route is
    /// kept as answered until then.
    pub(crate) fn kinds_answered(
        self: &Arc<Self>,
        id: &ConversationId,
        asked: &Question,
        index: usize,
        choice: &str,
    ) {
        let Some((mut route, kinds)) = self.kind_routes().answered(&asked.id) else {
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

    /// The user added `kinds` for `route`: check them again beside the
    /// project's kinds as they are now and save them, never replacing one
    /// it keeps, then run the panel designer again on the request. When the
    /// project keeps one of them already, nothing is saved: the request
    /// goes on when its kinds cover every one that was missing, and stops
    /// otherwise.
    fn kinds_accepted(self: &Arc<Self>, mut route: Route, kinds: &[ProposedKind]) {
        let named = kind_names(kinds);
        let kept = self.store.load_kinds().unwrap_or_default();
        let keeps = |id: &str| kept.iter().any(|kind| kind.id.as_str() == id);
        let there: Vec<String> = kinds
            .iter()
            .map(|kind| kind.id.trim().to_string())
            .filter(|id| keeps(id))
            .collect();
        if !there.is_empty() {
            let there = kinds_words(&there);
            if !route.missing.iter().all(|missing| keeps(missing)) {
                route.tried.push(format!(
                    "You added {named}, but the project keeps the {there} already, made another \
                     way, and not every kind that was missing: nothing was saved or replaced."
                ));
                let why = "the project's kinds changed since they were designed";
                return self.route_stopped(route, why.into());
            }
            route.tried.push(format!(
                "You added {named}; the project keeps the {there} already, so nothing was saved \
                 or replaced."
            ));
        } else {
            let problems = self.problems_beside(&kept, kinds);
            if !problems.is_empty() {
                route.tried.push(format!(
                    "You added {named}, but they no longer check beside the project's kinds:\n  \
                     - {}",
                    problems.join("\n  - ")
                ));
                let why = "the project's kinds changed since they were designed";
                return self.route_stopped(route, why.into());
            }
            if let Err(error) = self.save_kinds(kinds, false) {
                route.tried.push(format!(
                    "You added {named}, and they couldn't be saved: {error}"
                ));
                return self.route_stopped(route, "the kinds couldn't be saved".into());
            }
            route
                .tried
                .push(format!("You added {named} to the project."));
            let scouting = crate::limit_scout::Scouting::design(kinds);
            self.scout_limits(&route.conversation, scouting);
        }
        let route = Route {
            step: Step::Resumed { task: None },
            ..route
        };
        // Kept before its task starts, so the task's end always finds it.
        self.kind_routes().put(route.clone());
        let task = match self.resume_panels(&route, kinds) {
            Ok(task) => task,
            Err(why) => {
                let why = format!("the panel designer couldn't start again: {why}");
                return self.route_stopped(route, why);
            }
        };
        self.kind_routes().started(&route.first, &task);
        let text = format!(
            "Added {named}. The panel \"{}\" resumed: the panel designer is running again on the \
             request.",
            route.args.title
        );
        self.route_notice(&route.conversation, text, NoticeTone::Success);
    }

    /// Start the panel designer again on `route`'s request as the Project
    /// Agent dispatched it, told the ids of the `kinds` added for it to bind
    /// by, held to the same checks: its items are there, and it can run.
    fn resume_panels(
        self: &Arc<Self>,
        route: &Route,
        kinds: &[ProposedKind],
    ) -> Result<TaskId, String> {
        let designer = self.catalog.specialist(PANEL_DESIGNER).cloned();
        let definition = designer.ok_or(NO_DESIGNER.to_string())?;
        let args = DispatchArgs {
            title: format!("{}{RESUMED}", route.args.title),
            ..route.args.clone()
        };
        if let Some(problem) = self.items_problem(&args) {
            return Err(problem);
        }
        let ids: Vec<&str> = kinds.iter().map(|kind| kind.id.trim()).collect();
        // The kinds' line belongs to the request, before any earlier words.
        let words = crate::context::Requests {
            latest: route.request.clone(),
            earlier: route.earlier.clone(),
        };
        let request = format!("{}\n\n{ADDED_FOR_IT} {}.", route.request, ids.join(", "));
        let context = self.call_context(&args, words.around(&request));
        self.launch_step(route, args, definition, context)
    }

    /// The panel designer's second task `record` for `route` ended: the
    /// route is over, with a report when it still found kinds missing.
    /// Otherwise its card says what it added.
    fn route_resumed(self: &Arc<Self>, mut route: Route, record: &TaskRecord) {
        let Some(said) = self.missing_kinds(record) else {
            return self
                .kind_routes()
                .end(&route, self.said_in(&route.conversation));
        };
        route.tried.push(format!(
            "The panel designer ran again with them, and still found no {}. {}",
            kinds_words(&said.missing_kinds),
            said.why.trim()
        ));
        let why = "the panel designer still found kinds missing once they were added";
        self.route_stopped(route, why.into());
    }

    /// Report each route a restart found cut short between its steps: none
    /// launches anything by itself, and the user can ask again.
    pub(crate) fn routes_interrupted(self: &Arc<Self>) {
        for mut route in self.kind_routes().interrupted() {
            let why = match &route.step {
                Step::Accepted { kinds } => {
                    let kept = self.store.load_kinds().unwrap_or_default();
                    let saved = kinds
                        .iter()
                        .all(|kind| kept.iter().any(|kept| kept.id.as_str() == kind.id.trim()));
                    let named = kind_names(kinds);
                    route.tried.push(match saved {
                        true => format!("You added {named}, and they were saved."),
                        false => format!("You added {named}; they weren't saved."),
                    });
                    "PolyWright closed before the panel designer ran again"
                }
                Step::Designing { .. } => "PolyWright closed while the model designer was starting",
                _ => "PolyWright closed while the panel designer was starting again",
            };
            self.route_stopped(route, why.to_string());
        }
    }

    /// Post `text` in the conversation `id`, with `tone`.
    fn route_notice(&self, id: &ConversationId, text: String, tone: NoticeTone) {
        let mut state = self.state();
        let content = MessageContent::Notice { text, tone };
        self.post(id, conversation(&mut state, id), Role::System, content);
    }

    /// `route` stopped, for `why`: it ends, and whoever asked gets one
    /// report of what was asked, what was tried and why it stopped, which
    /// the Project Agent takes up. With its conversation closed, the report
    /// waits in its transcript, and the user hears it stopped.
    fn route_stopped(self: &Arc<Self>, route: Route, why: String) {
        self.kind_routes()
            .end(&route, self.said_in(&route.conversation));
        let text = report_text(&route, &why);
        if self.post_report(&route.conversation, REPORT_LEAD, &text) {
            return;
        }
        let first = text.lines().next().unwrap_or_default().to_string();
        let content = MessageContent::Notice {
            text,
            tone: NoticeTone::Warning,
        };
        self.post_or_keep(&route.conversation, new_message(Role::System, content));
        self.warn(first);
    }
}

#[cfg(test)]
mod tests;
