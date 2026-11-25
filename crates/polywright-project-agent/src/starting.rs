//! What a project starts with beyond its configuration: the kinds of things
//! it keeps and makes, how its work flows, and the agents that make them,
//! from the Project Creator's `propose_project` to what accepting it sets
//! up.
//!
//! - **Checked before the user is asked.** The proposal's kinds are
//!   project kinds as the model writes them ([`kind_defs`]), checked as the
//!   catalog checks kinds; its agents and workflow must name kinds it has.
//!   A proposal that fails says why, for the creator to fix, and asks the
//!   user nothing ([`Service::proposal_problems`]).
//! - **What can't run yet is said.** The question lists the kinds, the
//!   workflow and the agents, and each agent that needs a type no model
//!   the user can reach handles, as the backend's catalog says
//!   ([`Service::proposal_lines`]).
//! - **Kinds first.** Accepting saves each kind in `.polywright/kinds/`
//!   with the configuration, and for a new project makes its folder; the
//!   panels and the agents name them ([`Service::save_kinds`]).
//! - **Then the agents, each on its own task.** Each agent is designed by
//!   the agent creator under the id it was proposed with
//!   ([`Service::start_agents`]); its design is checked, routed and saved
//!   or proposed as the user's preferences say, with no call waiting for
//!   it.
//! - **The panels wait for the agents.** The panel designer starts only
//!   once every agent is made or could not be
//!   ([`crate::setup_flow::panels_wait`]), so each button it plans names an
//!   agent that is saved: one planned before was rejected by the button
//!   check, and the gap review reported it. It plans from the kinds and the
//!   workflow ([`Service::kinds_input`], [`Service::workflow_input`]), the
//!   workflow built when it is read, with each agent as it stands then: made,
//!   still being set up, or not in the project, with why (its setup failed,
//!   its design was declined, the user left it out of the plan, or it was
//!   removed). One not in the project
//!   gets no button and no status view, and the designer reports it as
//!   left out. Tried again and made after the panels were planned, it brings
//!   the offer to update the panels ([`crate::gaps`]).

use polywright_context::{Actor, Origin};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::sync::Arc;

use leviath_core::mime::MimeRegistry;
use polywright_backend::tools::{
    DispatchArgs, FieldType, ProposeProjectArgs, ProposedAgent, ProposedField, ProposedKind,
    StepBy, WorkflowStep,
};
use polywright_core::ConversationId;
use polywright_core::capability::limits::{Ceilings, ceiling_of};
use polywright_core::capability::routing::UnfitMarks;
use polywright_core::capability::{CapabilityStatus, ContentNeed, Direction};
use polywright_core::clock::Timestamp;
use polywright_core::conversation::{ConversationKind, MessageContent, NoticeTone, Role};
use polywright_core::creation::AgentOutcome;
use polywright_core::kind::{
    ContractRef, DEFAULT_LAYOUT_FILE, ItemFilter, KindCatalog, KindDef, KindId, KindRef, Layout,
    PartSlot, RefDef, adopt, contracts, lint,
};
use polywright_core::specialist::{ProjectSpecialist, SPECIALIST_SCHEMA, needs_a_model};
use polywright_core::store::StoreError;
use serde_json::{Map, Value, json};

use crate::capabilities::{Snapshot, stage_status};
use crate::service::{Service, State};
use crate::specialists::{creator_task, describe_kinds, describe_needs};
use crate::tasks::{After, Caller};

mod standing;

pub(crate) use standing::accepted_work;
use standing::{Standing, left_out_standing, workflow_now};

/// What the creator is told when its proposal can't be set up as it is.
pub(crate) const FIX_PROPOSAL: &str =
    "PolyWright can't set this proposal up as it is. Fix these, then call propose_project again:";

/// How the panel designer's `kinds` input lists the agents.
pub(crate) const AGENTS_HEADING: &str = "Agents:";

/// What the designer's `kinds` input says of an agent still being set up.
pub(crate) const BEING_SET_UP: &str = "being set up";

/// What the Project Creator is told when nothing known handles some
/// content.
pub(crate) const NOTHING_CAN: &str = "PolyWright has opened a request to find a model that can, \
    with a provider to connect: its provider scout researches one and offers it to the user, \
    who connects it. Tell the user plainly which kind and step that affects, and propose the \
    agent anyway, with that step's purpose: it waits for the model once the project is set up, \
    and runs once one is connected. Never ask whether to leave it out.";

/// The designer's `workflow` input for a project with no workflow of its
/// own and no agents.
pub(crate) const NO_WORKFLOW: &str = "No workflow was set out for this project.";

/// Words that say a kind is laid out in space or time, which a native
/// editor draws from a structured document: a grid or map, a board, a
/// timeline.
const LAID_OUT: [&str; 9] = [
    "map", "level", "board", "grid", "tile", "tilemap", "timeline", "lane", "layout",
];

/// What the creator is told when a kind that is laid out in space or time
/// is kept as free text.
pub(crate) const REVISE_FORMATS: &str = "Before this is put to the user, reconsider the format of \
    these kinds' parts. PolyWright's native editors edit structured documents: a grid or map as \
    application/json (a tile grid), a timeline as application/json (lanes), a picture as \
    image/*. A part kept as free text gets only a text editor. Call propose_project again with \
    the structured format where one fits; if one of these really is prose, propose it again as \
    it is.";

