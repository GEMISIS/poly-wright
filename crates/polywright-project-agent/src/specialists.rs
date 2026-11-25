//! Project specialists: from the Project Agent's `create_specialist` call to
//! a specialist saved in `.polywright/agents/`, and the Agents page's list.
//!
//! The agent creator runs as a task and answers with a
//! [`SpecialistDraft`] as JSON. PolyWright keeps its shell at "ask", holds
//! stage choices as declared, and checks the graph with the
//! backend (a dry run). A design that breaks the model rule is shown with
//! the problem, and can only be declined.
//! Saving it is a two-way door: the user's preferences may let the Project
//! Agent save a specialist that only reads, as a recorded assumption, but
//! one that can change files or run commands, or one the backend found
//! problems with, is always proposed to the user, who accepts or declines
//! it. The `create_specialist` call is answered once the design is
//! proposed, and the user's answer reaches the Project Agent later, as a
//! message: nothing holds the conversation while they decide. The proposal
//! is kept with the project until it is answered
//! ([`crate::waiting`]).

use std::sync::Arc;

use polywright_backend::SpecialistDefinition;
use polywright_backend::tools::CreateSpecialistArgs;
use polywright_core::capability::{ContentNeed, Direction};
use polywright_core::clock::Timestamp;
use polywright_core::conversation::NoticeTone;
use polywright_core::creation::AgentOutcome;
use polywright_core::decision::{
    DecidedBy, DecisionCategory, DecisionRecord, DecisionStatus, Door, Impact,
};
use polywright_core::hookup::Hookup;
use polywright_core::kind::{KindCatalog, KindRef};
use polywright_core::specialist::{AgentSummary, ProjectSpecialist};
use polywright_core::worker::{Event, NoticeLevel, Subject};
use polywright_core::{ConversationId, DecisionId, SpecialistProposalId};
use serde_json::Value;

use crate::agent_design::SetUp;
use crate::calls::agent_decision;
use crate::policy;
use crate::service::Service;
use crate::tasks::{After, Caller};
use crate::turn::{REVERT_BY_ASKING, STOPPED};

/// A design waiting for the user to accept or decline it.
#[derive(Debug, Clone)]
pub(crate) struct Proposed {
    /// The create_specialist call that asked for it, or the proposal that
    /// set the agent up.
    pub(crate) caller: Caller,
    /// What accepting it saves.
    pub(crate) specialist: ProjectSpecialist,
    /// Which model it routes to, in words for the Project Agent.
    pub(crate) routing: String,
    /// The hookup of a block accepting it saves ([`crate::agent_design`]):
    /// `specialist` only says what it reads and makes.
    pub(crate) hookup: Hookup,
    /// For a hooked-up agent with a blueprint of its own
    /// ([`crate::own_blueprint`]), that blueprint, saved beside its hookup.
    pub(crate) manifest: Option<String>,
}

/// The tools that change files or run commands.
pub(crate) const CHANGING_TOOLS: [&str; 4] = ["write_file", "edit_file", "shell", "bash"];

/// The most characters a project specialist's id may have.
pub(crate) const MAX_ID_CHARS: usize = 40;

/// What the Project Agent is told to do after a design it cannot use.
pub(crate) const RETRY: &str = "Call create_specialist again with a clearer purpose, or carry on with the specialists you have.";

/// How the user's answer to a proposed specialist starts, when it comes to
/// the Project Agent as a message.
pub(crate) const ANSWERED: &str = "About the specialist you proposed with create_specialist:";

/// What a command about a proposal that is no longer open is told.
pub(crate) const NO_PROPOSAL: &str = "That specialist is no longer waiting for an answer.";

/// Why a built-in specialist cannot be removed.
pub(crate) const BUILT_IN: &str = "Built-in specialists can't be removed.";

/// How a saved specialist is undone.
pub(crate) const REMOVE_IT: &str = "Remove it on the Agents page.";

/// Why an agent was saved without asking, when the user's autonomy allows it.
const ALLOWED_BY_AUTONOMY: &str = "The user's autonomy setting lets the Project Agent add \
    it: it works in its own copy of the project, its changes land with undo, and it can be \
    removed.";

/// Why an agent was saved without asking, when its structure was accepted.
const ACCEPTED_WITH_STRUCTURE: &str = "The user accepted it with the project's structure: \
    it works in its own copy of the project, its changes land with undo, and it can be \
    removed.";

