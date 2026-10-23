//! Project specialists: from the Project Agent's `create_specialist` call to
//! a specialist saved in `.polywright/agents/`, and the Agents page's list.
//!
//! The agent creator runs as a task and answers with a
//! [`SpecialistDraft`] as JSON. PolyWright keeps its shell at "ask", holds
//! every stage to Meta's Muse Spark ([`model_problems`]: another model only
//! with the draft's stated `model_reason`, which the saved specialist
//! keeps), turns off the user's default model behind each stage
//! ([`no_stand_in`]), puts the model that handles its content first in every
//! stage's model list when one is set up, and checks the graph with the
//! backend (a dry run). A design that breaks the model rule is shown with
//! the problem, and can only be declined.
//! Saving it is a two-way door: the user's preferences may let the Project
//! Agent save a specialist that only reads, as a recorded assumption, but
//! one that can change files or run commands, or one the backend found
//! problems with, is always proposed to the user, who accepts or declines
//! it. The `create_specialist` call waits for that answer.

use std::sync::Arc;

use chrono::Utc;
use polywright_backend::SpecialistDefinition;
use polywright_backend::tools::{CreateSpecialistArgs, DispatchArgs};
use polywright_core::capability::{CapabilityStatus, ContentNeed, Direction, ModelRoute};
use polywright_core::conversation::NoticeTone;
use polywright_core::decision::{
    DecidedBy, DecisionCategory, DecisionRecord, DecisionStatus, Door, Impact,
};
use polywright_core::kind::{KindCatalog, KindRef};
use polywright_core::specialist::{AgentSummary, ProjectSpecialist};
use polywright_core::worker::{Event, NoticeLevel, Subject};
use polywright_core::{ConversationId, DecisionId, SpecialistProposalId};
use serde_json::{Value, json};

use crate::calls::agent_decision;
use crate::capabilities::catalog_text;
use crate::policy;
use crate::repair;
use crate::service::Service;
use crate::tasks::{After, Caller, Launch};
use crate::turn::{REVERT_BY_ASKING, STOPPED};

/// A design waiting for the user to accept or decline it.
#[derive(Debug, Clone)]
pub(crate) struct Proposed {
    /// The create_specialist call that waits, or the proposal that set the
    /// agent up.
    pub(crate) caller: Caller,
    /// What accepting it saves.
    pub(crate) specialist: ProjectSpecialist,
    /// Which model it routes to, in words for the Project Agent.
    pub(crate) routing: String,
}

/// The tools that change files or run commands.
pub(crate) const CHANGING_TOOLS: [&str; 4] = ["write_file", "edit_file", "shell", "bash"];

/// The tools a graph may never let run without asking.
pub(crate) const ASKING_TOOLS: [&str; 2] = ["shell", "bash"];

/// The most characters a project specialist's id may have.
pub(crate) const MAX_ID_CHARS: usize = 40;

/// What the Project Agent is told to do after a design it cannot use.
pub(crate) const RETRY: &str = "Call create_specialist again with a clearer purpose, or carry on with the specialists you have.";

/// The issue added when a specialist asked to only read can change things.
pub(crate) const NOT_READ_ONLY: &str =
    "It was asked to only read, but some of its stages can change files or run commands.";

/// What a command about a proposal that is no longer open is told.
pub(crate) const NO_PROPOSAL: &str = "That specialist is no longer waiting for an answer.";

/// Why a built-in specialist cannot be removed.
pub(crate) const BUILT_IN: &str = "Built-in specialists can't be removed.";

/// How a saved specialist is undone.
pub(crate) const REMOVE_IT: &str = "Remove it on the Agents page.";

/// The agent creator's input of the project's kinds.
pub(crate) const KINDS: &str = "kinds";

/// The agent creator's input of the models the user can reach.
pub(crate) const MODELS: &str = "models";