/// What the creator is told when its kinds' fields would make a poor form.
pub(crate) const KIND_DESIGN: &str = "Before this is put to the user, look again at these kinds' \
    fields, which their forms are made from. Call propose_project again with each settled; if \
    one is right as it is, propose it again as it is.";

impl Service {
    /// The text to send a new project's creator back with, once, for
    /// another look at its kinds: the formats of parts kept as free text
    /// ([`REVISE_FORMATS`]) and what the kind lint wants decided
    /// ([`KIND_DESIGN`]); empty when none needs it, or when `id`'s
    /// interview was sent back already.
    pub(crate) fn format_advice(&self, id: &ConversationId, args: &ProposeProjectArgs) -> String {
        let lines = free_text_layouts(&args.kinds);
        let design = kind_advice(&args.kinds);
        let nothing = lines.is_empty() && design.is_empty();
        if nothing || !self.state().format_advised.insert(id.clone()) {
            return String::new();
        }
        let mut text = String::new();
        if !lines.is_empty() {
            text = format!("{REVISE_FORMATS}\n- {}", lines.join("\n- "));
        }
        if !design.is_empty() {
            let _ = write!(text, "\n{KIND_DESIGN}\n- {}", design.join("\n- "));
        }
        text.trim_start().to_string()
    }

    /// What is wrong with `args`' kinds, workflow and agents, a sentence
    /// each; empty when they can be set up.
    pub(crate) fn proposal_problems(&self, args: &ProposeProjectArgs) -> Vec<String> {
        let ceilings = self.ceilings();
        let ceiling = |kind: &KindDef, slot: &PartSlot| ceiling_of(&ceilings, kind, slot);
        let (catalog, mut problems) = model_problems(&args.kinds, &ceiling);
        let mut agents: BTreeSet<&str> = BTreeSet::new();
        for agent in &args.agents {
            if let Some(problem) = self.id_problem(&agent.id) {
                problems.push(format!("The agent {:?}: {problem}", agent.id));
            }
            if !agents.insert(agent.id.as_str()) {
                problems.push(format!("Two agents are called {:?}.", agent.id));
            }
            for named in agent.consumes.iter().chain(&agent.produces) {
                let kind = named.kind.as_str();
                let slot = named.slot.as_deref();
                if catalog.get(kind).is_none()
                    || slot.is_some_and(|s| catalog.slot(kind, s).is_none())
                {
                    problems.push(format!(
                        "The agent {:?} names {named}, which none of the kinds has.",
                        agent.id
                    ));
                }
            }
        }
        let known: BTreeSet<String> = self
            .project_specialists()
            .into_iter()
            .map(|known| known.id)
            .collect();
        for step in &args.workflow {
            for kind in step.from.iter().chain(&step.to) {
                if catalog.get(kind).is_none() {
                    problems.push(format!(
                        "The step {:?} names the kind {kind:?}, which isn't one of the kinds.",
                        step.step
                    ));
                }
            }
            let who = step.who.trim();
            let missing = match step.by {
                StepBy::Agent => !agents.contains(who) && !known.contains(who),
                StepBy::Command => who.is_empty(),
                StepBy::ProjectAgent | StepBy::User => false,
            };
            if missing {
                problems.push(format!(
                    "The step {:?} needs `who`: the id of one of the agents, or the program a \
                     command runs.",
                    step.step
                ));
            }
        }
        problems
    }

    /// The question's lines about `args`' kinds, workflow and agents, and
    /// each agent that can't run yet; empty when it has none.
    pub(crate) fn proposal_lines(&self, args: &ProposeProjectArgs) -> String {
        let mut text = String::new();
        if !args.kinds.is_empty() {
            let kinds: Vec<String> = args.kinds.iter().map(kind_words).collect();
            let _ = write!(text, "\n\nWhat it keeps:\n{}", kinds.join("\n"));
        }
        if !args.workflow.is_empty() {
            let _ = write!(
                text,
                "\n\nHow the work flows:\n{}",
                steps_words(&args.workflow)
            );
        }
        if !args.agents.is_empty() {
            let agents: Vec<String> = args
                .agents
                .iter()
                .map(|agent| format!("- {}: {}", agent.name, agent.purpose.trim()))
                .collect();
            let _ = write!(text, "\n\nIts agents:\n{}", agents.join("\n"));
        }
        if !args.live_view.trim().is_empty() {
            let _ = write!(
                text,
                "\n\nLive view:\n- {}. Once the starting setup lands, a coder adds the small \
                 client that lets PolyWright show it in a panel.",
                args.live_view.trim()
            );
        }
        let unreached = self.unreached(args);
        if !unreached.is_empty() {
            let _ = write!(text, "\n\nCan't run yet:\n{}", unreached.join("\n"));
        }
        text
    }

