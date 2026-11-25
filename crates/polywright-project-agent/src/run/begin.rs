//! Starting a hooked-up agent's task: what its blueprint is now, what the
//! picked item's pieces give it, and how its request names the blueprint.
//!
//! Three moments, each from the same reading of the hookup:
//!
//! - **when it is dispatched** ([`Service::hooked_problem`]): the hookup is
//!   checked against the project's kinds and what the blueprint declares,
//!   and the item's pieces are read as a start would read them. Anything
//!   wrong refuses the dispatch before it is asked about or paid for, in
//!   words that say what is valid;
//! - **when its task starts** ([`Service::hand_hooked`]): the pieces are
//!   read again, from the project as it is then, into typed inputs and
//!   attachments, with the plan its landing follows;
//! - **when its run is sent** ([`Service::name_hooked`]): the request
//!   names the installed blueprint. A block's copy in Leviath is settled
//!   the way a built-in agent's is ([`crate::agent_blueprints::session`]):
//!   installed when missing, brought up to date without a question when
//!   PolyWright wrote the copy there, asked about when someone else did.
//!   Nothing but declared inputs goes with it: no context tools, and no
//!   context block the blueprint has no input for.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use polywright_backend::tools::DispatchArgs;
use polywright_backend::{BlueprintRef, SpecialistDefinition, TaskRequest, VERSION};
use polywright_core::capability::lookup::ModelSnapshot;
use polywright_core::hookup::{ANSWER, HookedRun, Hookup};
use polywright_core::item::ItemKey;
use polywright_core::kind::{KindCatalog, KindId};
use polywright_core::task::ItemPlan;
use polywright_core::{ConversationId, TaskId, blueprints, graph_inputs};
use serde_json::{Value, json};

use super::{HOOKED_KEY, as_specialist, block_named};
use crate::agent_blueprints::{Planned, why};
use crate::hookup::{Asked, BlueprintShape, Filled, Project, check, fill, request};
use crate::items::Handed;
use crate::service::Service;
use crate::tasks::After;

/// What a hooked-up agent's blueprint is, read when it is dispatched.
#[derive(Debug, Clone)]
pub(crate) struct Start {
    /// The blueprint's graph: what a start's inputs are checked against.
    /// Never changed for a task.
    pub(crate) graph: Value,
    /// What it declares.
    pub(crate) shape: BlueprintShape,
    /// The installed revision read, for a blueprint the user installed. A
    /// block's is settled when its run is sent.
    pub(crate) digest: Option<String>,
}

/// The arguments of `args` a hooked-up agent takes no part of, by name:
/// its hookup says what it reads and where its output lands. One whose
/// blueprint is a set block (`set`) takes what of its part to make: a
/// state or frame of an animation, a change of it, or only what is
/// missing ([`super::sets`]).
fn not_taken(args: &DispatchArgs, set: bool) -> Vec<&'static str> {
    [
        ("inputs", !args.inputs.is_empty()),
        ("animation", args.animation.is_some() && !set),
        ("live_view", args.live_view),
        ("count", args.count.is_some()),
        ("missing", args.missing && !set),
        ("file", args.file.is_some()),
        ("copy", !args.copy.is_empty()),
    ]
    .into_iter()
    .filter_map(|(name, given)| given.then_some(name))
    .collect()
}

/// The media family of the mime type or pattern `mime`: `image/*` for
/// `image/png`.
fn family(mime: &str) -> String {
    let kind = mime.split('/').next().unwrap_or_default();
    format!("{kind}/*")
}

/// Where a dispatch of a hooked-up agent is aimed: the plan its landing
/// follows, and what its record keeps of the hookup.
struct Aim {
    plan: ItemPlan,
    target: ItemKey,
    hooked: HookedRun,
    /// The kinds it was aimed on.
    catalog: KindCatalog,
}

