//! An agent saved for every project, seen from another project: listed,
//! shown, and hooked up to this project's kinds from a gesture on its page.
//!
//! What was saved is the agent's hookup ([`super::save`]), which names the
//! pieces of its own project's kind. Here it is hooked up to one of this
//! project's kinds as an agent is converted ([`transplant`]): its
//! instructions and fixed values are kept, each piece it read or landed on
//! is taken from the kind's piece of the same name where there is one,
//! the rest is wired as names and types settle
//! ([`crate::hookup::complete`]), and the result is held to the same check
//! as any hookup ([`crate::hookup::check()`]). Its page lists each of the
//! project's kinds with what the agent would lack there
//! ([`Service::shared_fits`]); a Use the check refuses is refused with
//! those words, and nothing is written.
//!
//! The agent it becomes is this project's own, under the shared name: a
//! preset becomes a hookup of the block, so it keeps working whatever
//! happens to the preset; a copy installed in Leviath is run by its name,
//! as installed.

use leviath_core::mime::MimeRegistry;
use polywright_backend::BlueprintAgent;
use polywright_core::agent_page::{AgentPage, AgentPageEvent, Fit};
use polywright_core::decision::{DecisionCategory, DecisionStatus, Door, Impact};
use polywright_core::hookup::{Hookup, InputPieces, PieceRef};
use polywright_core::kind::{KindCatalog, KindId};
use polywright_core::saved_agents::{LeviathCopy, SavedAgent};
use polywright_core::specialist::AgentSummary;
use polywright_core::worker::Event;

use super::shown_as;
use crate::agent_design::listed::models_note;
use crate::hookup::check::project_check;
use crate::hookup::{BlueprintShape, check, complete, find};
use crate::run::block_named;
use crate::service::Service;
use crate::specialists::{changes_things, user_decision};

/// A preset saved for every project: its name, what was recorded, and its
/// hookup.
type Preset = (String, SavedAgent, Hookup);

/// `template`, an agent for every project whose blueprint `shape`
/// describes, hooked up to items of `kind` in a project whose kinds are
/// `catalog`; or everything it would lack there.
pub(crate) fn transplant(
    template: &Hookup,
    kind: &KindId,
    shape: &BlueprintShape,
    (catalog, registry): (&KindCatalog, &MimeRegistry),
) -> Result<Hookup, Vec<String>> {
    let mut hookup = Hookup::new(
        &template.id,
        &template.name,
        &template.blueprint,
        kind.clone(),
    );
    hookup.description.clone_from(&template.description);
    hookup.with.clone_from(&template.with);
    let here = |at: &PieceRef| {
        let moved = PieceRef {
            kind: kind.clone(),
            ..at.clone()
        };
        find(catalog, kind, &moved).is_ok().then_some(moved)
    };
    for (name, pieces) in &template.inputs {
        let moved: Option<Vec<PieceRef>> = pieces.pieces().iter().map(here).collect();
        if let Some(Ok(moved)) = moved.map(InputPieces::new) {
            hookup.inputs.insert(name.clone(), moved);
        }
    }
    for (name, at) in &template.outputs {
        if let Some(moved) = here(at) {
            hookup.outputs.insert(name.clone(), moved);
        }
    }
    let hookup = complete(&hookup, shape, catalog, registry);
    let mut problems = check(&hookup, shape, catalog, registry);
    let unlanded = template.outputs.iter();
    let unlanded = unlanded.filter(|(name, _)| !hookup.outputs.contains_key(*name));
    problems.extend(unlanded.map(|(name, at)| {
        format!(
            "what it makes as `{name}` landed on `{}` where it was made, and `{kind}` has no \
             piece that takes it",
            at.piece
        )
    }));
    match problems.is_empty() {
        true => Ok(hookup),
        false => Err(problems),
    }
}

/// `template`, an agent for every project that works on a project as a
/// whole, hooked up to this one; or what is wrong with it.
fn whole(template: &Hookup, shape: &BlueprintShape) -> Result<Hookup, Vec<String>> {
    let mut hookup = Hookup::for_project(&template.id, &template.name, &template.blueprint);
    hookup.description.clone_from(&template.description);
    hookup.with.clone_from(&template.with);
    hookup.inputs.clone_from(&template.inputs);
    hookup.outputs.clone_from(&template.outputs);
    let problems = project_check(&hookup, shape);
    match problems.is_empty() {
        true => Ok(hookup),
        false => Err(problems),
    }
}