impl Service {
    /// create_specialist: run the agent creator as a task. Its design comes
    /// back to [`Service::designed`], and the call waits until it is saved
    /// or proposed to the user.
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
        // Every agent is a hookup of a block ([`crate::agent_design`]).
        let after = After::Design;
        match self.set_up(&args, None) {
            SetUp::Maker(asked) => {
                let begun = self.begin_maker((id, call), after, (&args, None), asked);
                begun.map(|_| None)
            }
            SetUp::Project(made) => {
                let caller = Caller {
                    conversation: id.clone(),
                    call: call.to_owned(),
                    after,
                };
                self.hook_up_later(caller, *made);
                Ok(None)
            }
            SetUp::Refused(why) => Err(format!("No agent can be set up for this: {why}. {RETRY}")),
        }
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
            .chain([
                &self.catalog.agent_maker,
                &self.catalog.provider_scout,
                &self.catalog.limit_scout,
            ])
            .any(|known| known.id == id);
        built_in.then(|| format!("its id \"{id}\" is a built-in specialist's."))
    }

    /// Write the new agent, the hookup of a block `hookup`, into the
    /// project: the whole of it but for its own blueprint, `manifest`, when
    /// it has one, saved first.
    fn write_agent(
        &self,
        (hookup, manifest): (&Hookup, Option<&str>),
    ) -> Result<(), polywright_core::store::StoreError> {
        if let Some(manifest) = manifest {
            self.keep_own(hookup, manifest)?;
        }
        // An agent saved with a graph of its own, set up again under its
        // id, is kept as a converted one is: Go back undoes it.
        if let Some(old) = self.project_specialist(&hookup.id) {
            self.store.keep_old_agent(&old)?;
        }
        self.store.save_hookup(hookup)
    }

    /// [`Service::propose`], for an agent saved as `hookup` when it is one
    /// ([`crate::agent_design`]), with its own blueprint `manifest` when it
    /// has one: `specialist` is then what it reads and makes, as the lists
    /// show it.
    pub(crate) fn propose_as(
        self: &Arc<Self>,
        caller: &Caller,
        specialist: ProjectSpecialist,
        routing: String,
        hookup: Hookup,
        manifest: Option<String>,
    ) {
        let id = &self.design_home(&self.state(), caller);
        let changes = !specialist.read_only;
        // One the user accepted with a structure is theirs already.
        let accepted = self.state().accepted_agents.remove(&specialist.id);
        if accepted || policy::accept_specialist(&self.preferences(), changes) {
            let written = (&hookup, manifest.as_deref());
            if let Err(error) = self.write_agent(written) {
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
                    match accepted {
                        true => ACCEPTED_WITH_STRUCTURE,
                        false => ALLOWED_BY_AUTONOMY,
                    }
                    .to_string(),
                    (DecisionCategory::Code, impact),
                    REMOVE_IT.to_string(),
                ),
            );
            self.emit(Event::Agents(self.agent_summaries()));
            self.agent_panels(&specialist);
            let how = match accepted {
                true => "Saved it: the user accepted it with the structure",
                false => "Saved it as an assumption, as the user's autonomy setting allows",
            };
            let output = saved(&specialist, &routing, how);
            return self.answer_design(caller, output, false);
        }
        let proposal = SpecialistProposalId::generate();
        let proposed = Proposed {
            caller: caller.clone(),
            specialist: specialist.clone(),
            routing,
            hookup,
            manifest,
        };
        // Kept until it is answered, so a close never throws the design
        // away ([`crate::waiting`]).
        self.keep_proposal(&proposal, &proposed);
        self.state().proposals.insert(proposal.clone(), proposed);
        // An agent the project starts with now waits for the user, not for
        // its creator ([`crate::setup_agents`]).
        if let After::Starting(agent) = &caller.after {
            self.agent_came_out(&agent.id, AgentOutcome::AwaitingApproval);
        }
        // A design with problems never gets here: it goes back to the
        // agent creator, or the user is told it failed.
        self.emit(Event::SpecialistProposed {
            proposal,
            specialist: specialist.clone(),
            issues: Vec::new(),
        });
        // The create_specialist call does not wait for the user: its turn
        // goes on, and their answer comes later as a message
        // ([`Service::answer_proposal`]). In live run 8 (2026-11-11) the
        // call waited, so a message sent meanwhile got no turn for 15
        // minutes, and /stop said nothing was running.
        if caller.waits() {
            let output = waiting(&specialist);
            self.complete(&caller.conversation, &caller.call, output, false);
        }
    }

    /// Give the user's answer to a proposal, `output`, to what asked for
    /// it: setting up, for an agent the project starts with; otherwise the
    /// Project Agent, as a message of its own ([`Service::tell_later`]),
    /// since its call was answered when the design was proposed.
    fn answer_proposal(self: &Arc<Self>, caller: &Caller, output: String) {
        if let After::Starting(_) = caller.after {
            return self.answer_design(caller, output, false);
        }
        self.tell_later(format!("{ANSWERED} {output}"));
    }

    /// AcceptSpecialist: save the proposed specialist, list it, and tell the
    /// Project Agent its id.
    pub(crate) fn accept_specialist(self: &Arc<Self>, proposal: &SpecialistProposalId) {
        let subject = Subject::Specialist(proposal.clone());
        let Some(proposed) = self.state().proposals.get(proposal).cloned() else {
            return self.refuse_with(NoticeLevel::Warning, subject, NO_PROPOSAL.to_string());
        };
        let specialist = ProjectSpecialist {
            stages: Vec::new(),
            created_at: Timestamp::now(),
            ..proposed.specialist
        };
        let written = (&proposed.hookup, proposed.manifest.as_deref());
        if let Err(error) = self.write_agent(written) {
            let message = format!("Couldn't save the specialist: {error}");
            return self.refuse_with(NoticeLevel::Error, subject, message);
        }
        self.state().proposals.remove(proposal);
        self.forget_proposal(proposal);
        let id = &self.design_home(&self.state(), &proposed.caller);
        self.answered_proposal(id, &specialist, DecisionStatus::Accepted);
        // The accept's own answer: the agent list that follows can't say
        // which proposal it saved, since a redesign keeps an agent's id.
        self.emit(Event::SpecialistAccepted {
            proposal: proposal.clone(),
        });
        self.emit(Event::Agents(self.agent_summaries()));
        self.agent_panels(&specialist);
        let output = saved(&specialist, &proposed.routing, "The user accepted it");
        self.answer_proposal(&proposed.caller, output);
    }

    /// DeclineSpecialist: drop the proposal and tell the Project Agent.
    pub(crate) fn decline_specialist(self: &Arc<Self>, proposal: &SpecialistProposalId) {
        let Some(proposed) = self.state().proposals.remove(proposal) else {
            let subject = Subject::Specialist(proposal.clone());
            return self.refuse_with(NoticeLevel::Warning, subject, NO_PROPOSAL.to_string());
        };
        self.forget_proposal(proposal);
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
        self.answer_proposal(&proposed.caller, output);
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
        // Either of the project's own: saved with a graph, or hooked up.
        let Some(specialist) = self.maker(id) else {
            let message = format!("There's no specialist called \"{id}\" in this project.");
            return self.refuse_with(NoticeLevel::Warning, Subject::Settings, message);
        };
        // Its old file, kept from before it was updated, goes with it.
        let removed = self
            .store
            .remove_specialist(id)
            .and_then(|()| self.store.remove_old_agent(id));
        if let Err(error) = removed {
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
        self.agent_panels(&specialist);
    }

    /// The built-in specialists, then the project's own, each with the model
    /// it routes to and whether its needs are met now, then those installed
    /// in Leviath.
    pub(crate) fn agent_summaries(&self) -> Vec<AgentSummary> {
        self.agent_summaries_with(&self.leviath_agents())
    }

    /// [`Service::agent_summaries`], with what Leviath has installed as
    /// `listed`.
    pub(crate) fn agent_summaries_with(
        &self,
        listed: &[polywright_backend::BlueprintAgent],
    ) -> Vec<AgentSummary> {
        let mut list: Vec<AgentSummary> = self
            .catalog
            .specialists
            .iter()
            .map(|specialist| AgentSummary {
                // One whose models are picked for each task says so where
                // its model would be.
                models_note: models_note(specialist),
                id: specialist.id.clone(),
                name: specialist.name.clone(),
                description: specialist.description.clone(),
                built_in: true,
                read_only: specialist.read_only,
                needs: Vec::new(),
                route: None,
                status: None,
                stages: Vec::new(),
                installed: None,
                update: None,
            })
            .collect();
        // One saved in the old format lists what its kinds need, and no
        // model or stage: it no longer runs, and its offer to update or
        // recreate it says so ([`Service::offer_updates`]).
        let kinds = self.kinds().ok();
        list.extend(self.project_specialists().into_iter().map(|specialist| {
            let needs = match &kinds {
                Some((catalog, registry)) => specialist.content_needs(catalog, registry),
                None => specialist.needs.clone(),
            };
            AgentSummary {
                models_note: None,
                id: specialist.id,
                name: specialist.name,
                description: specialist.description,
                built_in: false,
                read_only: specialist.read_only,
                needs,
                route: None,
                status: None,
                stages: Vec::new(),
                installed: None,
                update: None,
            }
        }));
        // Then those hooked up to a block, read from their hookups.
        list.extend(self.hooked_summaries(kinds.as_ref()));
        list.extend(self.installed_summaries(listed));
        // What an old agent can become, offered and never done here.
        self.offer_updates(&mut list, kinds.as_ref());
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
        at: Timestamp::now(),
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
pub(crate) fn saved(specialist: &ProjectSpecialist, routing: &str, how: &str) -> String {
    format!(
        "{how}: the specialist \"{}\" is saved for this project. Run it with run and the \
         agent \"{}\". {routing}",
        specialist.name, specialist.id
    )
}

/// The create_specialist result once its design is proposed to the user.
fn waiting(specialist: &ProjectSpecialist) -> String {
    format!(
        "Proposed the specialist \"{}\" (id \"{}\") to the user, who accepts or declines it on \
         its card. It is not saved yet, so don't dispatch it. Their answer comes to you as a \
         message: until then, tell them it waits for their answer, and carry on with anything \
         that doesn't need it.",
        specialist.name, specialist.id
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

/// `needs` in words, such as "read model/stl (it reads the meshes)".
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

/// Every stage of `graph`.
pub(crate) fn stages(graph: &Value) -> &[Value] {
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

/// How `definition`'s models are picked, when it names none of its own
/// ([`SpecialistDefinition::models_per_task`]): the media editor's.
pub(crate) fn models_note(definition: &SpecialistDefinition) -> Option<String> {
    let note = polywright_agents::media_editor::MODELS_NOTE;
    definition.models_per_task().then(|| note.to_owned())
}

#[cfg(test)]
mod tests;