/// The agent creator's input of the models PolyWright picked for the
/// project's media, and the routing rules in effect, which it uses as they
/// are.
pub(crate) const RESOLVED_MODELS: &str = "resolved_models";

impl Service {
    /// create_specialist: run the agent creator as a task. Its design comes
    /// back to [`Service::designed`], and the call waits until the user has
    /// answered the proposal.
    pub(crate) fn create_specialist(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        args: CreateSpecialistArgs,
    ) -> Result<Option<String>, String> {
        if let Some(problem) = self.run_problem() {
            return Err(problem);
        }
        if self.stopped(id) {
            return Err(STOPPED.to_string());
        }
        let creator = self.catalog.agent_creator.clone();
        let task = DispatchArgs {
            specialist: creator.id.clone(),
            title: "Design a specialist".to_string(),
            task: creator_task(&args),
            constraints: Vec::new(),
            acceptance: Vec::new(),
            live_view: false,
            items: Vec::new(),
            target: None,
            new_panels: Vec::new(),
            focus: None,
            ambiguous: false,
            animation: None,
        };
        let after = After::Design(Box::new(args));
        self.begin_call(id, call, task, after, creator)
            .map(|_| None)
    }

    /// The agent creator's own inputs, for its launch: the project's kinds,
    /// and the models the user can reach with the user's provider order.
    pub(crate) fn creator_inputs(&self, launch: &mut Launch) {
        if launch.definition.id != self.catalog.agent_creator.id {
            return;
        }
        let models = match self.snapshot() {
            Ok(snapshot) => catalog_text(&snapshot),
            Err(problem) => problem,
        };
        launch.context.extend([
            (KINDS.to_string(), self.kinds_text()),
            (MODELS.to_string(), models),
            (RESOLVED_MODELS.to_string(), self.resolved_models()),
        ]);
    }

    /// Why `id` cannot name a new project specialist, if it cannot.
    pub(crate) fn id_problem(&self, id: &str) -> Option<String> {
        let shaped = !id.is_empty()
            && id.chars().count() <= MAX_ID_CHARS
            && id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if !shaped {
            return Some(format!(
                "its id \"{id}\" is not kebab-case of at most {MAX_ID_CHARS} characters."
            ));
        }
        let built_in = self
            .catalog
            .specialists
            .iter()
            .chain([&self.catalog.agent_creator, &self.catalog.provider_scout])
            .any(|known| known.id == id);
        built_in.then(|| format!("its id \"{id}\" is a built-in specialist's."))
    }

    /// Save the design as an assumption the preferences allow, or propose it
    /// to the user and wait.
    pub(crate) fn propose(
        self: &Arc<Self>,
        caller: &Caller,
        specialist: ProjectSpecialist,
        routing: String,
    ) {
        let id = &self.design_home(&self.state(), caller);
        let changes = !specialist.read_only;
        if policy::accept_specialist(&self.preferences(), changes) {
            if let Err(error) = self.store.save_specialist(&specialist) {
                let problem = format!("Could not save the new specialist: {error}");
                return self.answer_design(caller, problem, true);
            }
            let name = &specialist.name;
            let (kind, impact) = match changes {
                true => ("", Impact::High),
                false => ("read-only ", Impact::Low),
            };
            self.note_assumption(
                id,
                agent_decision(
                    id,
                    format!("Added the specialist \"{name}\""),
                    format!("Save the {kind}specialist \"{name}\" for this project"),
                    "The user's autonomy setting lets the Project Agent add it: it works in its \
                     own copy of the project, its changes land with undo, and it can be removed."
                        .to_string(),
                    (DecisionCategory::Code, impact),
                    REMOVE_IT.to_string(),
                ),
            );
            self.emit(Event::Agents(self.agent_summaries()));
            self.offer_panel_update();
            let output = saved(
                &specialist,
                &routing,
                "Saved it as an assumption, as the user's autonomy setting allows",
            );
            return self.answer_design(caller, output, false);
        }
        let proposal = SpecialistProposalId::generate();
        let proposed = Proposed {
            caller: caller.clone(),
            specialist: specialist.clone(),
            routing,
        };
        self.state().proposals.insert(proposal.clone(), proposed);
        // A design with problems never gets here: it goes back to the
        // agent creator, or the user is told it failed.
        self.emit(Event::SpecialistProposed {
            proposal,
            specialist,
            issues: Vec::new(),
        });
    }

