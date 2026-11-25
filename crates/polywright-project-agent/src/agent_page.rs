//! An agent's page, as the service answers it: the agent's definition,
//! where it stands, the models each stage can run on, and its versions
//! ([`polywright_core::agent_page`]); and the changes the user makes there.
//!
//! A project agent is read from its file; a built-in one from the catalog,
//! and one installed in Leviath from there ([`crate::leviath_agents`]), in
//! the same shape, so the page reads them alike. Where each stage stands
//! is the Agents page's own summary of it, and the models each can run on
//! come from the catalog through `find_models`
//! ([`polywright_core::capability::choices`]).
//!
//! **Changes.** A change from the page, or going back to a kept version,
//! gets the check the agent creator's designs get ([`Service::drafted`]):
//! PolyWright's repairs, the models against what each stage handles, and
//! Leviath's dry run of the graph. One it finds problems with is refused
//! with them in plain words, and nothing is written. One that passes is
//! saved, kept as a version ([`polywright_core::agent_versions`]) after
//! the agent as it was, so it can be undone, and recorded as the user's
//! decision.

use std::sync::Arc;

use polywright_backend::SpecialistDefinition;
use polywright_backend::tools::{CreateSpecialistArgs, SpecialistDraft};
use polywright_core::agent_page::{AgentPage, AgentPageCommand, AgentPageEvent, StageChoices};
use polywright_core::agent_versions::{self, AgentChange};
use polywright_core::capability::choices::stage_options;
use polywright_core::capability::lookup::ModelSnapshot;
use polywright_core::clock::Timestamp;
use polywright_core::decision::{DecisionCategory, DecisionStatus, Door, Impact};
use polywright_core::specialist::{
    ProjectSpecialist, SPECIALIST_SCHEMA, StageModels, stage_models,
};
use polywright_core::worker::Event;

use crate::designing::{By, Unusable};
use crate::repair;
use crate::service::Service;
use crate::specialists::{RETRY, user_decision};

/// Why a built-in agent's page can't change it.
pub(crate) const BUILT_IN: &str =
    "Built-in agents come with PolyWright, so they can't be changed here.";

/// What a change to an agent with no name is told.
pub(crate) const NO_NAME: &str = "Give the agent a name.";

/// What going back to a version that is no longer kept is told.
pub(crate) const NO_VERSION: &str = "That version is no longer kept on this machine.";

/// How a change made on an agent's page is undone.
pub(crate) const UNDO_IT: &str = "Undo it on the agent's page, or go back to an earlier version.";

/// What going back to PolyWright's design says.
pub(crate) const BACK_TO_DESIGN: &str = "Went back to the design PolyWright made";

impl Service {
    /// A request from an agent's page, on its own task.
    pub(crate) fn agent_page(self: &Arc<Self>, command: AgentPageCommand) {
        self.spawn(Box::new(move |service| match command {
            AgentPageCommand::Load(agent) => service.emit_page(&agent),
            AgentPageCommand::Save { agent, summary } => {
                let id = agent.id.clone();
                let changed = service.change_agent(*agent, &summary);
                service.answer_change(&id, changed);
            }
            AgentPageCommand::Restore { agent, seq } => {
                let changed = service.restore_agent(&agent, seq);
                service.answer_change(&agent, changed);
            }
            AgentPageCommand::Install {
                agent,
                name,
                replace,
            } => service.install_agent(&agent, &name, replace.as_deref()),
            AgentPageCommand::Uninstall {
                agent,
                name,
                digest,
            } => service.uninstall_agent(&agent, &name, &digest),
        }));
    }

    /// Show the agent `id`'s page, or say why it can't be shown.
    pub(crate) fn emit_page(&self, id: &str) {
        let event = match self.agent_page_now(id) {
            Ok(page) => AgentPageEvent::Loaded(Box::new(page)),
            Err(problems) => AgentPageEvent::Refused {
                agent: id.to_string(),
                problems,
            },
        };
        self.emit(Event::AgentPage(event));
    }

    /// Tell the page of the agent `id` how its change went: the agent as
    /// it is now, with the list it is in, or why nothing changed.
    fn answer_change(&self, id: &str, changed: Result<AgentPage, Vec<String>>) {
        let event = match changed {
            Ok(page) => {
                self.emit(Event::Agents(self.agent_summaries()));
                AgentPageEvent::Saved(Box::new(page))
            }
            Err(problems) => AgentPageEvent::Refused {
                agent: id.to_string(),
                problems,
            },
        };
        self.emit(Event::AgentPage(event));
    }