/// How a preset is listed: kept by PolyWright, saved from a project.
fn preset_copy(name: &str, saved: &SavedAgent) -> LeviathCopy {
    LeviathCopy {
        name: name.to_owned(),
        digest: saved.digest.clone(),
        version: String::new(),
        saved: true,
        preset: true,
    }
}

impl Service {
    /// The presets saved for every project that this project lists: none
    /// saved from one of its own agents, or named as one of them or as a
    /// built-in.
    fn presets(&self) -> Vec<Preset> {
        let root = self.project.root.display().to_string();
        let own = self.own_ids();
        let saved = self.user_settings().saved_agents.into_iter();
        let listed = saved.filter_map(|(name, saved)| {
            let template = saved.template().filter(|_| saved.is_preset())?;
            let here = saved.project == root && own.contains(&saved.agent);
            let named = own.contains(&name) || self.catalog.specialist(&name).is_some();
            (!here && !named).then_some((name, saved, template))
        });
        listed.collect()
    }

    /// The presets this project lists, as the Agents page lists them.
    pub(crate) fn preset_summaries(&self) -> Vec<AgentSummary> {
        let presets = self.presets();
        presets.iter().map(preset_summary).collect()
    }

    /// The page of the preset `id`: the block it runs, and how it can be
    /// hooked up to this project.
    pub(crate) fn preset_page(&self, id: &str) -> Option<AgentPage> {
        let presets = self.presets();
        let preset = presets.iter().find(|(name, ..)| name == id)?;
        let (template, declared) = preset_template(preset)?;
        let summary = preset_summary(preset);
        let mut specialist = shown_as((id, &summary.name), &summary.description, &declared.graph);
        specialist.read_only = summary.read_only;
        specialist.model_reason = format!("{}.", models_note(&template));
        Some(AgentPage {
            specialist,
            built_in: false,
            installed: Some(preset_copy(id, &preset.1)),
            share: None,
            fits: self.shared_fits(&template, &declared.shape),
            summary,
        })
    }

    /// Each way the installed `agent` can be hooked up here, when it was
    /// saved from a project: none for one installed another way, which
    /// is dispatched as installed.
    pub(crate) fn installed_fits(&self, agent: &BlueprintAgent) -> Vec<Fit> {
        let Some(template) = self.saved_template(agent) else {
            return Vec::new();
        };
        let shape = BlueprintShape::of_graph(&agent.name, &agent.graph);
        self.shared_fits(&template, &shape)
    }

    /// Each way `template`, an agent for every project whose blueprint
    /// `shape` describes, can be hooked up here: one for the project as a
    /// whole, for an agent that works on one; else one for each of the
    /// project's kinds. Each says what it would lack.
    pub(crate) fn shared_fits(&self, template: &Hookup, shape: &BlueprintShape) -> Vec<Fit> {
        if template.for_kind.is_none() {
            return vec![Fit {
                kind: None,
                problems: whole(template, shape).err().unwrap_or_default(),
            }];
        }
        let Ok((catalog, registry)) = self.kinds() else {
            return Vec::new();
        };
        let kinds = catalog.kinds().into_iter();
        let kinds = kinds.filter(|kind| !KindCatalog::is_core(kind.id.as_str()));
        let fits = kinds.map(|kind| {
            let hooked = transplant(template, &kind.id, shape, (&catalog, &registry));
            Fit {
                kind: Some(kind.id.to_string()),
                problems: hooked.err().unwrap_or_default(),
            }
        });
        fits.collect()
    }

    /// The hookup the installed `agent` was saved with, under its name
    /// here, while Leviath has the revision PolyWright saved.
    fn saved_template(&self, agent: &BlueprintAgent) -> Option<Hookup> {
        let settings = self.user_settings();
        let saved = settings.saved_agents.get(&agent.name);
        let saved = saved.filter(|saved| saved.digest == agent.digest)?;
        let mut template = saved.template()?;
        template.id.clone_from(&agent.name);
        template.blueprint.clone_from(&agent.name);
        Some(template)
    }