    /// A line for each of `args`' agents that needs a type no model the
    /// user has set up handles, saying what could; none when the backend's
    /// catalog can't be read.
    fn unreached(&self, args: &ProposeProjectArgs) -> Vec<String> {
        let (catalog, _) = KindCatalog::with_project(kind_defs(&args.kinds).0);
        let registry = self.base_registry();
        let needs: Vec<(&ProposedAgent, Vec<ContentNeed>)> = args
            .agents
            .iter()
            .map(|agent| (agent, probe(agent).content_needs(&catalog, &registry)))
            .filter(|(_, needs)| !needs.is_empty())
            .collect();
        if needs.is_empty() {
            return Vec::new();
        }
        let Ok(snapshot) = self.snapshot() else {
            return Vec::new();
        };
        let unfit = self.unfit_marks();
        needs
            .into_iter()
            .filter_map(|(agent, needs)| reach(agent, &needs, &snapshot, &unfit))
            .collect()
    }

    /// Whether `id` is a Project Creator's interview.
    pub(crate) fn creating(&self, id: &ConversationId) -> bool {
        let state = self.state();
        let kind = state.conversations.get(id).map(|known| known.kind);
        matches!(kind, Some(ConversationKind::Creator(_)))
    }

    /// check_capability for the Project Creator, as `snapshot` says: for
    /// each of `needs` alone, whether a model the user can reach handles it,
    /// so an agent can do that step. A provider that would is offered to
    /// the user at once; for content nothing known handles, the creator is
    /// told to ask the user, since the web can't be searched for a model
    /// before the project exists.
    pub(crate) fn setup_capability(
        &self,
        id: &ConversationId,
        needs: Vec<ContentNeed>,
        snapshot: &Snapshot,
    ) -> String {
        let mut lines = Vec::new();
        let mut unknown = false;
        let unfit = self.unfit_marks();
        for need in needs {
            let one = std::slice::from_ref(&need);
            let what = describe_needs(one);
            let status = stage_status(one, snapshot, &unfit);
            lines.push(match &status {
                CapabilityStatus::Available { route } => format!(
                    "- {what}: {}, which the user has set up, can, so an agent can do it.",
                    polywright_core::capability::resolve::bare_id(&route.model)
                ),
                CapabilityStatus::NeedsProvider { offer } => format!(
                    "- {what}: no model the user has set up can, but {} has one. PolyWright \
                     is offering to connect it; carry on.",
                    offer.provider.name
                ),
                CapabilityStatus::Unknown => {
                    unknown = true;
                    format!("- {what}: nothing PolyWright knows of can.")
                }
            });
            // Unknown too: the request is what sends the provider scout
            // to find a model and a provider for it.
            if !matches!(status, CapabilityStatus::Available { .. }) {
                let for_what = "The new project's agents".to_string();
                self.raise(id, for_what, vec![need], status, None);
            }
        }
        lines.extend(unknown.then(|| NOTHING_CAN.to_string()));
        lines.join("\n")
    }

    /// Save `kinds` as the project's own, and for a new project (`folders`)
    /// make each one's folder. A folder that can't be made is only warned
    /// about: its agents make it when they hand files back.
    ///
    /// Nobody chose how these kinds' pieces are shown, so once they are
    /// saved a small model is asked, and each kind gets a panel of its own
    /// ([`Service::kinds_saved`]); neither can fail the save.
    pub(crate) fn save_kinds(
        &self,
        kinds: &[ProposedKind],
        folders: bool,
    ) -> Result<(), StoreError> {
        let defs = kind_defs(kinds).0;
        polywright_context::store::register_kinds(
            self.store.as_ref(),
            defs.clone(),
            Actor::System,
            Origin::System,
        )
        .map_err(|refusal| StoreError::Invalid {
            path: self.project.root.join(polywright_context::MARKER_DIR),
            message: refusal.to_string(),
        })?;
        let made = defs
            .iter()
            .filter(|_| folders)
            .filter_map(|kind| kind.layout.as_ref());
        for layout in made {
            if let Err(error) = std::fs::create_dir_all(self.project.root.join(&layout.folder)) {
                self.warn(format!(
                    "Couldn't make the folder {}: {error}",
                    layout.folder
                ));
            }
        }
        let saved: Vec<KindId> = defs.iter().map(|kind| kind.id.clone()).collect();
        self.kinds_saved(&saved);
        Ok(())
    }

    /// The agent creator's task for `agent` ([`starting_task`]), with the
    /// media the project's kinds say it makes; none when they can't be read.
    pub(crate) fn starting_brief(&self, agent: &ProposedAgent) -> String {
        let needs = self
            .kinds()
            .map(|(catalog, registry)| made_needs(agent, &catalog, &registry))
            .unwrap_or_default();
        starting_task(agent, &needs)
    }