    /// The agent `id`'s page: a built-in agent's, else the project's own,
    /// else one installed in Leviath; that there is no such agent
    /// otherwise.
    pub(crate) fn agent_page_now(&self, id: &str) -> Result<AgentPage, Vec<String>> {
        let missing = || vec![gone(id)];
        // What Leviath has installed, read once for the whole page.
        let listed = self.leviath_agents();
        let summary = self
            .agent_summaries_with(&listed)
            .into_iter()
            .find(|summary| summary.id == id);
        let page = match (self.catalog.specialist(id), self.project_specialist(id)) {
            (Some(definition), _) => summary.map(|summary| AgentPage {
                specialist: built_in(definition),
                built_in: true,
                summary,
                stages: Vec::new(),
                versions: Vec::new(),
                installed: None,
                can_save: false,
                saved_as: None,
            }),
            (None, Some(specialist)) => summary.map(|summary| AgentPage {
                stages: self.stage_choices(&specialist),
                versions: agent_versions::list(&self.project.root, id),
                specialist,
                built_in: false,
                summary,
                installed: None,
                can_save: self.backend.keeps_blueprints(),
                saved_as: self.saved_as(id, &listed),
            }),
            (None, None) => match self.hooked(id) {
                // One hooked up to a block: what its hookup reads and makes.
                Some(hookup) => summary.and_then(|listed| self.hooked_page(&hookup, listed)),
                None => self.installed_page(id, &listed),
            },
        };
        page.ok_or_else(missing)
    }

    /// The models each of `specialist`'s stages can run on; none when the
    /// project's kinds or the catalog can't be read.
    fn stage_choices(&self, specialist: &ProjectSpecialist) -> Vec<StageChoices> {
        let Ok((kinds, registry)) = self.kinds() else {
            return Vec::new();
        };
        let Ok((models, providers, order)) = self.snapshot() else {
            return Vec::new();
        };
        let snapshot = ModelSnapshot {
            models,
            providers,
            order,
            unfit: self.unfit_marks().unfit,
            mime_rows: ModelSnapshot::rows_of(&registry),
        };
        repair::stage_needs_for(specialist, &specialist.graph, &kinds, &registry)
            .into_iter()
            .map(|need| StageChoices {
                models: stage_options(&need, &snapshot),
                needs: need.content(),
                stage: need.stage,
            })
            .collect()
    }

    /// Go back to the agent `id`'s version `seq`, checked as any change is.
    fn restore_agent(&self, id: &str, seq: u64) -> Result<AgentPage, Vec<String>> {
        let root = &self.project.root;
        let versions = agent_versions::list(root, id);
        let kept = agent_versions::load(root, id, seq)
            .and_then(|text| toml::from_str::<ProjectSpecialist>(&text).ok());
        let (Some(agent), Some(version)) = (kept, versions.iter().find(|v| v.seq == seq)) else {
            return Err(vec![NO_VERSION.to_string()]);
        };
        let summary = match version.by {
            AgentChange::Designed => BACK_TO_DESIGN.to_string(),
            AgentChange::You | AgentChange::Earlier => format!("Went back to version {seq}"),
        };
        self.change_agent(agent, &summary)
    }

    /// Save `agent`, changed as `summary` says, once it passes the design
    /// check: the agent as it was is kept as a version first, the change
    /// after it, and the change is recorded as the user's decision. Returns
    /// its page, or what to fix.
    fn change_agent(
        &self,
        agent: ProjectSpecialist,
        summary: &str,
    ) -> Result<AgentPage, Vec<String>> {
        if self.catalog.specialist(&agent.id).is_some() {
            return Err(vec![BUILT_IN.to_string()]);
        }
        let id = agent.id.clone();
        // A hookup of a block has no stage or model of its own to change.
        if self.hooked(&id).is_some() {
            return Err(vec![crate::agent_design::listed::HOOKED.to_string()]);
        }
        let Some(current) = self.project_specialist(&id) else {
            return Err(vec![gone(&id)]);
        };
        // A stage whose models the user changed names its own from now on.
        let mut agent = agent;
        let before = stage_models(&current.graph);
        let after = stage_models(&agent.graph);
        agent.roles.retain(|role| {
            let models = |stages: &[StageModels]| {
                let stage = stages.iter().find(|stage| stage.stage == role.stage);
                stage.map(|stage| stage.models.clone())
            };
            models(&before) == models(&after)
        });
        let checked = ProjectSpecialist {
            stages: Vec::new(),
            created_at: current.created_at,
            ..self.check_agent(agent)?
        };
        let root = &self.project.root;
        // The agent as it was, unless a version holds it: PolyWright's
        // design when nothing was kept yet.
        let by = match agent_versions::list(root, &id).is_empty() {
            true => AgentChange::Designed,
            false => AgentChange::Earlier,
        };
        self.keep_version(&current, by, "");
        if let Err(error) = self.store.save_specialist(&checked) {
            return Err(vec![format!("Couldn't save the agent: {error}")]);
        }
        self.keep_version(&checked, AgentChange::You, summary);
        let impact = match checked.read_only {
            true => Impact::Low,
            false => Impact::High,
        };
        let record = user_decision(
            None,
            format!("Changed the agent \"{}\"", checked.name),
            summary.to_string(),
            (Door::TwoWay, DecisionCategory::Code, impact),
            DecisionStatus::Accepted,
            Some(UNDO_IT.to_string()),
        );
        self.record_decision(&mut self.state(), record);
        self.agent_page_now(&id)
    }