/// Aim the dispatch `args` of `hookup`'s agent, whose blueprint is
/// described by `shape`, on `catalog`'s kinds: the item it fills, the pieces its
/// declared artifacts land on, and what a run of it owes. The message says
/// what is wrong and what is valid.
fn aim(
    (hookup, target_kind): (&Hookup, &KindId),
    args: &DispatchArgs,
    shape: &BlueprintShape,
    catalog: &KindCatalog,
) -> Result<Aim, String> {
    let id = &hookup.id;
    let set = super::sets::workers(&hookup.blueprint).is_some();
    let not_taken = not_taken(args, set);
    if !not_taken.is_empty() {
        return Err(format!(
            "\"{id}\" is hooked up to the pieces of a `{}` item, so it takes a target, a task in \
             words and a focus, not {}: its hookup says what it reads.",
            target_kind,
            not_taken.join(", ")
        ));
    }
    let mut plan = crate::items::plan(&as_specialist(hookup, catalog), args)?;
    let Some(target) = plan.target.clone() else {
        return Err(format!(
            "\"{id}\" works on one `{kind}` item: name it in target, as {kind}/<id>.",
            kind = target_kind
        ));
    };
    // Each declared artifact the hookup lands, on its piece of the target,
    // with the type it is; and the answer, when it is a piece written
    // whole, with the type its piece keeps.
    let declared = shape.artifacts.iter();
    let landed = declared.filter_map(|artifact| {
        let at = hookup.outputs.get(&artifact.name)?;
        Some((
            artifact.name.clone(),
            family(&artifact.mime),
            at.piece.clone(),
        ))
    });
    let answered = hookup.outputs.get(ANSWER).map(|at| {
        let slot = catalog.slot(target_kind.as_str(), &at.piece);
        let first = slot.and_then(|slot| slot.accepts.first());
        let mime = first.map_or("text/*", String::as_str);
        (ANSWER.to_owned(), family(mime), at.piece.clone())
    });
    let fills = |piece: &String| args.slot.as_ref().is_none_or(|slot| slot == piece);
    let (mut outputs, mut makes, mut pieces) =
        (HookedRun::default().outputs, BTreeSet::new(), Vec::new());
    for (name, family, piece) in landed.chain(answered) {
        pieces.push(piece.clone());
        if fills(&piece) {
            makes.insert(family);
            outputs.insert(name, piece);
        }
    }
    if let (Some(slot), true) = (&args.slot, outputs.is_empty()) {
        return Err(format!(
            "\"{id}\" doesn't fill {target}'s `{slot}`: it fills {}.",
            crate::hookup::listing(&pieces, "no file piece")
        ));
    }
    let mut filled = outputs.values();
    plan.slot = match (filled.next(), filled.next()) {
        (Some(only), None) => Some(only.clone()),
        _ => None,
    };
    plan.makes = makes.into_iter().collect();
    let note = shape.input("note");
    Ok(Aim {
        plan,
        target,
        hooked: HookedRun {
            agent: id.clone(),
            blueprint: hookup.blueprint.clone(),
            outputs,
            note_region: note.and_then(|note| note.region.clone()),
            continued: 0,
            items: Vec::new(),
        },
        catalog: catalog.clone(),
    })
}

/// What stops `hookup`'s agent starting on an item, as its refusal says
/// it: every problem, each a sentence.
pub(super) fn refusal(hookup: &Hookup, on: &str, problems: &[String]) -> String {
    format!(
        "The agent \"{}\" can't start{on}:\n- {}",
        hookup.id,
        problems.join("\n- ")
    )
}

impl Service {
    /// The machine a block is rendered for now: the models and providers
    /// Leviath reports, and the models this project's runs showed can't do
    /// a purpose.
    pub(crate) fn block_machine(&self) -> Result<ModelSnapshot, String> {
        let snapshot = self.snapshot()?;
        let registry = self.base_registry();
        Ok(crate::blocks::machine(
            snapshot,
            self.unfit_marks(),
            &registry,
        ))
    }

