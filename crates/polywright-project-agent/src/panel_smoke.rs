//! The panel smoke test: every built panel is used, headless, before it
//! lands, and what does not work is said where its builder can fix it.
//!
//! The panel runs on pipeui's own sans-IO engine against a fake host
//! ([`World`]) holding the project's kinds, its items (or sample items made
//! from its kinds, when it has none yet) and its agents. It runs twice:
//!
//! - **Populated.** Every selection element picks its first row (a table's
//!   or tree's `select`, a dropdown's `value`), then every button is
//!   clicked and every form submitted, one at a time.
//! - **Empty.** The same panel with no items, where only buttons and forms
//!   can be used.
//!
//! The rules ([`Rule`]), each an error the builder sees:
//!
//! - nothing the panel does may raise an engine error (a transform that
//!   fails, a value of the wrong type, an open request that is not one);
//! - every sink or command a control reaches through its pipes must fire
//!   when it is used with the first item picked, with a value the sink
//!   takes (an item patch for `item_update`, an item key for `item_delete`,
//!   item keys for `dispatch`);
//! - one event must not both create an item and dispatch an agent, unless
//!   the dispatch is fed the created item;
//! - two controls must not ask the same agent for the same thing;
//! - with no items, at least one control must do something;
//! - a `pick` of `/items/0` (any fixed index) ignores what the user
//!   selected, when the panel has a selection;
//! - a badge nothing feeds is static text, and a progress bar nothing
//!   feeds sits at 0%: an agent's or a run's state is bound to a live
//!   source;
//! - every agent the panel starts or shows is one the project has or is
//!   setting up;
//! - a table shows rows of words and numbers, never whole records as JSON;
//! - one source feeds one picture: an `image` and a `raster` (or two of
//!   either) fed the same `src` draw it twice;
//! - a `scroll` with a fixed `max_height` holds no card, form or text
//!   input: they would sit half hidden behind a bar nobody sees;
//! - one event never both starts a command and stops it (a Stop that
//!   restarts it);
//! - a command whose program is a project file that isn't there yet (a
//!   build's output) is never started by a source on its own, such as the
//!   panel opening: it would fail every time until something builds it;
//! - one event starts one command: the next starts from the exit of the one
//!   before, never side by side with it;
//! - a command's exit or state record is never piped straight into a text,
//!   code or markdown element, which would show it as raw JSON.
//!
//! What the two runs presented ([`Smoke::empty`], [`Smoke::populated`]) is
//! what a renderer needs to draw the panel in each state, for its visual
//! check.

mod blame;
mod host;
mod layout;
mod rules;
mod runs;
mod uses;
mod world;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use pipeui_core::compile::{Compiled, NodeKind};
use pipeui_core::diag::Report;
use pipeui_core::doc::{Element, Sink, Source, TransformEngine};
use pipeui_core::engine::{Effect, ElementEvent, Engine, Input, Update};
use pipeui_core::host::{
    Approval, AssetReader, CancelToken, HostCall, Named, Transform, TransformRunner,
};
use pipeui_core::mime::Mime;
use pipeui_core::payload::{ContentHash, Payload};
use pipeui_core::wellknown::{EVENT, Event as UiEvent, Subject};
use pipeui_core::{builtins, pointer};
use polywright_core::pipe_items::{self, ITEMS, ItemNew, ItemPatch};
use polywright_core::pipe_status::{AgentState, AgentStatus};
use serde_json::{Value, json};

pub(crate) use host::reader;
use layout::layout_rules;
pub(crate) use rules::{Rule, problem};
use runs::run_rules;
use uses::{edited, raw_cells};
pub(crate) use world::World;

/// The most effects one smoke run carries out: a panel that loops past it
/// fails the test.
const MAX_EFFECTS: usize = 20_000;

/// The most timer rounds one input runs, for debounced pipes.
const MAX_TIMERS: usize = 16;

/// What a smoke test found, and what the panel showed in each state.
#[derive(Debug, Clone, Default)]
pub(crate) struct Smoke {
    /// Every rule broken, as errors at the node or element they concern.
    pub(crate) report: Report,
    /// What the engine presented with no items, in order.
    pub(crate) empty: Vec<Update>,
    /// What it presented with items, the first one picked, in order.
    pub(crate) populated: Vec<Update>,
    /// The panel it used, compiled.
    pub(crate) compiled: Option<Compiled>,
}

/// Use the panel `compiled`, its assets read through `assets` and its
/// transforms run by `runner`, in `world` and in `world` emptied, and say
/// what does not work.
pub(crate) fn smoke(
    compiled: &Compiled,
    assets: &dyn AssetReader,
    runner: &dyn TransformRunner,
    world: &World,
) -> Smoke {
    let mut report = Report::new();
    statics(compiled, world, &mut report);
    let graph = Graph::of(compiled);
    let populated = Run::new(compiled, assets, runner, world).populated(&graph, &mut report);
    let empty_world = world.emptied();
    let empty = Run::new(compiled, assets, runner, &empty_world).empty(&graph, &mut report);
    dedupe(&mut report);
    Smoke {
        report,
        empty,
        populated,
        compiled: Some(compiled.clone()),
    }
}