    /// AcceptSpecialist: save the proposed specialist, list it, and tell the
    /// Project Agent its id.
    pub(crate) fn accept_specialist(self: &Arc<Self>, proposal: &SpecialistProposalId) {
        let subject = Subject::Specialist(proposal.clone());
        let Some(proposed) = self.state().proposals.get(proposal).cloned() else {
            return self.refuse_with(NoticeLevel::Warning, subject, NO_PROPOSAL.to_string());
        };
        let specialist = ProjectSpecialist {
            created_at: Utc::now(),
            ..proposed.specialist
        };
        if let Err(error) = self.store.save_specialist(&specialist) {
            let message = format!("Couldn't save the specialist: {error}");
            return self.refuse_with(NoticeLevel::Error, subject, message);
        }
        self.state().proposals.remove(proposal);
        let id = &self.design_home(&self.state(), &proposed.caller);
        self.answered_proposal(id, &specialist, DecisionStatus::Accepted);
        self.emit(Event::Agents(self.agent_summaries()));
        self.offer_panel_update();
        let output = saved(&specialist, &proposed.routing, "The user accepted it");
        self.answer_design(&proposed.caller, output, false);
    }

    /// DeclineSpecialist: drop the proposal and tell the Project Agent.
    pub(crate) fn decline_specialist(self: &Arc<Self>, proposal: &SpecialistProposalId) {
        let Some(proposed) = self.state().proposals.remove(proposal) else {
            let subject = Subject::Specialist(proposal.clone());
            return self.refuse_with(NoticeLevel::Warning, subject, NO_PROPOSAL.to_string());
        };
        let id = &self.design_home(&self.state(), &proposed.caller);
        let specialist = &proposed.specialist;
        self.answered_proposal(id, specialist, DecisionStatus::Rejected);
        let notice = format!(
            "You declined the {} agent, so it wasn't added. Work that needs it waits until you ask \
             the Project Agent for it again.",
            specialist.name
        );
        self.design_notice(&proposed.caller, notice, NoticeTone::Warning);
        let output = format!(
            "The user declined the specialist \"{}\", so it was not saved. Don't dispatch it; \
             ask what they want instead.",
            specialist.name
        );
        self.answer_design(&proposed.caller, output, false);
    }

    /// Record the user's answer to a proposed specialist.
    fn answered_proposal(
        &self,
        id: &ConversationId,
        specialist: &ProjectSpecialist,
        status: DecisionStatus,
    ) {
        let impact = if specialist.read_only {
            Impact::Low
        } else {
            Impact::High
        };
        let (choice, revert) = match status {
            DecisionStatus::Accepted => ("Save it for this project", REMOVE_IT),
            _ => ("Don't save it", REVERT_BY_ASKING),
        };
        let record = user_decision(
            Some(id),
            format!("Add the specialist \"{}\"", specialist.name),
            choice.to_string(),
            (Door::TwoWay, DecisionCategory::Code, impact),
            status,
            Some(revert.to_string()),
        );
        self.record_decision(&mut self.state(), record);
    }

    /// LoadAgents: every specialist, with routes and status.
    pub(crate) fn load_agents(self: &Arc<Self>) {
        self.spawn(Box::new(|service| {
            service.emit(Event::Agents(service.agent_summaries()));
        }));
    }

    /// RemoveSpecialist: delete a project specialist and list the rest.
    pub(crate) fn remove_specialist(self: &Arc<Self>, id: String) {
        self.spawn(Box::new(move |service| service.remove(&id)));
    }