    /// What `hookup`'s blueprint is now: a block as this machine renders
    /// it, or the blueprint the user installed under that name. The
    /// message says why it can't run: no connected model makes what the
    /// block makes, or nothing is installed under the name.
    pub(crate) fn hooked_start(&self, hookup: &Hookup) -> Result<Start, String> {
        // An agent with a blueprint of its own runs it ([`crate::own_blueprint`]).
        if let Some(own) = self.own_start(hookup) {
            return own;
        }
        let name = &hookup.blueprint;
        if let Some(block) = block_named(name) {
            let machine = self.block_machine()?;
            let rendered = block.render(&machine);
            let rendered = rendered.map_err(|unrendered| unrendered.words())?;
            return Ok(Start {
                shape: BlueprintShape::of_graph(name, &rendered.graph),
                graph: rendered.graph,
                digest: None,
            });
        }
        // Read as Leviath has it: this agent is how the project lists it.
        let mut listed = self.leviath_agents().into_iter();
        let Some(agent) = listed.find(|agent| agent.name == *name) else {
            let blocks = polywright_agents::blocks::all().iter();
            let blocks: Vec<String> = blocks.map(|block| block.blueprint_name()).collect();
            return Err(format!(
                "The agent \"{}\" runs the blueprint `{name}`, which is not installed in Leviath \
                 and is none of PolyWright's own ({}). Install it in Leviath, or save the agent \
                 again on one of those.",
                hookup.id,
                blocks.join(", ")
            ));
        };
        Ok(Start {
            shape: BlueprintShape::of_graph(name, &agent.graph),
            graph: agent.graph,
            digest: Some(agent.digest),
        })
    }

    /// Read the dispatch `args` of `hookup`'s agent, whose blueprint
    /// `shape` describes, against the project as it is now: where it is aimed
    /// ([`aim`]), once the hookup is sound for the project's kinds, and
    /// what the pieces of the item it fills give its run. The dispatch's
    /// own words go where no piece says: they are the task for an agent
    /// whose task no piece fills, and the note for this run either way.
    ///
    /// The outer error is why it can't be aimed at all; the inner one, why
    /// its inputs can't be filled from that item.
    fn prepare(
        &self,
        hookup: &Hookup,
        args: &DispatchArgs,
        shape: &BlueprintShape,
    ) -> Result<(Aim, Result<Filled, String>), String> {
        let (catalog, registry) = self.kinds()?;
        let problems = check(hookup, shape, &catalog, &registry);
        if !problems.is_empty() {
            return Err(refusal(hookup, "", &problems));
        }
        let for_kind = hookup
            .for_kind
            .as_ref()
            .expect("a hookup of the whole project is prepared apart");
        let aim = aim((hookup, for_kind), args, shape, &catalog)?;
        let project = Project {
            catalog: &catalog,
            registry: &registry,
            store: self.store.as_ref(),
            root: &self.project.root,
        };
        let asked = Asked {
            task: Some(&args.task),
            note: hookup.inputs.get("task").map(|_| args.task.as_str()),
            focus: args.focus.as_deref(),
        };
        let on = format!(" on {}", aim.target);
        let filled = fill(hookup, shape, &project, &aim.target, &asked);
        let filled = filled.map_err(|problems| refusal(hookup, &on, &problems));
        Ok((aim, filled))
    }