    /// The agent for every project `id`, as this project would hook it up:
    /// its hookup as saved, and what its blueprint declares.
    fn shared_template(&self, id: &str) -> Option<(Hookup, BlueprintShape)> {
        let presets = self.presets();
        if let Some(preset) = presets.iter().find(|(name, ..)| name == id) {
            let (template, declared) = preset_template(preset)?;
            return Some((template, declared.shape));
        }
        let agent = self.installed_agent(id)?;
        let template = self.saved_template(&agent)?;
        Some((
            template,
            BlueprintShape::of_graph(&agent.name, &agent.graph),
        ))
    }

    /// Use: hook the agent for every project `agent` up to this project,
    /// for items of `kind`; then show the page of the agent it became, or
    /// say what it lacks.
    pub(crate) fn use_shared(&self, agent: &str, kind: Option<&str>) {
        match self.hook_shared(agent, kind) {
            Ok(()) => {
                self.emit(Event::Agents(self.agent_summaries()));
                self.emit_page(agent);
            }
            Err(problems) => self.emit(Event::AgentPage(AgentPageEvent::Refused {
                agent: agent.to_owned(),
                problems,
            })),
        }
    }

    /// Hook `agent` up for items of `kind`, and save it as this project's
    /// own; or say why not.
    fn hook_shared(&self, agent: &str, kind: Option<&str>) -> Result<(), Vec<String>> {
        let Some((template, shape)) = self.shared_template(agent) else {
            return Err(vec![format!(
                "There's no agent called \"{agent}\" for every project to use here any more."
            )]);
        };
        let hookup = match (&template.for_kind, kind) {
            (None, _) => whole(&template, &shape)?,
            (Some(_), None) => {
                return Err(vec!["Pick the kind whose items it works on.".to_owned()]);
            }
            (Some(_), Some(kind)) => {
                let (catalog, registry) = self.kinds().map_err(|why| vec![why])?;
                let kind = KindId::new(kind).map_err(|why| vec![why])?;
                if catalog.get(kind.as_str()).is_none() {
                    return Err(vec![format!("This project has no kind `{kind}`.")]);
                }
                transplant(&template, &kind, &shape, (&catalog, &registry))?
            }
        };
        self.store.save_hookup(&hookup).map_err(|error| {
            vec![format!(
                "PolyWright couldn't save the agent in this project: {error}"
            )]
        })?;
        let on = match &hookup.for_kind {
            Some(kind) => format!("Hook it up to this project's {kind} items"),
            None => "Hook it up to this project".to_owned(),
        };
        let record = user_decision(
            None,
            format!("Used the agent \"{}\" in this project", hookup.name),
            on,
            (Door::TwoWay, DecisionCategory::Code, Impact::Low),
            DecisionStatus::Accepted,
            Some("Remove it from this project's agents.".to_owned()),
        );
        self.record_decision(&mut self.state(), record);
        Ok(())
    }
}

/// A block's graph as declared, and what it declares.
struct Declared {
    /// The graph.
    graph: serde_json::Value,
    /// What it declares.
    shape: BlueprintShape,
}

/// The hookup `preset` was saved with, under its name here, and the block
/// it runs, as declared; `None` once PolyWright has no such block.
fn preset_template(preset: &Preset) -> Option<(Hookup, Declared)> {
    let (name, _, template) = preset;
    let block = block_named(&template.blueprint)?;
    let graph = block.declared();
    let mut template = template.clone();
    template.id.clone_from(name);
    let shape = BlueprintShape::of_graph(&template.blueprint, &graph);
    Some((template, Declared { graph, shape }))
}

/// `preset` as the Agents page lists it.
fn preset_summary((name, saved, template): &Preset) -> AgentSummary {
    let block = block_named(&template.blueprint);
    let writes = block.is_some_and(|block| changes_things(&block.declared()));
    AgentSummary {
        models_note: Some(models_note(template)),
        id: name.clone(),
        name: template.name.clone(),
        description: template.description.clone(),
        built_in: false,
        read_only: template.outputs.is_empty() && !writes,
        needs: Vec::new(),
        route: None,
        status: None,
        stages: Vec::new(),
        installed: Some(preset_copy(name, saved)),
        update: None,
    }
}