    fn remove(&self, id: &str) {
        if self.catalog.specialist(id).is_some() {
            return self.refuse_with(
                NoticeLevel::Warning,
                Subject::Settings,
                BUILT_IN.to_string(),
            );
        }
        let Some(specialist) = self.project_specialist(id) else {
            let message = format!("There's no specialist called \"{id}\" in this project.");
            return self.refuse_with(NoticeLevel::Warning, Subject::Settings, message);
        };
        if let Err(error) = self.store.remove_specialist(id) {
            let message = format!("Couldn't remove the specialist: {error}");
            return self.refuse_with(NoticeLevel::Error, Subject::Settings, message);
        }
        let record = user_decision(
            None,
            format!("Removed the specialist \"{}\"", specialist.name),
            "Remove it from this project".to_string(),
            (Door::TwoWay, DecisionCategory::Code, Impact::Low),
            DecisionStatus::Accepted,
            Some("Ask the Project Agent to design it again.".to_string()),
        );
        self.record_decision(&mut self.state(), record);
        self.emit(Event::Agents(self.agent_summaries()));
    }

    /// The built-in specialists, then the project's own, each with the model
    /// it routes to and whether its needs are met now.
    pub(crate) fn agent_summaries(&self) -> Vec<AgentSummary> {
        let specialists = self.project_specialists();
        let snapshot = specialists
            .iter()
            .any(|specialist| !specialist.needs.is_empty())
            .then(|| self.snapshot().ok())
            .flatten();
        let mut list: Vec<AgentSummary> = self
            .catalog
            .specialists
            .iter()
            .map(|specialist| AgentSummary {
                id: specialist.id.clone(),
                name: specialist.name.clone(),
                description: specialist.description.clone(),
                built_in: true,
                read_only: specialist.read_only,
                needs: Vec::new(),
                route: None,
                status: None,
            })
            .collect();
        // A specialist over kinds lists what its kinds need too. Each stage
        // that handles media is checked on its own: the first that can't
        // run now says where it stands, else the first one's model.
        let kinds = self.kinds().ok();
        list.extend(specialists.into_iter().map(|specialist| {
            let needs = match &kinds {
                Some((catalog, registry)) => specialist.content_needs(catalog, registry),
                None => specialist.needs.clone(),
            };
            let status = snapshot.as_ref().zip(kinds.as_ref()).and_then(
                |(snapshot, (catalog, registry))| {
                    let stages =
                        repair::stage_needs_for(&specialist, &specialist.graph, catalog, registry);
                    let statuses: Vec<CapabilityStatus> = stages
                        .iter()
                        .filter(|stage| !stage.text_only())
                        .map(|stage| self.status_for(&stage.content(), snapshot))
                        .collect();
                    let waiting = statuses
                        .iter()
                        .find(|status| !matches!(status, CapabilityStatus::Available { .. }));
                    waiting.or(statuses.first()).cloned()
                },
            );
            let route = match &status {
                Some(CapabilityStatus::Available { route }) => Some(route.clone()),
                _ => specialist.route.clone(),
            };
            AgentSummary {
                id: specialist.id,
                name: specialist.name,
                description: specialist.description,
                built_in: false,
                read_only: specialist.read_only,
                needs,
                route,
                status,
            }
        }));
        list
    }

    /// The project's own specialists; none without project state, and none
    /// (with a warning) when they cannot be read.
    pub(crate) fn project_specialists(&self) -> Vec<ProjectSpecialist> {
        if !self.store.exists() {
            return Vec::new();
        }
        self.store.load_specialists().unwrap_or_else(|error| {
            self.warn(format!(
                "Could not read this project's specialists: {error}"
            ));
            Vec::new()
        })
    }

    /// The project specialist `id`, if there is one.
    pub(crate) fn project_specialist(&self, id: &str) -> Option<ProjectSpecialist> {
        self.project_specialists()
            .into_iter()
            .find(|specialist| specialist.id == id)
    }
}