    /// Have the agent creator design each of `agents` on its own task, for
    /// the proposal `call` in the conversation `id`. One that can't start
    /// is warned about, and the rest go on.
    pub(crate) fn start_agents(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        agents: &[ProposedAgent],
    ) {
        let creator = self.catalog.agent_creator.clone();
        self.agents_starting(agents);
        for agent in agents {
            let args = DispatchArgs {
                copy: Vec::new(),
                repairing: None,
                specialist: creator.id.clone(),
                title: format!("Design the {} agent", agent.name),
                task: self.starting_brief(agent),
                constraints: Vec::new(),
                acceptance: Vec::new(),
                live_view: false,
                items: Vec::new(),
                target: None,
                new_panels: Vec::new(),
                focus: None,
                ambiguous: false,
                animation: None,
                slot: None,
                count: None,
                missing: false,
                file: None,
                inputs: Default::default(),
            };
            self.state()
                .starting_agents
                .insert(agent.id.clone(), agent.clone());
            let after = After::Starting(Box::new(agent.clone()));
            let started = match self.run_problem() {
                Some(problem) => Err(problem),
                None => self.begin_call(id, call, args, after, creator.clone()),
            };
            if let Err(problem) = started {
                self.state().starting_agents.remove(&agent.id);
                self.warn(format!(
                    "The {} agent couldn't be designed: {problem} Ask the Project Agent to \
                     design it when you're ready.",
                    agent.name
                ));
                let why = format!("its agent creator couldn't start: {problem}");
                self.agent_came_out(&agent.id, AgentOutcome::Failed(why));
            }
        }
    }

    /// Where a design's news goes: the conversation that asked for it, or,
    /// for an agent a new project starts with or a part of setting up
    /// started in the interview (the job deriver, beside the scaffolder),
    /// the Project Agent's conversation once the interview has handed over
    /// to it. A proposal kept from before a close may come from a
    /// conversation that is not open now: its notices are not posted, and
    /// its news goes where [`Service::tell_later`] says.
    pub(crate) fn design_home(&self, state: &State, caller: &Caller) -> ConversationId {
        let record = self.creation_record();
        let agent = match caller.after {
            After::Starting(_) => record.and_then(|record| record.agent),
            After::Setup(_) => record
                .filter(|record| record.interview == caller.conversation)
                .and_then(|record| record.agent),
            _ => None,
        };
        agent
            .filter(|agent| state.conversations.contains_key(agent))
            .unwrap_or_else(|| caller.conversation.clone())
    }

    /// Give a design's outcome, `output`, to what waits for it: the
    /// create_specialist call; for an agent the project starts with,
    /// nothing waits, and one that could not be set up says so in its
    /// conversation.
    pub(crate) fn answer_design(self: &Arc<Self>, caller: &Caller, output: String, is_error: bool) {
        let After::Starting(agent) = &caller.after else {
            // The user hears of a design that failed too, not only the
            // Project Agent.
            if is_error {
                self.design_notice(caller, output.trim().to_string(), NoticeTone::Warning);
            }
            return self.complete(&caller.conversation, &caller.call, output, is_error);
        };
        let mut state = self.state();
        state.starting_agents.remove(&agent.id);
        // The advice to call create_specialist again is the Project
        // Agent's: the user is told what failed, and the setup card offers
        // Try again ([`crate::setup_agents`]).
        let said = crate::setup_agents::without_retry(&output);
        if is_error {
            let why = (agent.name.clone(), said.clone());
            state.failed_agents.insert(agent.id.clone(), why);
            let id = self.design_home(&state, caller);
            let text = format!("The {} agent couldn't be set up: {said}", agent.name);
            let notice = MessageContent::Notice {
                text,
                tone: NoticeTone::Warning,
            };
            let conversation = crate::turn::conversation(&mut state, &id);
            self.post(&id, conversation, Role::System, notice);
        }
        drop(state);
        self.starting_agent_ended(agent, &said, is_error);
    }

    /// Why the agent `agent` can't start yet, when it is one the project is
    /// still setting up.
    pub(crate) fn not_ready(&self, agent: &str) -> Option<String> {
        let state = self.state();
        let starting = state.starting_agents.get(agent)?;
        Some(format!(
            "The {} agent is still being set up: it is being designed, or waits for you to \
             accept it. Try again once it's added.",
            starting.name
        ))
    }

    /// The panel designer's `kinds` input: the project's kinds, each
    /// own kind's fields, then its agents with what each consumes and
    /// produces, those still being set up included.
    pub(crate) fn kinds_input(&self) -> String {
        let starting = self.state().starting_agents.clone();
        self.kinds_input_with(&starting)
    }

    /// [`Service::kinds_input`], with `starting` the agents still being
    /// set up, for a caller that holds the state.
    pub(crate) fn kinds_input_with(&self, starting: &BTreeMap<String, ProposedAgent>) -> String {
        let mut text = self.kinds_text();
        let own = self.store.load_kinds().unwrap_or_default();
        for kind in own.iter().filter(|kind| kind.fields.is_some()) {
            let fields = kind
                .fields
                .as_ref()
                .map(Value::to_string)
                .unwrap_or_default();
            let _ = write!(text, "\n- {} fields: {fields}", kind.id);
        }
        let saved = self.project_specialists();
        let listed: Vec<_> = saved
            .iter()
            .filter(|known| !known.consumes.is_empty() || !known.produces.is_empty())
            .collect();
        let mut agents: Vec<String> = listed
            .iter()
            .map(|known| agent_line(&known.id, &known.name, &known.consumes, &known.produces, ""))
            .collect();
        // An agent is saved before it leaves `starting`
        // ([`Service::answer_design`]): in between, it is listed once, as
        // saved when the saved list shows it.
        let unsaved = starting
            .values()
            .filter(|agent| !listed.iter().any(|known| known.id == agent.id));
        agents.extend(unsaved.map(|agent| {
            let note = format!(" ({BEING_SET_UP})");
            agent_line(
                &agent.id,
                &agent.name,
                &agent.consumes,
                &agent.produces,
                &note,
            )
        }));
        if !agents.is_empty() {
            let _ = write!(text, "\n\n{AGENTS_HEADING}\n{}", agents.join("\n"));
        }
        text
    }