/// [`smoke`] on the panel document `doc`, compiled against PolyWright's
/// catalog; nothing is found in a document that doesn't compile, which the
/// panel check says why of.
pub(crate) fn smoke_document(
    doc: &Value,
    assets: &dyn AssetReader,
    runner: &dyn TransformRunner,
    world: &World,
) -> Smoke {
    match pipeui_core::compile(doc, &polywright_core::pipe_catalog::catalog(), assets) {
        Ok(compiled) => smoke(&compiled, assets, runner, world),
        Err(_) => Smoke::default(),
    }
}

/// The rules [`smoke`] reads from the panel document `doc` alone, without
/// using it ([`statics`]): a badge nothing feeds, an agent the project
/// doesn't have, a picture drawn twice, a command started at once beside
/// another. Cheap enough for every edit's answer, so a builder sees them
/// while it builds; nothing is found in a document that doesn't compile.
pub(crate) fn static_problems(doc: &Value, assets: &dyn AssetReader, world: &World) -> Report {
    let mut report = Report::new();
    let catalog = polywright_core::pipe_catalog::catalog();
    if let Ok(compiled) = pipeui_core::compile(doc, &catalog, assets) {
        statics(&compiled, world, &mut report);
        dedupe(&mut report);
    }
    report
}

/// What a panel shows when it is used, as its visual check draws it.
#[derive(Debug, Clone)]
pub struct PanelStates {
    /// The panel, compiled; `None` when it doesn't compile.
    pub compiled: Option<Compiled>,
    /// What its engine presented with no items.
    pub empty: Vec<Update>,
    /// What it presented with `items`, the first one picked.
    pub populated: Vec<Update>,
    /// What its smoke test found.
    pub report: Report,
}

/// The states the panel document `doc` shows, its assets read through
/// `assets` and its transforms run by `runner`, with `items` (each kind's
/// items value, by kind) and every agent ready: what a renderer needs to
/// draw it as the visual check does.
pub fn panel_states(
    doc: &Value,
    assets: &dyn AssetReader,
    runner: &dyn TransformRunner,
    items: BTreeMap<String, Value>,
) -> PanelStates {
    let world = World::new(items, None, Arc::new(|_| None));
    let smoke = smoke_document(doc, assets, runner, &world);
    PanelStates {
        compiled: smoke.compiled,
        empty: smoke.empty,
        populated: smoke.populated,
        report: smoke.report,
    }
}

/// What a panel whose smoke test failed is refused with: the report.
pub(crate) fn refusal(report: &Report) -> String {
    format!(
        "it doesn't work when used: PolyWright's smoke test clicked its buttons, picked its \
         first row and submitted its forms, with the project's items and with none, and \
         found:\n{}",
        report.grouped()
    )
}

/// Where, in a panel builder's workspace, PolyWright leaves the project's
/// agents and how each stands, for the check to tell a missing one.
pub(crate) const AGENTS_FILE: &str = ".polywright/local/panel-check/agents.json";

/// Leave `agents` in the workspace at `work` ([`AGENTS_FILE`]); one that
/// can't be written is only logged, and the check then calls no agent
/// missing.
pub(crate) fn write_agents(work: &std::path::Path, agents: &BTreeMap<String, AgentState>) {
    let file = work.join(AGENTS_FILE);
    let text = serde_json::to_string_pretty(agents).unwrap_or_default();
    let written = file
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&file, text));
    if let Err(error) = written {
        tracing::warn!(%error, "the panel check has no list of the project's agents");
    }
}