/// What is wrong with the kinds `specialist` names: one `catalog` doesn't
/// have, or a slot its kind lacks. Its models are the resolver's, so they
/// handle them ([`crate::designing`]).
pub(crate) fn kind_issues(specialist: &ProjectSpecialist, catalog: &KindCatalog) -> Vec<String> {
    specialist
        .consumes
        .iter()
        .chain(&specialist.produces)
        .filter(|named| {
            let kind = named.kind.as_str();
            let slot = named.slot.as_deref();
            catalog.get(kind).is_none() || slot.is_some_and(|s| catalog.slot(kind, s).is_none())
        })
        .map(|named| format!("It names {named}, which this project's kinds don't have."))
        .collect()
}

/// A decision the user made, for the ledger.
pub(crate) fn user_decision(
    conversation: Option<&ConversationId>,
    summary: String,
    choice: String,
    (door, category, impact): (Door, DecisionCategory, Impact),
    status: DecisionStatus,
    revert: Option<String>,
) -> DecisionRecord {
    DecisionRecord {
        id: DecisionId::generate(),
        at: Utc::now(),
        conversation: conversation.cloned(),
        task: None,
        summary,
        choice,
        rationale: "The user chose this.".to_string(),
        door,
        category,
        impact,
        decided_by: DecidedBy::User,
        status,
        revert,
    }
}

/// The create_specialist result once a specialist is saved.
fn saved(specialist: &ProjectSpecialist, routing: &str, how: &str) -> String {
    format!(
        "{how}: the specialist \"{}\" is saved for this project. Dispatch it with \
         dispatch_specialist and the id \"{}\". {routing}",
        specialist.name, specialist.id
    )
}

/// The agent creator's task: the purpose, whether it only reads, and its
/// content needs.
pub(crate) fn creator_task(args: &CreateSpecialistArgs) -> String {
    let reads = if args.read_only {
        "yes: it never changes a file or runs a command"
    } else {
        "no: it may change files in its task's own copy of the project, and each shell \
         command it runs asks the user"
    };
    let focus = match args.focus.as_deref().map(str::trim) {
        Some(focus) if !focus.is_empty() => {
            format!("Its focus, in words: {}.", focus.trim_end_matches('.'))
        }
        _ => "Its focus: none given; write one in words from the purpose and the project's \
              domain when its work centres on one part of the project."
            .to_string(),
    };
    format!(
        "Design a specialist for this purpose:\n{}\n\nIt only reads: {reads}.\nContent its model \
         must handle: {}.\nKinds it consumes: {}.\nKinds it produces: {}.\n{focus}",
        args.purpose.trim(),
        describe_needs(&args.needs),
        describe_kinds(&args.consumes),
        describe_kinds(&args.produces)
    )
}

/// `kinds` in words, such as "character, shot (its frame)".
pub(crate) fn describe_kinds(kinds: &[KindRef]) -> String {
    if kinds.is_empty() {
        return "none named".to_string();
    }
    let words: Vec<String> = kinds
        .iter()
        .map(|named| match &named.slot {
            Some(slot) => format!("{} (its {slot})", named.kind),
            None => named.kind.to_string(),
        })
        .collect();
    words.join(", ")
}

/// `needs` in words, such as "read model/obj (it reads the meshes)".
pub(crate) fn describe_needs(needs: &[ContentNeed]) -> String {
    if needs.is_empty() {
        return "nothing beyond text".to_string();
    }
    let words: Vec<String> = needs
        .iter()
        .map(|need| {
            let verb = match need.direction {
                Direction::Read => "read",
                Direction::Write => "write",
            };
            let why = need.why.trim();
            let purpose = match (&need.purpose, need.direction) {
                (Some(purpose), Direction::Write) => format!(" for {purpose}"),
                _ => String::new(),
            };
            if why.is_empty() {
                format!("{verb} {}{purpose}", need.mime)
            } else {
                format!("{verb} {}{purpose} ({why})", need.mime)
            }
        })
        .collect();
    words.join(", ")
}