    /// The panel designer's `workflow` input: the workflow the user
    /// accepted while the project is being set up, each agent as it stands
    /// now ([`standing::workflow_now`]), otherwise what its agents make
    /// from what.
    pub(crate) fn workflow_input(&self) -> String {
        let record = self.creation_record().filter(|record| !record.finished);
        let saved: Vec<String> = self
            .project_specialists()
            .into_iter()
            .map(|known| known.id)
            .collect();
        let saved = |id: &str| saved.iter().any(|known| known == id);
        let accepted = record.and_then(|record| workflow_now(&record, &saved));
        if let Some(workflow) = accepted {
            return workflow;
        }
        let steps: Vec<String> = self
            .project_specialists()
            .iter()
            .filter(|known| !known.produces.is_empty())
            .map(|known| {
                format!(
                    "- {}: {} -> {}, by the agent {}",
                    known.name,
                    describe_kinds(&known.consumes),
                    describe_kinds(&known.produces),
                    known.id
                )
            })
            .collect();
        match steps.is_empty() {
            true => NO_WORKFLOW.to_string(),
            false => steps.join("\n"),
        }
    }
}

/// A line for each of `kinds` that is laid out in space or time, by its
/// name, id or descriptions, yet keeps a part as free text only.
fn free_text_layouts(kinds: &[ProposedKind]) -> Vec<String> {
    kinds
        .iter()
        .filter_map(|kind| {
            let said = [&kind.id, &kind.name, &kind.description]
                .into_iter()
                .chain(kind.parts.iter().map(|slot| &slot.description));
            let laid_out = said
                .flat_map(|text| text.split(|c: char| !c.is_ascii_alphanumeric()))
                .map(str::to_ascii_lowercase)
                .any(|word| LAID_OUT.contains(&word.trim_end_matches('s')));
            let text = kind.parts.iter().find(|slot| {
                slot.accepts
                    .split(',')
                    .all(|accepts| accepts.trim().starts_with("text/"))
            })?;
            laid_out.then(|| {
                format!(
                    "{} ({}): its part {:?} takes {}",
                    kind.name,
                    kind.id,
                    text.name,
                    text.accepts.trim()
                )
            })
        })
        .collect()
}

/// The proposal's kinds as project kinds, and why any could not be read.
pub(crate) fn kind_defs(kinds: &[ProposedKind]) -> (Vec<KindDef>, Vec<String>) {
    let mut defs = Vec::new();
    let mut problems = Vec::new();
    for kind in kinds {
        match kind_def(kind) {
            Ok(def) => defs.push(lint::lint(&def).def),
            Err(message) => problems.push(format!("The kind {:?}: {message}", kind.id)),
        }
    }
    (defs, problems)
}