    /// `agent` as the design check leaves it, or what it found wrong, in
    /// plain words.
    fn check_agent(&self, agent: ProjectSpecialist) -> Result<ProjectSpecialist, Vec<String>> {
        if agent.name.trim().is_empty() {
            return Err(vec![NO_NAME.to_string()]);
        }
        let args = CreateSpecialistArgs {
            purpose: agent.description.clone(),
            needs: Vec::new(),
            read_only: false,
            consumes: agent.consumes.clone(),
            produces: agent.produces.clone(),
            focus: agent.focus.clone(),
        };
        let roles = agent.roles;
        let draft = SpecialistDraft {
            id: agent.id.clone(),
            name: agent.name.trim().to_string(),
            description: agent.description.trim().to_string(),
            read_only: agent.read_only,
            focus: agent.focus,
            needs: agent.needs,
            model_reason: agent.model_reason.trim().to_string(),
            consumes: agent.consumes,
            produces: agent.produces,
            regions: agent.regions,
            stages: agent.stages,
            graph: agent.graph,
        };
        let answer = serde_json::to_string(&draft).expect("a draft is JSON");
        // The user wrote this design: the models it names are theirs, and
        // the role-list check is not held against it ([`Design::by_creator`]).
        match self.drafted(&args, Some(&draft.id), &answer, By::User(&roles)) {
            Ok(design) if design.issues.is_empty() => Ok(design.specialist),
            Ok(design) => Err(design.issues.iter().map(|issue| plain(issue)).collect()),
            Err(Unusable::Design(problem) | Unusable::Elsewhere(problem)) => {
                Err(vec![plain(&problem)])
            }
        }
    }

    /// Keep `agent`'s file as its newest version, by `by`, saying
    /// `summary`. A version that can't be written is logged, never in the
    /// way of the change.
    pub(crate) fn keep_version(&self, agent: &ProjectSpecialist, by: AgentChange, summary: &str) {
        if !self.store.exists() {
            return;
        }
        let text = toml::to_string_pretty(agent)
            .expect("a project specialist holds only TOML-representable values");
        let root = &self.project.root;
        if let Err(error) = agent_versions::record(root, &agent.id, &text, by, summary) {
            tracing::warn!(%error, agent = %agent.id, "an agent's version could not be kept");
        }
    }
}

/// What a page is told of the agent `id` once there is none.
fn gone(id: &str) -> String {
    format!("There's no agent called \"{id}\" in this project any more.")
}

/// A problem the design check found, in words for the user rather than the
/// agent creator: what to do on the page, not which tool to call.
pub(crate) fn plain(problem: &str) -> String {
    let problem = problem.trim().trim_end_matches(RETRY).trim_end();
    let unfit = problem
        .strip_prefix("Blueprint stage '")
        .and_then(|rest| rest.split_once("' declares models that are not configured or capable"))
        .zip(problem.split_once("A compatible model is available as "));
    if let Some(((stage, _), (_, model))) = unfit {
        let model = model.split(';').next().unwrap_or_default().trim();
        return format!(
            "The {stage} stage's models can't handle what it works with. {model} can: choose it \
             in the stage's models."
        );
    }
    problem
        .replace(
            "Try create_specialist again once it is reachable.",
            "Try again once it's running.",
        )
        .replace("The agent creator's design cannot be used: ", "")
        .replace("The agent creator's answer was not", "This is not")
}

/// A built-in agent in the shape of a project one's file: its name,
/// description and graph; nothing it was designed with.
fn built_in(definition: &SpecialistDefinition) -> ProjectSpecialist {
    ProjectSpecialist {
        schema: SPECIALIST_SCHEMA,
        id: definition.id.clone(),
        name: definition.name.clone(),
        description: definition.description.clone(),
        read_only: definition.read_only,
        focus: None,
        needs: Vec::new(),
        consumes: Vec::new(),
        produces: Vec::new(),
        regions: Vec::new(),
        route: None,
        model_reason: crate::specialists::models_note(definition).unwrap_or_default(),
        graph: definition.graph.clone(),
        stages: Vec::new(),
        roles: definition.roles.clone(),
        created_at: Timestamp::UNIX_EPOCH,
    }
}
