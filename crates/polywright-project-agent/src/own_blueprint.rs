//! A project agent with stages of its own: a short blueprint kept in the
//! project, whose stages hand work to blocks.
//!
//! Most agents are a hookup of one block ([`crate::hookup`]). One that one
//! block can't serve (it makes two pieces, or its work needs a step no
//! block takes) also has a blueprint of its own, written by the agent
//! maker ([`crate::agent_design::own`]) and kept beside its hookup:
//!
//! ```text
//! .polywright/agents/frame-checker.toml          the hookup, schema = 2
//! .polywright/agents/frame-checker/agent.toml    its own blueprint
//! ```
//!
//! The file is kept as it was written, and is the agent's source: nothing
//! rewrites it. Like a block's template, its stages name a `model_role`
//! and no model, and it is rendered for this build as it is installed
//! ([`render`]): each role becomes its ranked list of bare names, and the
//! manifest is written under [`blueprints::PROJECT_HEADER`].
//!
//! Leviath keeps one blueprint per name for the whole machine, so the
//! file's `[blueprint] name` is the project's prefix followed by the
//! agent's id ([`new_prefix`]): two projects with an agent of the same id
//! install it under two names. The prefix is kept in the project's
//! manifest (`agent_prefix`), so a second machine installs the same names.
//!
//! A run of such an agent is a hooked-up agent's run ([`crate::run`]):
//! filled from the item's pieces, started by its prefixed name, landed from
//! the root run's declared artifacts. Before it is sent, its copy in
//! Leviath is settled as a block's is
//! ([`crate::agent_blueprints::session`]): installed when missing, brought
//! up to date unasked when PolyWright wrote the copy there, asked about
//! when someone else changed it. The blocks and the project's own agents
//! its stages hand work to are installed or brought up to date the same
//! way ([`Service::settle_workers`]), and a copy of one changed outside
//! PolyWright is left as it is.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use polywright_backend::{InputValue, ShippedBlueprint, TaskInput, TaskRequest, VERSION};
use polywright_core::TaskId;
use polywright_core::blueprints::{self, NAME_PREFIX, Upkeep};
use polywright_core::capability::roles;
use polywright_core::hookup::Hookup;
use polywright_leviath::offline::{OfflineEnv, check_launch};
use serde_json::Value;

use crate::agent_blueprints::{Planned, state_of};
use crate::hookup::{BlueprintShape, InputKind};
use crate::run::begin::Start;
use crate::run::block_named;
use crate::service::Service;

/// The version a blueprint is installed at when its file names none.
const NO_VERSION: &str = "1";

/// The most characters of the project's name a prefix keeps.
const MAX_SLUG: usize = 24;

/// The keys of a block's template Leviath doesn't read, which rendering
/// turns into models ([`polywright_agents::blocks`]).
const TEMPLATE_KEYS: [&str; 3] = ["model_role", "model_purpose", "model_reads"];

/// A new prefix for the project called `project`: PolyWright's own, the
/// project's name in letters, digits and dashes, and six characters of the
/// digest of `seed`, which differs from project to project.
pub(crate) fn new_prefix(project: &str, seed: &str) -> String {
    let mut slug = String::new();
    for c in project.chars().flat_map(char::to_lowercase) {
        match c.is_ascii_alphanumeric() {
            true => slug.push(c),
            false if !slug.ends_with('-') => slug.push('-'),
            false => {}
        }
    }
    let slug: String = slug.trim_matches('-').chars().take(MAX_SLUG).collect();
    let slug = match slug.trim_end_matches('-') {
        "" => "project",
        slug => slug,
    };
    let digest: String = blueprints::digest(seed).chars().take(6).collect();
    format!("{NAME_PREFIX}{slug}-{digest}-")
}