/// `first`, then each of `more` that `first` does not already have.
pub(crate) fn merged(first: &[ContentNeed], more: &[ContentNeed]) -> Vec<ContentNeed> {
    let mut all = first.to_vec();
    for need in more {
        let known = all
            .iter_mut()
            .find(|have| have.mime == need.mime && have.direction == need.direction);
        match known {
            // One that says what its media is for completes one that
            // doesn't.
            Some(have) => {
                have.purpose = have.purpose.take().or_else(|| need.purpose.clone());
            }
            None => all.push(need.clone()),
        }
    }
    all
}

/// `first`, then each of `more` that `first` does not already have.
pub(crate) fn merged_kinds(first: &[KindRef], more: &[KindRef]) -> Vec<KindRef> {
    let mut all = first.to_vec();
    all.extend(more.iter().filter(|kind| !first.contains(kind)).cloned());
    all
}

/// Every stage of `graph`.
fn stages(graph: &Value) -> &[Value] {
    graph["stages"].as_array().map_or(&[], Vec::as_slice)
}

/// Whether any stage of `graph` can change files or run commands. A tool
/// group (`@...`) might hold such a tool, so it counts.
pub(crate) fn changes_things(graph: &Value) -> bool {
    stages(graph).iter().any(|stage| {
        stage["tools"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .any(|tool| CHANGING_TOOLS.contains(&tool) || tool.starts_with('@'))
    })
}

/// Lower any "allow" of a shell, on the graph or a stage, to "ask": an
/// unattended task allows file writes and edits and nothing else.
pub(crate) fn keep_asking(graph: &mut Value) {
    if let Some(table) = graph.as_object_mut() {
        ask_in(table);
    }
    for stage in stages_mut(graph) {
        ask_in(stage);
    }
}

/// [`keep_asking`] for the `tool_permissions` of one graph or stage.
fn ask_in(owner: &mut serde_json::Map<String, Value>) {
    let table = owner
        .get_mut("tool_permissions")
        .and_then(Value::as_object_mut);
    for (tool, level) in table.into_iter().flatten() {
        if ASKING_TOOLS.contains(&tool.as_str()) && *level == "allow" {
            *level = json!("ask");
        }
    }
}

/// The model every specialist runs on unless it says why not: Meta's Muse
/// Spark, named bare: their provider preference picks the route.
pub(crate) const MUSE: &str = "muse-spark-1.3";

/// Turn off the user's own default model behind every stage's list, so a
/// stage runs on what it names or fails plainly, never on a model nobody
/// chose for it.
pub(crate) fn no_stand_in(graph: &mut Value) {
    for stage in stages_mut(graph) {
        if let Some(model) = stage.get_mut("model").and_then(Value::as_object_mut) {
            model.insert("allow_user_default".to_string(), Value::Bool(false));
        }
    }
}

/// Take any revisit budget off the stages that hand the run's answer back
/// (`mode = "output"`, `require_output`, or no edge leading on): the stages
/// that error or strand go there, and Leviath warns that a run whose every
/// way out has a budget can end dead-ended once they are spent.
pub(crate) fn open_ends(graph: &mut Value) {
    let leading: Vec<String> = graph["edges"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|edge| edge["from"].as_str().map(str::to_string))
        .collect();
    for stage in stages_mut(graph) {
        let output = stage.get("mode").and_then(Value::as_str) == Some("output")
            || stage.get("require_output").and_then(Value::as_bool) == Some(true);
        let name = stage
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let last = !leading.iter().any(|from| from == name);
        if output || last {
            stage.remove("max_revisits");
        }
    }
}

/// The media families whose exact format a model that makes files picks
/// for itself.
const MEDIA_FAMILIES: [&str; 4] = ["image", "video", "audio", "model"];

/// Declare what each stage that makes files (one that routes what its model
/// produces, with `output_routing`) hands back by family, `image/*` rather
/// than `image/png`, and let the regions it routes them to take the family
/// too: the provider picks the exact format (Meta's image model may answer
/// WebP or PNG, and Leviath types the file by its bytes), and Leviath keeps
/// a made file only in a region that takes its type and matches it against
/// the declared type, so a stage naming
/// another subtype never finishes. PolyWright fits the file to its kind's
/// slot when it lands it ([`crate::outputs`]).
pub(crate) fn family_artifacts(graph: &mut Value) {
    let mut targets: Vec<String> = Vec::new();
    for stage in stages_mut(graph) {
        let routes: Vec<String> = stage
            .get("output_routing")
            .and_then(Value::as_object)
            .into_iter()
            .flat_map(|routes| routes.values())
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        if routes.is_empty() {
            continue;
        }
        targets.extend(routes);
        let artifacts = stage
            .get_mut("output")
            .and_then(|output| output.get_mut("artifacts"))
            .and_then(Value::as_array_mut);
        for artifact in artifacts.into_iter().flatten() {
            if let Some(family) = artifact.get("mime_type").and_then(media_family) {
                artifact["mime_type"] = json!(family);
            }
        }
    }
    let regions = graph
        .get_mut("layout")
        .and_then(|layout| layout.get_mut("regions"))
        .and_then(Value::as_array_mut);
    let routed = regions
        .into_iter()
        .flatten()
        .filter(|region| targets.iter().any(|name| region["name"] == name.as_str()));
    for region in routed {
        let Some(accepts) = region.get_mut("accepts").and_then(Value::as_array_mut) else {
            continue;
        };
        let mut widened: Vec<Value> = Vec::new();
        for pattern in accepts.iter() {
            let pattern = media_family(pattern).map_or_else(|| pattern.clone(), Value::from);
            if !widened.contains(&pattern) {
                widened.push(pattern);
            }
        }
        *accepts = widened;
    }
}

/// The family wildcard of `mime`, such as `image/*` for `image/png`, when
/// it names one subtype of a media family.
fn media_family(mime: &Value) -> Option<String> {
    let mime = mime.as_str()?;
    let family = mime.split('/').next().unwrap_or_default();
    (MEDIA_FAMILIES.contains(&family) && !mime.ends_with("/*")).then(|| format!("{family}/*"))
}

/// Every stage of `graph` that is an object, to change.
fn stages_mut(graph: &mut Value) -> impl Iterator<Item = &mut serde_json::Map<String, Value>> {
    graph
        .get_mut("stages")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object_mut)
}