    /// Why the dispatch `args` can't go to `hookup`'s agent as it is, if
    /// it can't, before anything is asked or spent: its blueprint can't
    /// run here, its hookup no longer fits the project's kinds, it names
    /// no item or a piece the agent doesn't fill, or a piece a required
    /// input reads is empty. An empty piece that another agent of the
    /// project makes is left to [`Service::prerequisite_problem`], which
    /// knows what a plan's earlier steps make.
    pub(crate) fn hooked_problem(&self, hookup: &Hookup, args: &DispatchArgs) -> Option<String> {
        let start = self.hooked_start(hookup);
        if hookup.for_kind.is_none() {
            let prepared = start.and_then(|start| self.prepare_project(hookup, args, &start.shape));
            return prepared.err();
        }
        let prepared = start.and_then(|start| self.prepare(hookup, args, &start.shape));
        let unfilled = match prepared {
            // A set block's job is planned too: what it is asked to make
            // may be none of its part's, or made already.
            Ok((aim, Ok(_))) => {
                let asked = (hookup, args);
                return self.set_problem(asked, (&aim.plan, &aim.catalog));
            }
            Ok((_, Err(unfilled))) => unfilled,
            Err(why) => return Some(why),
        };
        self.missing_for(args, &[]).is_empty().then_some(unfilled)
    }

    /// What `hookup`'s agent is handed for its task on `args`, whose graph
    /// is `graph` (its blueprint's, as read when it was dispatched) and
    /// whose copy of the project is the folder `copy`: its typed inputs,
    /// the files they name, and the plan its landing follows. A file left
    /// out (too many, too large, of a type its input doesn't take) is said
    /// in a notice, never dropped in silence.
    pub(crate) fn hand_hooked(
        &self,
        hookup: &Hookup,
        args: &DispatchArgs,
        (graph, copy): (&Value, &Path),
    ) -> Result<Handed, String> {
        let shape = BlueprintShape::of_graph(&hookup.blueprint, graph);
        if hookup.for_kind.is_none() {
            let filled = self.prepare_project(hookup, args, &shape)?;
            return Ok(self.hand_project(hookup, &shape, (&filled, copy)));
        }
        let (mut aim, filled) = self.prepare(hookup, args, &shape)?;
        let filled = filled?;
        if !filled.left_out.is_empty() {
            let left = filled.left_out.iter();
            let left: Vec<String> = left
                .map(|left| format!("{} ({})", left.path, left.why))
                .collect();
            self.warn(format!(
                "\"{}\" was not handed every file of {}: {}.",
                hookup.id,
                aim.target,
                left.join("; ")
            ));
        }
        // The items its files come from, which what it makes comes from.
        let links = hookup.inputs.values().flat_map(|pieces| pieces.pieces());
        let links: Vec<&String> = links.filter_map(|at| at.link.as_ref()).collect();
        let item = self.item(&aim.target).ok().flatten();
        let refs = item.iter().flat_map(|item| &item.refs);
        let linked = refs.filter(|to| links.contains(&&to.name));
        let handed = std::mem::take(&mut aim.plan.from).into_iter();
        let from: BTreeSet<ItemKey> = handed.chain(linked.map(|to| to.key())).collect();
        aim.plan.from = from.into_iter().collect();
        let root = &self.project.root;
        let (mut inputs, attachments) = request::request(&filled, &shape, copy, root);
        // A set block's job, planned, and sent as the inputs it declares
        // for it ([`super::sets`]).
        let set = self.hand_set((hookup, args), (&mut aim.plan, &aim.catalog), copy)?;
        inputs.retain(|input| set.inputs.iter().all(|ours| ours.name != input.name));
        inputs.extend(set.inputs);
        aim.hooked.items = set.items;
        Ok(Handed {
            attachments,
            inputs,
            plan: Some(aim.plan),
            hooked: Some(aim.hooked),
            ..Handed::default()
        })
    }

    /// Start `hookup`'s agent on `args` for `call`, as
    /// [`Service::begin_task`] starts the others: its blueprint's graph
    /// stands in for a graph of its own, marked with the blueprint it
    /// starts by name ([`Service::name_hooked`]).
    pub(crate) fn begin_hooked(
        self: &Arc<Self>,
        (id, call): (&ConversationId, &str),
        args: DispatchArgs,
        after: After,
        hookup: &Hookup,
    ) -> Result<TaskId, String> {
        let definition = self.hooked_definition(hookup, &args)?;
        self.begin_call(id, call, args, after, definition)
    }