/// The agents left in the workspace at `work`, when they were.
pub(crate) fn read_agents(work: &std::path::Path) -> Option<BTreeMap<String, AgentState>> {
    let text = std::fs::read_to_string(work.join(AGENTS_FILE)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Keep each error once: a problem seen in both runs is said once.
fn dedupe(report: &mut Report) {
    let mut seen = BTreeSet::new();
    report
        .errors
        .retain(|error| seen.insert((error.pointer.clone(), error.message.clone())));
}

// ── Static rules ─────────────────────────────────────────────────────────────

/// The rules read from the document alone: missing agents, fixed picks
/// beside a selection, and static badges.
fn statics(compiled: &Compiled, world: &World, report: &mut Report) {
    let doc = &compiled.doc;
    let agents = doc
        .sinks
        .iter()
        .filter_map(|(id, sink)| match sink {
            Sink::Host(host) if host.kind == "dispatch" => Some(("sinks", id, &host.config)),
            _ => None,
        })
        .chain(doc.sources.iter().filter_map(|(id, source)| match source {
            Source::Host(host) if host.kind == "agent_status" => {
                Some(("sources", id, &host.config))
            }
            _ => None,
        }));
    for (section, id, config) in agents {
        let agent = config
            .get("agent")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !world.has_agent(agent) {
            let at = pointer::push(&pointer::push(&format!("/{section}"), id), "agent");
            let known = world.agent_names().join(", ");
            report.error(problem(
                Rule::MissingAgent,
                &at,
                format!("{id} names the agent {agent:?}, which the project neither has nor is setting up"),
                &format!("Name one of the project's agents: {known}."),
            ));
        }
    }
    let mut elements: Vec<(String, Element)> = Vec::new();
    doc.ui.walk("/ui", &mut |at, element| {
        elements.push((at.to_owned(), element.clone()))
    });
    let selects = elements
        .iter()
        .any(|(_, element)| matches!(element.kind.as_str(), "table" | "tree" | "select"));
    for (id, transform) in &doc.transforms {
        let builtin =
            matches!(&transform.engine, TransformEngine::Builtin { name } if name == "pick");
        let pointer = transform
            .config
            .as_ref()
            .and_then(|config| config.get("pointer"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        if builtin && selects && fixed_index(pointer) {
            report.error(problem(
                Rule::FixedPick,
                &format!("/transforms/{id}/config/pointer"),
                format!("{id} always takes {pointer}, whatever row the user selected"),
                "Feed the table's or tree's select event and the items to a small transform that \
                 returns the selected item, and show that.",
            ));
        }
    }
    layout_rules(compiled, &elements, report);
    run_rules(compiled, world, report);
    let fed: BTreeSet<&str> = compiled
        .edges
        .iter()
        .map(|edge| edge.to.node.as_str())
        .collect();
    for (at, element) in &elements {
        let id = element.id.as_deref().unwrap_or_default();
        if element.kind == "badge" && !fed.contains(id) {
            report.error(problem(
                Rule::StaticBadge,
                at,
                "a badge nothing feeds shows the same words forever".to_owned(),
                "Feed it a live status: an agent_status source's status, a dispatch's state, or a \
                 command's state; or make it plain text if it is a label.",
            ));
        }
        if element.kind == "progress" && !fed.contains(id) {
            report.error(problem(
                Rule::StaticBadge,
                at,
                "a progress bar nothing feeds sits at 0% forever".to_owned(),
                "Give it an id and feed it a command's state or progress, or leave it out: an \
                 agent's run shows on a badge fed by its agent_status status, and its buttons' \
                 busy.",
            ));
        }
    }
}

/// Whether `pointer` names a fixed array index: `/items/0`, `/0/fields`.
fn fixed_index(pointer: &str) -> bool {
    pointer
        .split('/')
        .skip(1)
        .any(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
}

// ── The graph ────────────────────────────────────────────────────────────────

/// What the smoke runs need of the panel's graph.
struct Graph {
    /// The nodes each node's ports feed.
    next: BTreeMap<String, BTreeSet<String>>,
    /// The nodes each editor's `change` and `save` feed: what using it
    /// in a smoke run reaches first.
    edited: BTreeMap<String, BTreeSet<String>>,
    /// The kind of each sink and command, by node: a host sink's kind,
    /// `file`, `state`, `agent`, `notify`, `open` or `command`.
    acts: BTreeMap<String, String>,
    /// The controls: each element that can be used, its kind and label.
    controls: Vec<Control>,
    /// The transform nodes.
    transforms: BTreeSet<String>,
}

/// An element the user can use.
#[derive(Debug, Clone)]
struct Control {
    /// Its node id.
    id: String,
    /// Its kind.
    kind: String,
    /// What it is called: its label, or its id.
    label: String,
    /// Where it is in the document.
    at: String,
}

impl Graph {
    /// The graph of `compiled`.
    fn of(compiled: &Compiled) -> Self {
        let mut next: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut edited: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for edge in &compiled.edges {
            // A Stop piped to a command's cancel does nothing while nothing
            // runs, as in a smoke run: it never has to fire.
            let command = compiled
                .nodes
                .get(&edge.to.node)
                .is_some_and(|node| matches!(node.kind, NodeKind::Command(_)));
            if command && edge.to.port == "cancel" {
                continue;
            }
            next.entry(edge.from.node.clone())
                .or_default()
                .insert(edge.to.node.clone());
            let saved = matches!(edge.from.port.as_str(), "change" | "save");
            edited
                .entry(edge.from.node.clone())
                .or_default()
                .extend(saved.then(|| edge.to.node.clone()));
        }
        let acts = compiled
            .nodes
            .iter()
            .filter_map(|(id, node)| {
                let act = match &node.kind {
                    NodeKind::Sink(Sink::Host(host)) => host.kind.clone(),
                    NodeKind::Sink(Sink::File { .. }) => "file".to_owned(),
                    NodeKind::Sink(Sink::State { .. }) => "state".to_owned(),
                    NodeKind::Sink(Sink::Agent { .. }) => "agent".to_owned(),
                    NodeKind::Sink(Sink::Notify { .. }) => "notify".to_owned(),
                    NodeKind::Sink(Sink::Open {}) => "open".to_owned(),
                    NodeKind::Command(_) => "command".to_owned(),
                    _ => return None,
                };
                Some((id.clone(), act))
            })
            .collect();
        let mut controls = Vec::new();
        compiled.doc.ui.walk("/ui", &mut |at, element| {
            let usable = matches!(
                element.kind.as_str(),
                "button"
                    | "table"
                    | "tree"
                    | "select"
                    | "form"
                    | "raster"
                    | "tile_grid"
                    | "lanes"
                    | "animation"
            );
            if let (true, Some(id)) = (usable, &element.id) {
                let label = element
                    .props
                    .get("label")
                    .and_then(Value::as_str)
                    .map_or_else(|| id.clone(), str::to_owned);
                controls.push(Control {
                    id: id.clone(),
                    kind: element.kind.clone(),
                    label,
                    at: at.to_owned(),
                });
            }
        });
        let transforms = compiled
            .nodes
            .iter()
            .filter(|(_, node)| matches!(node.kind, NodeKind::Transform(_)))
            .map(|(id, _)| id.clone())
            .collect();
        Self {
            next,
            edited,
            acts,
            controls,
            transforms,
        }
    }

    /// The sinks and commands `control` reaches, through anything but other
    /// elements and the sinks' own outputs.
    fn reaches(&self, control: &str, elements: &BTreeSet<String>) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        let mut seen = BTreeSet::new();
        let mut stack = vec![control.to_owned()];
        while let Some(at) = stack.pop() {
            // An editor is used by changing and saving its document.
            let edges = match at == control && self.editors().any(|id| id == control) {
                true => &self.edited,
                false => &self.next,
            };
            for to in edges.get(&at).into_iter().flatten() {
                if !seen.insert(to.clone()) || elements.contains(to) {
                    continue;
                }
                match self.acts.contains_key(to) {
                    true => {
                        found.insert(to.clone());
                    }
                    false => stack.push(to.clone()),
                }
            }
        }
        found
    }

    /// The editors' ids.
    fn editors(&self) -> impl Iterator<Item = &str> {
        self.controls
            .iter()
            .filter(|control| {
                matches!(
                    control.kind.as_str(),
                    "raster" | "tile_grid" | "lanes" | "animation"
                )
            })
            .map(|control| control.id.as_str())
    }

    /// Whether `from` feeds `to`, through any nodes.
    fn feeds(&self, from: &str, to: &str) -> bool {
        let mut seen = BTreeSet::new();
        let mut stack = vec![from.to_owned()];
        while let Some(at) = stack.pop() {
            if at == to {
                return true;
            }
            let next = self.next.get(&at).into_iter().flatten();
            stack.extend(next.filter(|node| seen.insert((*node).clone())).cloned());
        }
        false
    }
}

// ── A run ────────────────────────────────────────────────────────────────────

/// What one use of a control set off.
#[derive(Debug, Clone, Default)]
struct Fired {
    /// Each sink or command that fired, with the value it was sent.
    acts: Vec<(String, Option<Value>)>,
    /// The engine's errors, as node and message.
    errors: Vec<(String, String)>,
    /// Each transform that ran, and whether it produced anything.
    ran: BTreeMap<String, bool>,
}

/// One smoke run: the engine, its prepared transforms, and what it showed.
struct Run<'a> {
    engine: Engine,
    compiled: &'a Compiled,
    assets: &'a dyn AssetReader,
    runner: &'a dyn TransformRunner,
    world: &'a World,
    /// Each transform node's prepared instance.
    prepared: BTreeMap<String, Box<dyn Transform>>,
    /// What the engine presented, in order.
    updates: Vec<Update>,
    /// The latest value each element port was sent.
    shown: BTreeMap<(String, String), Value>,
    /// When the engine wants its next tick.
    timer: Option<u64>,
    /// What the input being handled set off.
    fired: Fired,
    /// Effects carried out so far.
    effects: usize,
    /// The most it carries out: [`MAX_EFFECTS`].
    limit: usize,
}

impl<'a> Run<'a> {
    /// A run of `compiled` in `world`, opened.
    fn new(
        compiled: &'a Compiled,
        assets: &'a dyn AssetReader,
        runner: &'a dyn TransformRunner,
        world: &'a World,
    ) -> Self {
        let mut run = Self {
            engine: Engine::new(compiled.clone()),
            compiled,
            assets,
            runner,
            world,
            prepared: BTreeMap::new(),
            updates: Vec::new(),
            shown: BTreeMap::new(),
            timer: None,
            fired: Fired::default(),
            effects: 0,
            limit: MAX_EFFECTS,
        };
        run.feed(Input::Tick { now_ms: 0 });
        run.feed(Input::Open);
        run.feed(Input::Visible(true));
        run
    }

    /// The element ids.
    fn elements(&self) -> BTreeSet<String> {
        self.compiled
            .nodes
            .iter()
            .filter(|(_, node)| matches!(node.kind, NodeKind::Element { .. }))
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// Use the panel with items: open errors, then pick every selection's
    /// first row, then use each button and form in turn. A control that
    /// leaves a sink it reaches unfired is tried again with every
    /// selection's last row picked: moving the first item earlier rightly
    /// does nothing.
    fn populated(mut self, graph: &Graph, report: &mut Report) -> Vec<Update> {
        let opened = std::mem::take(&mut self.fired);
        engine_errors(&opened, "opening the panel", report);
        let elements = self.elements();
        let mut asked: Vec<(String, String, Value)> = Vec::new();
        let (picks, uses): (Vec<&Control>, Vec<&Control>) =
            graph.controls.iter().partition(|control| control.picks());
        let mut unfired: Vec<(&Control, BTreeSet<String>, BTreeMap<String, bool>)> = Vec::new();
        // What it shows with the first rows picked, before any button is
        // used, is what its picture is drawn from.
        let mut shown = None;
        for control in picks.iter().chain(&uses) {
            if !control.picks() && shown.is_none() {
                shown = Some(self.updates.len());
            }
            let Some(events) = self.event_of(control, Pick::First) else {
                continue;
            };
            let fired = self.use_control(events);
            let doing = format!("using {} ({})", control.label, control.id);
            engine_errors(&fired, &doing, report);
            check_acts(control, &fired, graph, report);
            asked.extend(dispatches(self.compiled, control, &fired));
            let left = missing(control, &fired, graph, &elements);
            if !left.is_empty() {
                unfired.push((control, left, fired.ran));
            }
        }
        if !unfired.is_empty() {
            for pick in &picks {
                if let Some(events) = self.event_of(pick, Pick::Last) {
                    self.use_control(events);
                }
            }
            for (control, left, ran) in &mut unfired {
                let fired = self.use_control(self.act_event(control));
                left.retain(|sink| !fired.acts.iter().any(|(node, _)| node == sink));
                for (node, produced) in fired.ran {
                    *ran.entry(node).or_default() |= produced;
                }
            }
        }
        for (control, left, ran) in unfired {
            for sink in left {
                let stopped =
                    blame::stopped(&graph.next, &graph.transforms, &ran, &control.id, &sink);
                report.error(problem(
                    Rule::Unfired,
                    &control.at,
                    format!(
                        "{} ({}) is piped to {sink}, but using it with the first or the last \
                         item picked never reached {sink}: {stopped}",
                        control.label, control.id
                    ),
                    "Fix the transform named, then check again; the rest of the chain is \
                     only worth reading when it names none.",
                ));
            }
        }
        duplicates(&asked, report);
        raw_cells(&self.shown, graph, report);
        let mut updates = self.updates;
        updates.truncate(shown.unwrap_or(usize::MAX));
        updates
    }

    /// Use the panel with no items: open errors, then each button and form,
    /// at least one of which must do something.
    fn empty(mut self, graph: &Graph, report: &mut Report) -> Vec<Update> {
        let opened = std::mem::take(&mut self.fired);
        engine_errors(&opened, "opening the panel with no items", report);
        let snapshot = self.updates.clone();
        let uses: Vec<&Control> = graph
            .controls
            .iter()
            .filter(|control| matches!(control.kind.as_str(), "button" | "form"))
            .collect();
        let mut acted = false;
        let elements = self.elements();
        let reaching = uses
            .iter()
            .any(|control| !graph.reaches(&control.id, &elements).is_empty());
        for control in &uses {
            let fired = self.use_control(self.act_event(control));
            let doing = format!("using {} ({}) with no items", control.label, control.id);
            engine_errors(&fired, &doing, report);
            acted |= !fired.acts.is_empty();
        }
        if reaching && !acted {
            report.error(problem(
                Rule::NoFirstAction,
                "/ui",
                "with no items, none of the panel's buttons or forms does anything".to_owned(),
                "Give the empty panel a first action that works with zero items, such as a New \
                 button that creates an item or starts the agent that makes them, and say so in \
                 the table's empty text.",
            ));
        }
        snapshot
    }

    /// The events using `control` sends, as the renderer would: a click, a
    /// select of the first (or last) row, that option, the form's value, or
    /// an editor's document changed and saved.
    fn event_of(&self, control: &Control, pick: Pick) -> Option<Vec<ElementEvent>> {
        let shown = |port: &str| self.shown.get(&(control.id.clone(), port.to_owned()));
        let (port, payload) = match control.kind.as_str() {
            "table" => {
                let rows = shown("value").map(rows_of).unwrap_or_default();
                let row = pick.of(rows)?;
                // A keyed row (a selection's) is picked by its key.
                let key = shown("value").and_then(|value| row_key(value, row));
                let hit = match key {
                    Some(key) => json!({"key": key, "seq": row + 1}),
                    None => json!({"row": row}),
                };
                ("select", event("select", Some(hit), None))
            }
            "tree" => {
                let ids = shown("value").map(ids_of).unwrap_or_default();
                let id = pick.from(&ids)?.clone();
                let value = json!({"id": id, "label": id, "folder": false});
                ("select", event("select", Some(json!(id)), Some(value)))
            }
            "select" => {
                let options = shown("options").and_then(Value::as_array)?;
                let option = pick.from(options)?;
                let value = option.get("value").unwrap_or(option);
                ("value", Payload::json(value))
            }
            _ => return Some(self.act_event(control)),
        };
        Some(vec![ElementEvent {
            node: control.id.clone(),
            port: port.to_owned(),
            signal: payload,
        }])
    }

    /// The events using the button, form or editor `control` sends: a
    /// click, the form's value submitted, or the editor's document (what
    /// it was shown, else a small one of its kind) changed, then saved.
    /// An editor bound to a subject with no item open offers nothing to
    /// use, and a form bound to one submits its fields for that item.
    fn act_event(&self, control: &Control) -> Vec<ElementEvent> {
        let shown = self.shown.get(&(control.id.clone(), "value".to_owned()));
        let bound = self.shown.get(&(control.id.clone(), "subject".to_owned()));
        let subject = bound.and_then(Subject::of);
        if bound.is_some() && subject.is_none() {
            return Vec::new();
        }
        let at = |port: &str, signal: Payload| ElementEvent {
            node: control.id.clone(),
            port: port.to_owned(),
            signal,
        };
        match control.kind.as_str() {
            "button" => vec![at("click", event("click", None, None))],
            "form" => {
                let fields = subject.as_ref().map(Subject::fields);
                let value = shown.cloned().or(fields).unwrap_or_else(|| json!({}));
                let value = match subject {
                    Some(subject) => json!({"key": subject.key, "fields": value}),
                    None => value,
                };
                vec![at("submit", Payload::json(&value))]
            }
            kind => {
                let document = edited(kind, shown);
                vec![at("change", document.clone()), at("save", document)]
            }
        }
    }

    /// Send `events` and say what they set off.
    fn use_control(&mut self, events: Vec<ElementEvent>) -> Fired {
        self.fired = Fired::default();
        for event in events {
            self.feed(Input::Element(event));
        }
        std::mem::take(&mut self.fired)
    }

    /// Feed `input` and carry out every effect it leads to, running timers
    /// as they come due.
    fn feed(&mut self, input: Input) {
        let mut queue: VecDeque<Effect> = self.engine.input(input).into();
        let mut timers = 0;
        loop {
            while let Some(effect) = queue.pop_front() {
                self.effects += 1;
                if self.effects > self.limit {
                    let why = "the panel kept going past the smoke test's limit".to_owned();
                    self.fired.errors.push((String::new(), why));
                    return;
                }
                for next in self.effect(effect) {
                    queue.extend(self.engine.input(next));
                }
            }
            match self.timer.take() {
                Some(at) if timers < MAX_TIMERS => {
                    timers += 1;
                    queue.extend(self.engine.input(Input::Tick { now_ms: at }));
                }
                _ => return,
            }
        }
    }

    /// Carry out `effect` as the fake host: what comes back to the engine.
    fn effect(&mut self, effect: Effect) -> Vec<Input> {
        match effect {
            Effect::ReadFile { node, path } => {
                let result = Ok(self.world.file(path.as_str()));
                vec![Input::FileRead { node, path, result }]
            }
            Effect::ListFiles { node, .. } => vec![Input::FilesListed {
                node,
                result: Ok(Vec::new()),
            }],
            Effect::Subscribe(call) => vec![Input::Host {
                node: call.node.clone(),
                result: self.world.subscribe(&call),
            }],
            Effect::LoadState { node, .. } => vec![Input::StateLoaded {
                node,
                result: Ok(None),
            }],
            Effect::WriteFile {
                node, path, data, ..
            } => {
                let value = serde_json::from_slice(&data).ok();
                self.fired.acts.push((node.clone(), value));
                let result = Ok(ContentHash::of(&data));
                vec![Input::FileWritten { node, path, result }]
            }
            Effect::RequestRun { command, .. } => {
                self.fired.acts.push((command.node, None));
                Vec::new()
            }
            Effect::HostSend {
                run,
                call,
                input,
                approval,
            } => {
                let value = input
                    .payload
                    .as_json()
                    .ok()
                    .or_else(|| input.payload.as_text().ok().map(|text| json!(text)));
                self.fired.acts.push((call.node.clone(), value.clone()));
                let mut inputs = Vec::new();
                if approval.is_some() {
                    inputs.push(Input::Approval {
                        run,
                        approval: Approval::Allow,
                    });
                }
                let result = Ok(host_answer(&call, value.as_ref()));
                inputs.push(Input::HostDone { run, result });
                inputs
            }
            Effect::Agent { node, message, .. } => {
                self.fired
                    .acts
                    .push((node, message.as_text().ok().map(|text| json!(text))));
                Vec::new()
            }
            Effect::Notify { node, .. } => {
                self.fired.acts.push((node, None));
                Vec::new()
            }
            Effect::Open { node, request } => {
                let value = serde_json::to_value(&request).ok();
                self.fired.acts.push((node, value));
                Vec::new()
            }
            Effect::PrepareTransform(spec) => {
                let prepared = match &spec.def.engine {
                    TransformEngine::Builtin { name } => builtins::prepare(name, &spec),
                    _ => self.runner.prepare(&spec, self.assets),
                };
                let node = spec.node.clone();
                let error = match prepared {
                    Ok(transform) => {
                        self.prepared.insert(node.clone(), transform);
                        None
                    }
                    Err(error) => Some(error),
                };
                vec![Input::TransformReady { node, error }]
            }
            Effect::RunTransform { run, node, call } => {
                let result = match self.prepared.get_mut(&node) {
                    Some(transform) => transform.run(call, &CancelToken::new()),
                    None => Err(pipeui_core::host::TransformError::new(
                        pipeui_core::host::TransformErrorKind::Interface,
                        "the transform isn't prepared",
                    )),
                };
                let produced = result.as_ref().is_ok_and(|outputs| !outputs.is_empty());
                *self.fired.ran.entry(node).or_default() |= produced;
                vec![Input::TransformDone { run, result }]
            }
            Effect::SetTimer { at_ms } => {
                self.timer = Some(at_ms);
                Vec::new()
            }
            Effect::Present(updates) => {
                self.present(updates);
                Vec::new()
            }
            Effect::Diagnostic(diagnostic) => {
                self.fired
                    .errors
                    .push((diagnostic.pointer, diagnostic.message));
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// Keep `updates`: their values for the controls, their issues as
    /// errors.
    fn present(&mut self, updates: Vec<Update>) {
        for update in &updates {
            match update {
                Update::Port { node, port, signal } => {
                    let value = signal.payload().and_then(|payload| payload.as_json().ok());
                    if let Some(value) = value {
                        self.shown.insert((node.clone(), port.clone()), value);
                    }
                }
                Update::Issue {
                    node,
                    issue: Some(issue),
                } => self
                    .fired
                    .errors
                    .push((node.clone(), issue.message.clone())),
                _ => {}
            }
        }
        self.updates.extend(updates);
    }
}

/// Which row a selection picks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pick {
    /// The first.
    First,
    /// The last.
    Last,
}

impl Pick {
    /// The row it picks of `rows`; none when there are none.
    fn of(self, rows: usize) -> Option<usize> {
        let last = rows.checked_sub(1)?;
        Some(match self {
            Self::First => 0,
            Self::Last => last,
        })
    }

    /// The one it picks of `items`; none when there are none.
    fn from<T>(self, items: &[T]) -> Option<&T> {
        match self {
            Self::First => items.first(),
            Self::Last => items.last(),
        }
    }
}

impl Control {
    /// Whether it only picks: a table, a tree or a dropdown.
    fn picks(&self) -> bool {
        matches!(self.kind.as_str(), "table" | "tree" | "select")
    }
}

/// The sinks and commands `control` reaches that using it did not fire;
/// none for a selection, which only picks.
fn missing(
    control: &Control,
    fired: &Fired,
    graph: &Graph,
    elements: &BTreeSet<String>,
) -> BTreeSet<String> {
    if control.picks() {
        return BTreeSet::new();
    }
    let mut left = graph.reaches(&control.id, elements);
    left.retain(|sink| !fired.acts.iter().any(|(node, _)| node == sink));
    left
}

/// Check what using `control` set off: the values its sinks were sent,
/// and an item made and an agent started by one event.
fn check_acts(control: &Control, fired: &Fired, graph: &Graph, report: &mut Report) {
    let acted: BTreeSet<&str> = fired.acts.iter().map(|(node, _)| node.as_str()).collect();
    for (node, value) in &fired.acts {
        let act = graph.acts.get(node).map(String::as_str).unwrap_or_default();
        if let Some(why) = value.as_ref().and_then(|value| ill_formed(act, value)) {
            report.error(problem(
                Rule::IllFormed,
                &format!("/sinks/{node}"),
                format!("{} sent {node} a value it can't use: {why}", control.label),
                "Shape the value before the sink, with a transform, as the sink's port says.",
            ));
        }
    }
    let of = |act: &str| -> Vec<&str> {
        acted
            .iter()
            .copied()
            .filter(|node| graph.acts.get(*node).map(String::as_str) == Some(act))
            .collect()
    };
    let creates = of("item_create");
    for dispatch in of("dispatch") {
        if let Some(create) = creates.iter().find(|create| !graph.feeds(create, dispatch)) {
            report.error(problem(
                Rule::FanOut,
                &control.at,
                format!(
                    "one use of {} both creates an item ({create}) and starts an agent \
                     ({dispatch})",
                    control.label
                ),
                "Give each its own control, or pipe the item_create's created item to the \
                 dispatch, so the agent works on the item just made.",
            ));
        }
    }
}

/// What a host sink answers in a smoke run: a dispatch starts a task, an
/// item sink saves nothing.
fn host_answer(call: &HostCall, value: Option<&Value>) -> Vec<Named> {
    let port = match call.kind.as_str() {
        "dispatch" => {
            return vec![Named {
                port: "started".to_owned(),
                payload: Payload::json(&json!({"task": "smoke", "title": "Smoke test"})),
            }];
        }
        "item_create" => "created",
        "item_update" => "updated",
        "item_delete" => "deleted",
        // A part's file is neither read nor written in a smoke run.
        _ => return Vec::new(),
    };
    // The item as saved: the one named, or a new one of the sink's kind.
    let of = call
        .config
        .get("of")
        .and_then(Value::as_str)
        .unwrap_or("item");
    let named = value
        .and_then(|value| value.get("key"))
        .and_then(Value::as_str);
    let key = named.map_or_else(|| format!("{of}/smoke"), str::to_owned);
    let (kind, id) = key.split_once('/').unwrap_or((of, "smoke"));
    let item = json!({"key": key, "kind": kind, "id": id, "fields": {}, "parts": [], "refs": []});
    let mime = Mime::parse(pipe_items::ITEM).expect("PolyWright's types parse");
    vec![Named {
        port: port.to_owned(),
        payload: Payload::json_as(mime, &item),
    }]
}

/// `fired`'s engine errors, while `doing`, as errors in `report`.
fn engine_errors(fired: &Fired, doing: &str, report: &mut Report) {
    for (node, message) in &fired.errors {
        let at = match node.starts_with('/') || node.is_empty() {
            true => node.clone(),
            false => String::new(),
        };
        let said = match at.is_empty() && !node.is_empty() {
            true => format!("{node}: {message}"),
            false => message.clone(),
        };
        report.error(problem(
            Rule::Engine,
            &at,
            format!("while {doing}, {said}"),
            "Run the panel's pipes in your head with the value that arrives: each transform's \
             input must be what its upstream really sends (a select event is {\"type\", \
             \"hit\": {\"row\"}}, not the item).",
        ));
    }
}

/// Why `value` can't be what the sink of kind `act` takes, when it can't.
fn ill_formed(act: &str, value: &Value) -> Option<String> {
    let parsed = match act {
        "item_update" => serde_json::from_value::<ItemPatch>(value.clone())
            .map(drop)
            .map_err(|error| error.to_string()),
        "item_create" => serde_json::from_value::<ItemNew>(value.clone())
            .map(drop)
            .map_err(|error| error.to_string()),
        "item_delete" => pipe_items::delete_key(value).map(drop),
        "dispatch" => pipe_items::dispatch(value).map(drop),
        _ => Ok(()),
    };
    parsed.err()
}

/// The dispatches using `control` made, as (control, agent, request).
fn dispatches(
    compiled: &Compiled,
    control: &Control,
    fired: &Fired,
) -> Vec<(String, String, Value)> {
    fired
        .acts
        .iter()
        .filter_map(|(node, value)| {
            let host = match compiled.nodes.get(node).map(|node| &node.kind) {
                Some(NodeKind::Sink(Sink::Host(host))) if host.kind == "dispatch" => host,
                _ => return None,
            };
            let asked = pipe_items::dispatch(value.as_ref().unwrap_or(&Value::Null)).ok()?;
            let agent = host.config.get("agent").and_then(Value::as_str);
            let agent = agent.unwrap_or_default().to_owned();
            let items: Vec<String> = asked.items.iter().map(pipe_items::key_text).collect();
            let request = json!({
                "items": items,
                "target": asked.target.as_ref().map(pipe_items::key_text),
                "prompt": [host.config.get("prompt"), asked.prompt],
            });
            Some((control.label.clone(), agent, request))
        })
        .collect()
}

/// An error for each two controls whose dispatches ask the same agent the
/// same thing.
fn duplicates(asked: &[(String, String, Value)], report: &mut Report) {
    let mut seen: BTreeMap<(String, String), String> = BTreeMap::new();
    for (control, agent, request) in asked {
        let key = (agent.clone(), request.to_string());
        match seen.get(&key) {
            Some(first) if first != control => report.error(problem(
                Rule::Duplicate,
                "/sinks",
                format!(
                    "{first} and {control} both ask {agent} for the same thing, so one of them \
                     is not doing its job"
                ),
                "A control that redoes the picked item sends it ({\"items\": [key], \
                 \"target\": key}); one that makes a new one sends no items.",
            )),
            _ => {
                seen.insert(key, control.clone());
            }
        }
    }
}

/// An element event of `kind`, as the renderer sends it.
fn event(kind: &str, hit: Option<Value>, value: Option<Value>) -> Payload {
    let event = UiEvent {
        hit,
        value,
        ..UiEvent::new(kind)
    };
    let value = serde_json::to_value(event).unwrap_or_default();
    Payload::json_as(Mime::parse(EVENT).expect("a well-known type"), &value)
}

/// How many rows a table's value has: a table's `rows`, or an array's
/// length.
fn rows_of(value: &Value) -> usize {
    let rows = value.get("rows").unwrap_or(value);
    rows.as_array().map_or(0, Vec::len)
}

/// Row `row`'s key in a table's value, when its rows are keyed.
fn row_key(value: &Value, row: usize) -> Option<String> {
    let rows = value.get("rows").unwrap_or(value).as_array();
    let found = rows.into_iter().flatten().nth(row);
    found
        .and_then(|row| row.get("$key"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// Every `id` in a tree's value, depth first.
fn ids_of(value: &Value) -> Vec<String> {
    let mut ids = Vec::new();
    collect_ids(value, &mut ids);
    ids
}

/// The `id`s in `value`, depth first, into `ids`.
fn collect_ids(value: &Value, ids: &mut Vec<String>) {
    match value {
        Value::Object(fields) => {
            ids.extend(fields.get("id").and_then(Value::as_str).map(str::to_owned));
            fields
                .iter()
                .filter(|(key, _)| *key != "id")
                .for_each(|(_, value)| collect_ids(value, ids));
        }
        Value::Array(items) => items.iter().for_each(|item| collect_ids(item, ids)),
        _ => {}
    }
}

/// An `agent_status` source's ports, for `status`.
pub(crate) fn status_named(status: &AgentStatus) -> Vec<Named> {
    crate::pipeui::status_outputs(status)
}

/// The `items` source's value of `items`, as a host source sends it.
pub(crate) fn items_named(items: &Value) -> Vec<Named> {
    let mime = Mime::parse(ITEMS).expect("PolyWright's types parse");
    vec![Named {
        port: "value".to_owned(),
        payload: Payload::json_as(mime, items),
    }]
}

/// Shared so the world's file reads can be handed around.
pub(crate) type ReadFile = Arc<dyn Fn(&str) -> Option<Arc<[u8]>> + Send + Sync>;

#[cfg(test)]
mod tests;