/// `graph` with `route` first in every stage's model list. A stage that
/// names no model gets just `route`; one that names its model some other
/// way is left as it is.
pub(crate) fn routed(mut graph: Value, route: &ModelRoute) -> Value {
    let entry = json!({"provider": route.provider, "model": route.model});
    for stage in stages_mut(&mut graph) {
        let model = stage
            .entry("model")
            .or_insert_with(|| json!({"models": []}));
        if let Some(models) = model.get_mut("models").and_then(Value::as_array_mut) {
            models.retain(|known| *known != entry);
            models.insert(0, entry.clone());
        }
    }
    graph
}

/// A project specialist as the task machinery runs it, routed to `route`
/// when one is given.
pub(crate) fn as_definition(
    specialist: &ProjectSpecialist,
    route: Option<&ModelRoute>,
) -> SpecialistDefinition {
    let mut graph = match route {
        Some(route) => routed(specialist.graph.clone(), route),
        None => specialist.graph.clone(),
    };
    // A specialist saved before its design was held to this.
    family_artifacts(&mut graph);
    SpecialistDefinition {
        id: specialist.id.clone(),
        name: specialist.name.clone(),
        description: specialist.description.clone(),
        read_only: specialist.read_only,
        graph,
    }
}

#[cfg(test)]
mod tests;