/// `kind` as a project kind; the message says why it can't be one.
fn kind_def(kind: &ProposedKind) -> Result<KindDef, String> {
    let extends = kind
        .extends
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty());
    let refs = kind
        .refs
        .iter()
        .map(|link| {
            Ok(RefDef {
                name: link.name.clone(),
                kind: Some(KindId::new(link.kind.trim())?),
                many: link.many,
                description: link.description.clone(),
                filter: ItemFilter(link.filter.clone()),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let parts = kind
        .parts
        .iter()
        .map(|slot| {
            Ok(PartSlot {
                name: slot.name.clone(),
                accepts: slot
                    .accepts
                    .split(',')
                    .map(str::trim)
                    .filter(|pattern| !pattern.is_empty())
                    .map(str::to_string)
                    .collect(),
                many: slot.many,
                description: slot.description.clone(),
                purpose: None,
                contract: match slot.contract.trim() {
                    "" => None,
                    named => Some(ContractRef::parse(named).map_err(|why| {
                        format!("the part {:?} of {:?}: {why}", slot.name, kind.id)
                    })?),
                },
                spec: slot.spec.clone(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let folder = kind
        .folder
        .as_deref()
        .map(|folder| folder.trim().trim_matches('/'));
    Ok(KindDef {
        id: KindId::new(kind.id.trim())?,
        name: kind.name.clone(),
        description: kind.description.clone(),
        extends: extends.map(KindId::new).transpose()?,
        fields: fields_schema(&kind.fields)?,
        parts,
        refs,
        layout: layout(kind, folder.filter(|folder| !folder.is_empty())),
        identity: Vec::new(),
        policy: Default::default(),
        internal: false,
    })
}

/// Where `kind`'s files go: its `folder`, and for a kind adopted where it
/// already is, how its items are found and which of their files fill each
/// slot. New items of an adopted kind get a folder each.
fn layout(kind: &ProposedKind, folder: Option<&str>) -> Option<Layout> {
    let discover = kind
        .discover
        .as_deref()
        .map(str::trim)
        .filter(|discover| !discover.is_empty());
    let Some(discover) = discover else {
        return folder.map(|folder| Layout::new(folder, DEFAULT_LAYOUT_FILE));
    };
    let parts = kind
        .parts
        .iter()
        .filter_map(|slot| {
            let glob = slot.glob.as_deref().map(str::trim)?;
            (!glob.is_empty()).then(|| (slot.name.clone(), glob.to_string()))
        })
        .collect();
    let prefix: Vec<&str> = discover
        .split('/')
        .take_while(|part| !adopt::is_glob(part))
        .collect();
    let folder = match (folder, prefix.join("/")) {
        (Some(folder), _) => folder.to_string(),
        (None, prefix) if prefix.is_empty() => kind.id.trim().to_string(),
        (None, prefix) => prefix,
    };
    Some(Layout {
        discover: Some(discover.to_string()),
        parts,
        ..Layout::new(&folder, ADOPTED_LAYOUT_FILE)
    })
}

/// Where a new item of an adopted kind keeps the files its layout does
/// not name: in a folder of its own, one file per slot.
pub(crate) const ADOPTED_LAYOUT_FILE: &str = "{id}/{slot}.{ext}";

/// `fields` as a kind's fields schema, ordered as a form lists them; `None`
/// for none.
fn fields_schema(fields: &[ProposedField]) -> Result<Option<Value>, String> {
    if fields.is_empty() {
        return Ok(None);
    }
    let mut properties = Map::new();
    let mut given = Vec::new();
    for field in fields {
        let name = field.name.trim();
        if name.is_empty() {
            return Err("one of its fields has no name".to_string());
        }
        let schema = field_schema(name, field)?;
        if properties.insert(name.to_string(), schema).is_some() {
            return Err(format!("it has two fields named {name:?}"));
        }
        given.push(name.to_string());
    }
    let order = lint::natural_order(&properties, &given);
    Ok(Some(json!({
        "type": "object",
        "properties": properties,
        lint::ORDER_KEY: order,
    })))
}

/// One field's schema: its type, and the choices, bounds, default and
/// title it was given.
fn field_schema(name: &str, field: &ProposedField) -> Result<Value, String> {
    let mut options: Vec<&str> = Vec::new();
    let listed = field.options.as_deref().unwrap_or_default().split(',');
    for option in listed.map(str::trim).filter(|option| !option.is_empty()) {
        if !options.contains(&option) {
            options.push(option);
        }
    }
    if !options.is_empty() && !matches!(field.value, FieldType::String | FieldType::List) {
        return Err(format!(
            "its field {name:?} has options but is not a string or a list: options are the \
             choices of a string (a dropdown) or a list (a multi-select), comma-separated, so \
             no option can contain a comma"
        ));
    }
    let mut schema = match field.value {
        FieldType::String if !options.is_empty() => json!({"type": "string", "enum": options}),
        FieldType::String => json!({"type": "string"}),
        FieldType::Number => json!({"type": "number"}),
        FieldType::Integer => json!({"type": "integer"}),
        FieldType::Boolean => json!({"type": "boolean"}),
        FieldType::List if !options.is_empty() => json!({
            "type": "array",
            "items": {"type": "string", "enum": options},
            "uniqueItems": true,
        }),
        FieldType::List => json!({"type": "array", "items": {"type": "string"}}),
    };
    if field.multiline && field.value == FieldType::String {
        schema["format"] = json!("textarea");
    }
    let given = |text: &Option<String>| {
        text.as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    if let Some(title) = given(&field.title) {
        schema["title"] = json!(title);
    }
    if !field.description.trim().is_empty() {
        schema["description"] = json!(field.description.trim());
    }
    if matches!(field.value, FieldType::Number | FieldType::Integer) {
        for (key, bound) in [("minimum", field.minimum), ("maximum", field.maximum)] {
            if let Some(bound) = bound {
                schema[key] = bound_json(bound, field.value == FieldType::Integer);
            }
        }
        // A small range is a slider; a wide one stays a field.
        if let (Some(low), Some(high)) = (field.minimum, field.maximum)
            && high > low
            && high - low <= SLIDER_RANGE
        {
            schema["x-widget"] = json!("slider");
        }
        if let Some(unit) = given(&field.unit) {
            schema["format"] = json!(format!("unit:{unit}"));
        }
    }
    if let Some(text) = given(&field.default) {
        let value = default_value(name, field, &text)?;
        if let Some(problem) = panel_spec::schema::validate(&schema, &value).first() {
            return Err(format!(
                "its field {name:?} has a default that breaks its own schema: {}",
                problem.message
            ));
        }
        schema["default"] = value;
    }
    Ok(schema)
}

/// The widest range from `minimum` to `maximum` a proposed number gets a
/// slider for.
const SLIDER_RANGE: f64 = 100.0;

/// A bound as JSON: a whole number for an integer field or a whole bound.
fn bound_json(bound: f64, integer: bool) -> Value {
    if (integer || bound.fract() == 0.0) && bound.abs() < 9.0e15 {
        return json!(bound.round() as i64);
    }
    json!(bound)
}

/// `text`, a field's default, as a value of the field's type.
fn default_value(name: &str, field: &ProposedField, text: &str) -> Result<Value, String> {
    let wrong =
        |what: &str| format!("its field {name:?} has the default {text:?}, which is not {what}");
    match field.value {
        FieldType::String => Ok(json!(text)),
        FieldType::Number => text
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())
            .map(|number| bound_json(number, false))
            .ok_or_else(|| wrong("a number")),
        FieldType::Integer => text
            .parse::<i64>()
            .map(|number| json!(number))
            .map_err(|_| wrong("a whole number")),
        FieldType::Boolean => text
            .parse::<bool>()
            .map(|on| json!(on))
            .map_err(|_| wrong("true or false")),
        FieldType::List => Ok(json!(
            text.split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .collect::<Vec<_>>()
        )),
    }
}

/// `kinds` as a catalog, and what is wrong with them, a sentence each: the
/// kind design check, every part held to its contract and each sound's or
/// clip's length to what `ceiling` says can be made
/// ([`contracts::design_lines`]), and the catalog's own checks. What a
/// proposal and the model designer's model are both held to.
pub(crate) fn model_problems(
    kinds: &[ProposedKind],
    ceiling: Ceilings<'_>,
) -> (KindCatalog, Vec<String>) {
    model_problems_beside(&[], kinds, ceiling)
}

/// [`model_problems`], for `kinds` added to a project that keeps `kept`:
/// they may link to those, never redefine one, and only what is wrong
/// with them is said.
pub(crate) fn model_problems_beside(
    kept: &[KindDef],
    kinds: &[ProposedKind],
    ceiling: Ceilings<'_>,
) -> (KindCatalog, Vec<String>) {
    let (defs, mut problems) = kind_defs(kinds);
    for def in &defs {
        if kept.iter().any(|kind| kind.id == def.id) {
            problems.push(format!(
                "The kind {:?} is one the project keeps already: add only new kinds, and link \
                 to it by its id.",
                def.id.as_str()
            ));
        }
        if let Err(why) = lint::reserved(def) {
            problems.push(format!("The kind {:?}: {why}.", def.id.as_str()));
        }
    }
    problems.extend(contracts::design_lines(&defs, ceiling));
    let new: Vec<String> = defs.iter().map(|def| def.id.to_string()).collect();
    let (catalog, invalid) = KindCatalog::with_project(kept.iter().cloned().chain(defs).collect());
    let invalid = invalid.iter().filter(|problem| new.contains(&problem.kind));
    problems.extend(invalid.map(ToString::to_string));
    (catalog, problems)
}

/// The lint's advice on `kinds`: what each wants changed that code can't
/// settle itself, a sentence each.
pub(crate) fn kind_advice(kinds: &[ProposedKind]) -> Vec<String> {
    kinds
        .iter()
        .filter_map(|kind| kind_def(kind).ok())
        .flat_map(|def| {
            let id = def.id.to_string();
            lint::lint(&def)
                .findings
                .iter()
                .filter_map(|finding| finding.advice(&id))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The agent creator's task for `agent`: its brief, and the id and name
/// the project's panels and workflow know it by.
/// `needs` are what its kinds say its model makes ([`made_needs`]): the
/// creator hears each, whether or not a model the user can reach makes it
/// yet, so a step whose model is there gets its media stage even when a
/// sibling step's provider was declined.
pub(crate) fn starting_task(agent: &ProposedAgent, needs: &[ContentNeed]) -> String {
    let mut args = agent.create_args();
    args.needs = needs.to_vec();
    format!(
        "{}\n\nIt is one of the agents a new project starts with. Give it the id \"{}\" and the \
         name \"{}\": the project's panels and workflow name it so.",
        creator_task(&args),
        agent.id,
        agent.name
    )
}

/// The media `agent` makes, as the slots of the kinds it produces take it
/// in `catalog`: each type once, saying every slot it fills, with the
/// purpose a slot gives it. Text, which any model writes, is not a need.
pub(crate) fn made_needs(
    agent: &ProposedAgent,
    catalog: &KindCatalog,
    registry: &MimeRegistry,
) -> Vec<ContentNeed> {
    let mut needs: Vec<ContentNeed> = Vec::new();
    for kind in &agent.produces {
        for slot in kind.slots(catalog) {
            let what = format!("a {}'s {}", kind.kind, slot.name);
            let media = slot.accepts.iter().filter(|p| needs_a_model(p, registry));
            for pattern in media {
                match needs.iter_mut().find(|need| need.mime == *pattern) {
                    Some(need) => {
                        let _ = write!(need.why, " and {what}");
                        need.purpose = need.purpose.take().or_else(|| slot.purpose.clone());
                    }
                    None => needs.push(ContentNeed {
                        mime: pattern.clone(),
                        direction: Direction::Write,
                        why: format!("it makes {what}"),
                        purpose: slot.purpose.clone(),
                    }),
                }
            }
        }
    }
    needs
}

/// `agent` as a project specialist, enough to say what its kinds need.
pub(crate) fn probe(agent: &ProposedAgent) -> ProjectSpecialist {
    ProjectSpecialist {
        schema: SPECIALIST_SCHEMA,
        id: agent.id.clone(),
        name: agent.name.clone(),
        description: agent.purpose.clone(),
        read_only: agent.read_only,
        focus: agent.focus.clone(),
        needs: Vec::new(),
        route: None,
        regions: Vec::new(),
        model_reason: String::new(),
        graph: Value::Null,
        stages: Vec::new(),
        roles: Vec::new(),
        created_at: Timestamp::now(),
        consumes: agent.consumes.clone(),
        produces: agent.produces.clone(),
    }
}

/// The line saying `agent` can't run yet, when no model the user has set
/// up handles one of `needs`, and what could; `None` when they all have
/// one.
fn reach(
    agent: &ProposedAgent,
    needs: &[ContentNeed],
    snapshot: &Snapshot,
    unfit: &UnfitMarks,
) -> Option<String> {
    let mut missing = Vec::new();
    let mut could = Vec::new();
    for need in needs {
        let need = std::slice::from_ref(need);
        match stage_status(need, snapshot, unfit) {
            CapabilityStatus::Available { .. } => continue,
            CapabilityStatus::NeedsProvider { offer } => could.push(format!(
                "{} has a model that can, once you connect it",
                offer.provider.name
            )),
            CapabilityStatus::Unknown => could.push("nothing PolyWright knows of can yet".into()),
        }
        missing.extend_from_slice(need);
    }
    if missing.is_empty() {
        return None;
    }
    could.dedup();
    Some(format!(
        "- {}: no model you've set up can {}; {}.",
        agent.name,
        describe_needs(&missing),
        could.join("; ")
    ))
}

/// A kind in a line of the question: "Shot: frame (image/*); links
/// characters".
fn kind_words(kind: &ProposedKind) -> String {
    let mut words = format!("- {}", kind.name);
    let parts: Vec<String> = kind
        .parts
        .iter()
        .map(|slot| format!("{} ({})", slot.name, slot.accepts.trim()))
        .collect();
    if !parts.is_empty() {
        let _ = write!(words, ": {}", parts.join(", "));
    }
    if !kind.refs.is_empty() {
        let refs: Vec<&str> = kind.refs.iter().map(|link| link.name.as_str()).collect();
        let _ = write!(words, "; links {}", refs.join(", "));
    }
    words
}

/// `steps` in words, one a line: "- draw each frame: character -> shot, by
/// the agent frame-artist".
pub(crate) fn steps_words(steps: &[WorkflowStep]) -> String {
    steps_standing(steps, &|_| Standing::SettingUp)
}

/// [`steps_words`], a step by an agent the project does not have (as
/// `standing` says) marked with why, so no panel offers it.
fn steps_standing(steps: &[WorkflowStep], standing: &dyn Fn(&str) -> Standing) -> String {
    let lines: Vec<String> = steps
        .iter()
        .map(|step| {
            let who = step.who.trim();
            let by = match step.by {
                StepBy::Agent => match standing(who) {
                    Standing::Absent(why) => format!("by the agent {who} ({why})"),
                    _ => format!("by the agent {who}"),
                },
                StepBy::ProjectAgent => "by the Project Agent".to_string(),
                StepBy::Command => format!("by a command: {who}"),
                StepBy::User => "by the user".to_string(),
            };
            let from = step.from.join(", ");
            let to = step.to.join(", ");
            format!("- {}: {from} -> {to}, {by}", step.step.trim())
        })
        .collect();
    lines.join("\n")
}

/// The workflow the user accepted, with the agents it sets up, each still
/// being set up, as the record keeps it in words; `None` when it has
/// neither. A step by an agent the user left out of the plan (`left_out`,
/// by id) says it is not wanted. The panel designer's `workflow` input says
/// how each stands when it is read ([`standing::workflow_now`]).
pub(crate) fn workflow_words(args: &ProposeProjectArgs, left_out: &[String]) -> Option<String> {
    // Nothing is saved yet: an agent left out is not in the project.
    let left_out = left_out_standing(left_out, &|_| false);
    let standing = |id: &str| left_out(id).unwrap_or(Standing::SettingUp);
    work_words(&args.workflow, &args.agents, &standing)
}

/// `steps` and `agents` in words, each agent as `standing` says, by its id:
/// a made one plainly, one the project does not have with why, and one
/// still being set up as such; `None` when there is neither.
fn work_words(
    steps: &[WorkflowStep],
    agents: &[ProposedAgent],
    standing: &dyn Fn(&str) -> Standing,
) -> Option<String> {
    if steps.is_empty() && agents.is_empty() {
        return None;
    }
    let mut text = String::new();
    if !steps.is_empty() {
        text.push_str(&steps_standing(steps, standing));
    }
    for agent in agents {
        let purpose = agent.purpose.trim();
        let note = match standing(&agent.id) {
            Standing::Made => format!(": {purpose}"),
            Standing::Absent(why) => format!(" ({why}): {purpose}"),
            Standing::SettingUp => format!(" ({BEING_SET_UP}): {purpose}"),
        };
        let line = agent_line(
            &agent.id,
            &agent.name,
            &agent.consumes,
            &agent.produces,
            &note,
        );
        let _ = write!(text, "\n{line}");
    }
    Some(text.trim_start().to_string())
}

/// An agent in a line: "- frame-artist (Frame artist): consumes
/// character; produces shot (its frame)", then `note`.
fn agent_line(
    id: &str,
    name: &str,
    consumes: &[KindRef],
    produces: &[KindRef],
    note: &str,
) -> String {
    format!(
        "- {id} ({name}): consumes {}; produces {}{note}",
        describe_kinds(consumes),
        describe_kinds(produces)
    )
}

#[cfg(test)]
mod tests;