    /// What a task of `hookup`'s agent on `args` runs: its blueprint's
    /// graph, marked with the blueprint it starts by name, for the item and
    /// part `args` aims at; or why it can't be read.
    pub(crate) fn hooked_definition(
        &self,
        hookup: &Hookup,
        args: &DispatchArgs,
    ) -> Result<SpecialistDefinition, String> {
        let start = self.hooked_start(hookup)?;
        let mut graph = start.graph;
        graph[HOOKED_KEY] = json!({
            "name": hookup.blueprint,
            "digest": start.digest,
            "target": args.target,
            "slot": args.slot,
        });
        Ok(SpecialistDefinition {
            id: hookup.id.clone(),
            name: hookup.name.clone(),
            description: hookup.description.clone(),
            read_only: false,
            graph,
            roles: Vec::new(),
        })
    }

    /// Name the blueprint `request` starts, when it is a hooked-up
    /// agent's: only the inputs the blueprint declares go with it (its
    /// typed ones, and any context block it has an input for), and it
    /// starts by name. A blueprint the user installed is pinned to the
    /// revision read at dispatch. A block is rendered for this machine as
    /// it is now, and its copy in Leviath is settled before the run is
    /// sent ([`Service::resolve_blueprint`]); one that can no longer be
    /// rendered runs from the graph read at dispatch. The one run that
    /// never goes by name is a block's whose piece sets a model parameter
    /// ([`super::params`]): its graph is sent with the parameter in it.
    pub(crate) fn name_hooked(&self, task: &TaskId, mut request: TaskRequest) -> TaskRequest {
        let marked = request.graph.as_object_mut();
        let Some(hooked) = marked.and_then(|graph| graph.remove(HOOKED_KEY)) else {
            return request;
        };
        let name = hooked["name"].as_str().unwrap_or_default().to_string();
        let declared = graph_inputs::names(&request.graph);
        let typed: Vec<String> = request.inputs.iter().map(|i| i.name.clone()).collect();
        request
            .context
            .retain(|(name, _)| declared.contains(name) && !typed.contains(name));
        let brief = [
            ("constraints", &mut request.constraints),
            ("acceptance", &mut request.acceptance),
        ];
        for (name, items) in brief {
            items.retain(|_| declared.contains(name));
        }
        // An agent's own blueprint is settled as a block's is.
        if let Some((_, own)) = self.own_named(&name) {
            return self.name_own(task, request, own);
        }
        let Some(block) = block_named(&name) else {
            // One saved for every project hands work to blocks, which are
            // installed first ([`Service::settle_workers`]).
            self.settle_workers(&request.graph);
            let digest = hooked["digest"].as_str().unwrap_or_default().to_string();
            self.runs_as(task, blueprints::by_name_words(&name, &digest));
            request.blueprint = Some(BlueprintRef { name, digest });
            return request;
        };
        // A set block's workers run a block installed beside it.
        let machine = self.block_machine().ok();
        machine
            .iter()
            .for_each(|machine| self.ensure_workers(block, machine));
        // A run whose piece sets a model parameter is sent the block's
        // graph with it written in ([`super::params`]).
        let piece = (hooked["target"].as_str(), hooked["slot"].as_str());
        if self.run_params(piece, &mut request.graph) {
            self.runs_as(task, blueprints::inline_words(why::PARAMS));
            return request;
        }
        // A Leviath that keeps no blueprints is sent the block's graph.
        let shipped = machine.and_then(|machine| block.shipped(&machine, VERSION).ok());
        if let (true, Some(shipped)) = (self.backend.keeps_blueprints(), shipped) {
            request.graph.clone_from(&shipped.graph);
            let planned = Planned {
                shipped: Arc::new(shipped),
                inline: None,
            };
            let mut state = self.state();
            let live = state.tasks.get_mut(task).into_iter();
            live.for_each(|live| live.blueprint = Some(planned.clone()));
        }
        request
    }
}