/// The blueprints the fan-out stages of `graph` hand work to, by name, in
/// order, each once.
pub(crate) fn worker_names(graph: &Value) -> Vec<String> {
    let stages = graph["stages"].as_array().into_iter().flatten();
    let workers = stages.flat_map(|stage| {
        let listed = stage["mode"]["fan_out"]["workers_available"].as_array();
        listed.into_iter().flatten()
    });
    let mut names: Vec<String> = Vec::new();
    for worker in workers {
        let Some(named) = worker["blueprint"].as_str() else {
            continue;
        };
        let name = named.split('@').next().unwrap_or_default().to_owned();
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// The blueprint `text` (an agent's `agent.toml`) holds, rendered for this
/// build as the project agent `id` called `agent` installs it: its stages'
/// roles turned into their models, under [`blueprints::PROJECT_HEADER`].
/// The message says why it can't be.
pub(crate) fn render(text: &str, (id, agent): (&str, &str)) -> Result<ShippedBlueprint, String> {
    let file: toml::Table = toml::from_str(text)
        .map_err(|error| format!("the blueprint doesn't read as TOML: {}", error.message()))?;
    let head = file.get("blueprint").and_then(toml::Value::as_table);
    let said = |key: &str| head.and_then(|head| head.get(key)?.as_str().map(str::to_owned));
    let name = said("name").unwrap_or_default();
    let version = said("version").unwrap_or_else(|| NO_VERSION.to_owned());
    let description = said("description").unwrap_or_default();
    let Some(graph) = file.get("graph").filter(|graph| graph.is_table()) else {
        return Err("the blueprint has no `[graph]` table".to_owned());
    };
    let mut graph = serde_json::to_value(graph).expect("TOML is always JSON");
    roles::expand(&mut graph).map_err(|error| format!("its stages' roles: {error}"))?;
    let (manifest, graph_digest) =
        blueprints::project_written(&name, &version, &description, &graph)
            .expect("a graph read from TOML is written as TOML");
    Ok(ShippedBlueprint {
        specialist: id.to_owned(),
        agent: agent.to_owned(),
        digest: blueprints::digest(&manifest),
        graph_digest,
        stages: blueprints::stage_summaries(&graph),
        name,
        manifest,
        graph,
    })
}

/// A block as an offline check installs it, the same on every machine: its
/// graph as written, with the keys only PolyWright reads taken out.
fn offline_block(block: &polywright_agents::blocks::Block) -> ShippedBlueprint {
    let mut graph = block.declared();
    let stages = graph["stages"].as_array_mut().into_iter().flatten();
    for stage in stages.filter_map(Value::as_object_mut) {
        TEMPLATE_KEYS.iter().for_each(|key| {
            stage.remove(*key);
        });
    }
    let name = block.blueprint_name();
    let (manifest, graph_digest) = blueprints::written(&name, VERSION, block.description, &graph)
        .expect("a block is written as TOML");
    ShippedBlueprint {
        specialist: block.id.to_owned(),
        agent: block.name.to_owned(),
        digest: blueprints::digest(&manifest),
        graph_digest,
        stages: Vec::new(),
        name,
        manifest,
        graph,
    }
}

/// A start of `shipped` that gives each input it requires, and its task,
/// a stand-in of the input's type, working in `workdir`: what an offline
/// check resolves.
fn stand_in(shipped: &ShippedBlueprint, workdir: &Path) -> TaskRequest {
    let shape = BlueprintShape::of_graph(&shipped.name, &shipped.graph);
    let given = shape
        .inputs
        .iter()
        .filter(|input| input.required || input.name == "task");
    let inputs = given.map(|input| {
        let value = match &input.kind {
            InputKind::Path => InputValue::Path(input.name.clone()),
            InputKind::List(_) => InputValue::List(Vec::new()),
            _ => InputValue::text(&format!("the {} input", input.name)),
        };
        TaskInput::new(&input.name, value)
    });
    TaskRequest {
        task: TaskId("check".to_owned()),
        specialist: shipped.specialist.clone(),
        title: String::new(),
        instructions: String::new(),
        constraints: Vec::new(),
        acceptance: Vec::new(),
        workdir: workdir.to_path_buf(),
        graph: shipped.graph.clone(),
        context: Vec::new(),
        attachments: Vec::new(),
        metadata: Default::default(),
        unattended: true,
        run_without_asking: false,
        allow: Vec::new(),
        blueprint: None,
        inputs: inputs.collect(),
    }
}

impl Service {
    /// What the name of each of the project's own blueprints starts with:
    /// the one its manifest keeps, else a new one, which is kept only once
    /// an agent is saved with it ([`Service::keep_own`]).
    pub(crate) fn agent_prefix(&self) -> String {
        let manifest = self.manifest();
        let kept = manifest
            .as_ref()
            .and_then(|manifest| manifest.agent_prefix.clone());
        kept.unwrap_or_else(|| {
            let root = self.project.root.display();
            let seed = format!("{root}\n{:?}", std::time::SystemTime::now());
            new_prefix(&self.project.name, &seed)
        })
    }

    /// Save `manifest` as the own blueprint of `hookup`'s agent, and the
    /// prefix its name starts with as the project's, when the project has
    /// none yet.
    pub(crate) fn keep_own(
        &self,
        hookup: &Hookup,
        manifest: &str,
    ) -> Result<(), polywright_core::store::StoreError> {
        let prefix = hookup.blueprint.strip_suffix(hookup.id.as_str());
        let kept = self.store.load_manifest()?;
        if let Some(mut kept) = kept.filter(|kept| kept.agent_prefix.is_none()) {
            kept.agent_prefix = prefix.map(str::to_owned);
            self.store.save_manifest(&kept)?;
        }
        self.store.save_agent_manifest(&hookup.id, manifest)
    }

    /// The text of `hookup`'s own blueprint, when its agent has one: a
    /// file beside its hookup, for a hookup that names no block.
    pub(crate) fn own_manifest(&self, hookup: &Hookup) -> Option<String> {
        if block_named(&hookup.blueprint).is_some() {
            return None;
        }
        let read = self.store.load_agent_manifest(&hookup.id);
        read.unwrap_or_else(|error| {
            self.warn(format!(
                "Could not read the blueprint of the agent \"{}\": {error}",
                hookup.id
            ));
            None
        })
    }

    /// `hookup`'s own blueprint, rendered as it is installed now; the
    /// message says why it can't be, including when its file names
    /// another blueprint than its hookup runs. `None` for an agent with no
    /// blueprint of its own.
    pub(crate) fn own_shipped(&self, hookup: &Hookup) -> Option<Result<ShippedBlueprint, String>> {
        let text = self.own_manifest(hookup)?;
        let rendered = render(&text, (&hookup.id, &hookup.name));
        Some(
            rendered.and_then(|shipped| match shipped.name == hookup.blueprint {
                true => Ok(shipped),
                false => Err(format!(
                    "its blueprint is named `{}`, and its hookup runs `{}`: set it up again",
                    shipped.name, hookup.blueprint
                )),
            }),
        )
    }

    /// The project's agent whose own blueprint is installed as `name`,
    /// with that blueprint as [`Service::own_shipped`] renders it.
    pub(crate) fn own_named(
        &self,
        name: &str,
    ) -> Option<(Hookup, Result<ShippedBlueprint, String>)> {
        let hooked = self.hooked_agents().into_iter();
        let mut named = hooked.filter(|hookup| hookup.blueprint == name);
        named.find_map(|hookup| {
            let shipped = self.own_shipped(&hookup)?;
            Some((hookup, shipped))
        })
    }

    /// What a dispatch of `hookup`'s agent starts from, when it has a
    /// blueprint of its own: its graph as installed now. The message says
    /// why it can't run: its file can't be read as one, or a block it hands
    /// work to can't be rendered on this machine, or is no block or agent
    /// of the project.
    pub(crate) fn own_start(&self, hookup: &Hookup) -> Option<Result<Start, String>> {
        let shipped = self.own_shipped(hookup)?;
        let why = |why: String| format!("The agent \"{}\" can't run: {why}", hookup.id);
        let shipped = match shipped {
            Ok(shipped) => shipped,
            Err(problem) => return Some(Err(why(problem))),
        };
        for name in worker_names(&shipped.graph) {
            if let Err(problem) = self.worker_shipped(&name) {
                return Some(Err(why(problem)));
            }
        }
        Some(Ok(Start {
            shape: BlueprintShape::of_graph(&shipped.name, &shipped.graph),
            graph: shipped.graph,
            digest: None,
        }))
    }

    /// The worker `name` as it is installed on this machine: a block
    /// rendered for it, or one of the project's own agents. The message
    /// says why it can't be.
    fn worker_shipped(&self, name: &str) -> Result<ShippedBlueprint, String> {
        if let Some(block) = block_named(name) {
            let machine = self.block_machine()?;
            return block
                .shipped(&machine, VERSION)
                .map_err(|unrendered| unrendered.words());
        }
        let Some((own, shipped)) = self.own_named(name) else {
            return Err(format!(
                "it hands work to `{name}`, which is none of PolyWright's blocks and none of \
                 this project's agents"
            ));
        };
        shipped.map_err(|why| format!("the agent \"{}\" it hands work to: {why}", own.id))
    }

    /// Install, or bring up to date, each block and each of the project's
    /// own agents the stages of `graph` hand work to, and theirs in turn,
    /// as a block's copy is settled: installed when missing, replaced
    /// unasked when PolyWright wrote the copy there, and left as it is when
    /// someone else changed it or wrote it, which the run then uses. One
    /// that can't be installed is said in a notice: Leviath then refuses
    /// the run, saying which.
    pub(crate) fn settle_workers(&self, graph: &Value) {
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut queue = worker_names(graph);
        let mut wanted: Vec<ShippedBlueprint> = Vec::new();
        while let Some(name) = queue.pop() {
            if !seen.insert(name.clone()) {
                continue;
            }
            if let Ok(shipped) = self.worker_shipped(&name) {
                queue.extend(worker_names(&shipped.graph));
                wanted.push(shipped);
            }
        }
        if wanted.is_empty() {
            return;
        }
        let names = wanted.iter().map(|shipped| shipped.name.clone()).collect();
        let listed = match self.runtime.block_on(self.backend.blueprints(names)) {
            Ok(listed) => listed,
            Err(error) => {
                return self.warn(format!(
                    "PolyWright couldn't read the blocks installed in Leviath ({error}), so it \
                     couldn't install the ones this agent hands work to."
                ));
            }
        };
        let settings = self.user_settings();
        for shipped in wanted {
            let installed = listed.iter().find(|copy| copy.name == shipped.name);
            let upkeep = state_of(&shipped, installed, &settings).rendered_upkeep();
            // What either write comes to is recorded, or said, by itself.
            let _ = match (upkeep, installed) {
                (Upkeep::Update, Some(installed)) => {
                    self.replace_shipped(&shipped, &installed.digest)
                }
                (Upkeep::Install, _) => self.install_shipped(&shipped),
                _ => continue,
            };
        }
    }

    /// Name an agent's own blueprint, `own` as it renders now, on
    /// `request`, the start of `task`: the blocks and agents it hands
    /// work to are settled first ([`Service::settle_workers`]), then its
    /// own copy is, when its task starts, as a block's is
    /// ([`Service::resolve_blueprint`]). One that can no longer be
    /// rendered runs from the graph read at dispatch, and so does every run
    /// on a Leviath that keeps no blueprints.
    pub(crate) fn name_own(
        &self,
        task: &TaskId,
        mut request: TaskRequest,
        own: Result<ShippedBlueprint, String>,
    ) -> TaskRequest {
        let unread = |why: String| {
            self.warn(format!(
                "An agent's blueprint can no longer be read ({why}), so its run is sent the copy \
                 read when it was started."
            ));
        };
        let Ok(own) = own.map_err(unread) else {
            return request;
        };
        if !self.backend.keeps_blueprints() {
            return request;
        }
        self.settle_workers(&own.graph);
        request.graph.clone_from(&own.graph);
        let planned = Planned {
            shipped: Arc::new(own),
            inline: None,
        };
        let mut state = self.state();
        let live = state.tasks.get_mut(task).into_iter();
        live.for_each(|live| live.blueprint = Some(planned.clone()));
        request
    }

    /// What Leviath's own spawn check refuses `shipped` for, each in its
    /// words, run offline on a machine with every block and every one of
    /// the project's own agents installed, as each is written: the same on
    /// every machine. Empty when it would start.
    pub(crate) fn leviath_problems(&self, shipped: &ShippedBlueprint) -> Vec<String> {
        let mut env = OfflineEnv::new(&self.project.root);
        for block in polywright_agents::agent_maker::workers() {
            let stand_in = offline_block(block);
            env = env
                .with_blueprint(&stand_in)
                .expect("a block's graph is one Leviath reads");
        }
        for name in worker_names(&shipped.graph) {
            let Some((own, rendered)) = self.own_named(&name) else {
                continue;
            };
            let read = rendered.and_then(|worker| env.with_blueprint(&worker));
            env = match read {
                Ok(env) => env,
                Err(why) => {
                    return vec![format!(
                        "the agent \"{}\" it hands work to can't be read as a blueprint: {why}",
                        own.id
                    )];
                }
            };
        }
        let request = stand_in(shipped, &self.project.root);
        match self
            .runtime
            .block_on(check_launch(&request, &shipped.graph, &env))
        {
            Ok(()) => Vec::new(),
            Err(why) => vec![format!("Leviath refuses it: {why}")],
        }
    }
}

#[cfg(test)]
mod tests;
