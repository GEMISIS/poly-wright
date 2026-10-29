//! The gap review, and updating the panels as the project grows.
//!
//! **The review** ([`CreationStep::GapReview`]) checks the panels against
//! the project itself, from the panels' own specs ([`gaps`]):
//!
//! - every kind of the project's own is editable somewhere: a component
//!   bound to its items (by kind, by key, through a selection of that
//!   kind, or through a link to items of that kind) carries a pack that
//!   edits them ([`editing`]);
//! - every agent that makes items has a button that starts it (a
//!   `ctl.invoke` naming it) in a panel where those items are edited; any
//!   other agent a job that needs a panel starts, and one whose items no
//!   panel edits, can be started from some panel: a `ctl.invoke` names it,
//!   or a `view.agent_status` is bound to it ([`agent_gap`]);
//! - every command a job runs has a Run button: a `ctl.run` whose `command`
//!   (or bound item) is the command item that runs it, found by what it
//!   runs ([`crate::seed_commands::command_for`]); a command no item runs
//!   can have none, and is said so ([`command_gaps`]);
//! - every file the slice made is editable somewhere: a text file in
//!   PolyWright's editor, any other in a panel whose spec names it as a
//!   value (not inside a longer one, nor in a title or a description);
//! - every job that needs a panel is covered by one that landed, as the
//!   designer said ([`Jobs::covers`]), for a panel that is there;
//! - every part of a kind of the project's own is shown somewhere: a
//!   component bound to its items names the part (its binding's `asset`, or
//!   a prop such as a gallery's `asset`) and takes what the part holds, by
//!   the catalog's shapes ([`unshown`]); and a tile map bound to an item
//!   reads its cells from a field the kind has, or from a JSON part its
//!   `part` names (which shows that part). A level editor whose map can't
//!   draw the level's layout is a gap, not a panel that passed;
//! - every part of an item of the project's own kinds holds a file: a
//!   level whose tile map was never attached is a gap, said as
//!   `level/forest has no tilemap file` ([`empty_parts`]), however well a
//!   panel would show it; and every JSON data part holds what it is for:
//!   a tile map with only its size is a gap, said as `level/pond-hop's
//!   tilemap has no cells` ([`crate::data_parts`]); and every state an
//!   animated part's index lists has the frames even a first, cheap
//!   version of it draws: a frog's idle with 2 of its 4 is a gap, said
//!   with the button that makes the rest ([`short_frames`]).
//!
//! - every file the project's code names is there: a sprite sheet or a
//!   track named by a path its agent never landed at is a gap, said with
//!   where it is named and the file like it that is
//!   ([`crate::references`]).
//!
//! - every value a panel tunes is one the project's code reads: a slider
//!   on a speed the code keeps a constant of its own for changes nothing
//!   ([`crate::tuning`]).
//!
//! The check is exact, so it needs no model: the judgement is the
//! designer's plan's, which the gaps go back to once ([`GAP_TASK`]), asked
//! only for new panels that close them. Only a job no panel was planned
//! for goes back ([`unplanned`]): a job whose planned panel was not added
//! (its writer couldn't finish it) already had its round, and planning it
//! again was a second whole panel round that spent the setup's budget; it
//! is reported, for the user to ask for again. With no such job, there is
//! no round. The panels there are stay as they are: they are read-only in
//! the run's scope, so only the new panels are written. A round that plans
//! no new panel writes nothing and ends there. What is still uncovered
//! after that is reported, in the step and the conversation.
//!
//! **Updating the panels.** Once the project is set up, a kind or an agent
//! added since its jobs were worked out ([`Jobs::seen`]) is noticed after
//! an agent is saved or a task lands ([`Service::offer_panel_update`]), and
//! the user is offered, once, to update the panels for it: a question in
//! the conversation, never a rebuild on its own. Yes works the jobs out
//! again, has the panel designer plan for what is new from them, and
//! reviews its panels the same way.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, PoisonError};

use leviath_core::mime::MimeRegistry;
use panel_spec::catalog::Catalog;
use panel_spec::shape::{Shape, matches};
use panel_spec::slice::MutationKind;
use panel_spec::spec::{ComponentInstance, PanelSpec};
use panel_spec::{Binding, ItemRef, Source};
use polywright_backend::tools::SlicePlanned;
use polywright_core::conversation::{
    Answer, ConversationKind, MessageContent, NoticeTone, Question, QuestionOption, Role,
};
use polywright_core::creation::CreationRecord;
use polywright_core::decision::{DecisionCategory, DecisionStatus, Door, Impact};
use polywright_core::jobs::{Jobs, JobsDerived, Need, Seen};
use polywright_core::kind::KindCatalog;
use polywright_core::panel;
use polywright_core::task::TaskRecord;
use polywright_core::worker::{CreationStep, StepState};
use polywright_core::{ConversationId, QuestionId, TaskId};
use serde_json::Value;

use crate::generate::{Designer, Generation};
use crate::panels::PANEL_DESIGNER;
use crate::service::Service;
use crate::slice::{JOBS_TASK_TEXT, answer, panels_request, setup_args};
use crate::turn::conversation;

/// The part the job deriver plays when the panels are updated.
pub(crate) const REFRESH_JOBS: &str = "refresh_jobs";

/// The application types PolyWright's editor edits as text.
pub(crate) const TEXT_TYPES: [&str; 6] = [
    "application/json",
    "application/toml",
    "application/xml",
    "application/yaml",
    "application/x-yaml",
    "application/javascript",
];

/// The changes that make a pack an editing one: a component carrying it
/// edits the items it is bound to. Creating, annotating and the model's
/// own bookkeeping (merges, types) are not editing an item.
const EDITS: [MutationKind; 6] = [
    MutationKind::SetField,
    MutationKind::SetAsset,
    MutationKind::AddLink,
    MutationKind::RemoveLink,
    MutationKind::AddEditLayer,
    MutationKind::UpdateLayer,
];

/// The pack that starts an agent, and the view that shows one's state.
const INVOKE: &str = "ctl.invoke";

/// The view that shows an agent's state.
const AGENT_STATUS: &str = "view.agent_status";

/// What the gap review sends back to the designer starts so.
pub(crate) const GAPS_BACK: &str = "A review of the panels you made found these gaps. Plan only \
    new panels that close them: the panels there are stay as they are, so plan none of them \
    again, and when no new panel would close a gap, plan none:";

/// The panel designer's task when the gaps go back to it.
pub(crate) const GAP_TASK: &str = "Plan and write only the new panels that close the gaps \
    `request` lists. The existing panels, in `scope`, stay as they are: plan none of them \
    again. When no new panel would close a gap, plan no panels.";

/// The panel designer task's title when the gaps go back to it.
pub(crate) const GAP_TITLE: &str = "Close the panels' gaps";

/// What the Panels step says when the gap round planned no new panel.
pub(crate) const NO_NEW_PANELS: &str = "No new panels for the gaps";

/// What the GapReview step says when nothing is uncovered.
pub(crate) const NO_GAPS: &str = "Everything has a place";

/// The offer to update the panels.
#[derive(Debug, Default)]
pub(crate) struct Offer {
    /// The question asking, and what the project had when it asked.
    pub(crate) asked: Option<(QuestionId, Seen)>,
    /// The panel designer task updating the panels, while it runs.
    pub(crate) designer: Option<TaskId>,
}

/// What the review checks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Subjects {
    /// The project's own kinds, by id.
    pub(crate) kinds: Vec<String>,
    /// The agents that make items, by id.
    pub(crate) agents: Vec<String>,
    /// The files the slice made that only a panel edits, by path
    /// ([`needing_a_panel`]).
    pub(crate) files: Vec<String>,
    /// The jobs that need a panel, with the agents each starts.
    pub(crate) jobs: Vec<(String, Vec<String>)>,
    /// The kind each link of a kind points at, by kind and link name.
    pub(crate) links: BTreeMap<(String, String), String>,
    /// The project's own kinds' parts, by kind: each part's name and the
    /// media types it takes.
    pub(crate) parts: BTreeMap<String, Vec<(String, Vec<String>)>>,
    /// The project's own kinds' field names, by kind; none for a kind
    /// whose schema names none, whose fields are unknown.
    pub(crate) fields: BTreeMap<String, BTreeSet<String>>,
    /// The kinds each agent that makes items makes, by agent.
    pub(crate) makes: BTreeMap<String, Vec<String>>,
    /// The commands the jobs run: each job, the command as it gives it,
    /// and the command item that runs it, when one does.
    pub(crate) commands: Vec<(String, String, Option<String>)>,
    /// The parts of the project's own items that hold no file: each item's
    /// key and the part's name.
    pub(crate) empty: Vec<(String, String)>,
    /// The data parts of the project's own items that hold a stub, a line
    /// each: `level/pond-hop's tilemap has no cells`
    /// ([`crate::data_parts::stubs`]).
    pub(crate) stubs: Vec<String>,
    /// The animated parts of the project's own items with a state short of
    /// frames: each item's key, the part's name, and how many frames of
    /// which state it has (`has 2 of 4 idle frames`)
    /// ([`Service::short_frames_of`]).
    pub(crate) short: Vec<(String, String, String)>,
    /// The files the project's code names that aren't there, a line each
    /// with its fix ([`crate::references`]).
    pub(crate) missing: Vec<String>,
    /// The fields a panel can tune that no code of the project reads, by
    /// kind ([`crate::tuning`]).
    pub(crate) unread: BTreeMap<String, BTreeSet<String>>,
    /// The gaps in how the values are bound ([`Service::binding_gaps`]).
    pub(crate) bindings: Vec<String>,
    /// The agents the panels start that can't run now, by id, with why
    /// (no model the user set up makes what they need).
    pub(crate) blocked: BTreeMap<String, String>,
}

/// The pack of a Run button.
const RUN: &str = "ctl.run";

/// What one panel reaches: the kinds it edits, the agents it can start,
/// and the command items its Run buttons run.
#[derive(Debug, Default)]
struct Reach {
    /// The kinds edited.
    edited: BTreeSet<String>,
    /// The agents started: by a button, or shown by their status.
    started: BTreeSet<String>,
    /// The agents a button starts.
    invoked: BTreeSet<String>,
    /// The command items run.
    runs: BTreeSet<String>,
}

/// The component that draws a tile map, and the field it reads its cells
/// from when no prop names one.
const TILE_MAP: (&str, &str) = ("view.tile_grid", "cells");

/// What the panels `specs` leave unshown of the parts of `subjects`' kinds
/// ([`Subjects::parts`]), and the tile maps that read their cells from a
/// field their kind hasn't: a line each.
fn unshown(catalog: &Catalog, subjects: &Subjects, specs: &[(PanelSpec, String)]) -> Vec<String> {
    let mut shown: BTreeSet<(String, String)> = BTreeSet::new();
    let mut lines = Vec::new();
    for (spec, _) in specs {
        for instance in spec.header.iter().chain(&spec.components) {
            let bound = instance.bind.as_ref();
            let kind = bound_kind(spec, instance, &subjects.links);
            let Some((binding, kind)) = bound.zip(kind) else {
                continue;
            };
            let accepts = instance
                .component
                .as_deref()
                .and_then(|id| catalog.component(id))
                .map(|component| &component.accepts);
            let parts = subjects.parts.get(&kind).into_iter().flatten();
            for (part, mimes) in parts {
                let named = names_part(spec, instance, part);
                let drawn = accepts.is_some_and(|accepts| shows(accepts, mimes));
                if (named && drawn) || reads_json_part(instance, binding, part, mimes) {
                    shown.insert((kind.clone(), part.clone()));
                }
            }
            lines.extend(cells_unread(spec, instance, (binding, &kind), subjects));
        }
    }
    for (kind, parts) in &subjects.parts {
        for (part, mimes) in parts {
            if !shown.contains(&(kind.clone(), part.clone())) {
                lines.push(format!(
                    "The {kind}'s {part} part ({}) is shown in no panel: no component that \
                     shows it is bound to it.",
                    mimes.join(", ")
                ));
            }
        }
    }
    lines
}

/// The `part` prop of `instance` or of its `binding`: the file a tile map
/// reads its cells from.
fn part_prop<'a>(instance: &'a ComponentInstance, binding: &'a Binding) -> Option<&'a str> {
    let prop = instance
        .props
        .get("part")
        .or_else(|| binding.props.get("part"));
    prop.and_then(Value::as_str)
}

/// Whether `instance`, bound by `binding`, is a tile map that reads its
/// cells from the JSON part `part` (taking `mimes`): it shows that part,
/// though no file shape is what it accepts.
fn reads_json_part(
    instance: &ComponentInstance,
    binding: &Binding,
    part: &str,
    mimes: &[String],
) -> bool {
    let json = mimes
        .iter()
        .any(|mime| mime == "application/json" || mime.ends_with("+json"));
    instance.component.as_deref() == Some(TILE_MAP.0)
        && json
        && part_prop(instance, binding) == Some(part)
}

/// What a line about a part a panel's button makes says, between the part
/// and the button.
pub(crate) const NOT_MADE: &str = " is not made yet: ";

/// The parts of the project's own items that hold no file, a line each:
/// `level/forest has no tilemap file`. The panels can show a part, but
/// nothing is there to show. A part a button in one of `specs` makes (a
/// `ctl.invoke` on its item, by key or by a selection of its kind, for
/// that part or any) is not uncovered: it is said as
/// `sound-effect/hop-sound's audio is not made yet: Remake in Level Audio.`
/// When that button's agent can't run, it says why and what fixes it
/// first: live run 8's sound effects had no model that makes them, and
/// pressing Make clip would only fail again.
fn empty_parts(subjects: &Subjects, specs: &[(PanelSpec, String)]) -> Vec<String> {
    subjects
        .empty
        .iter()
        .map(|(item, part)| match maker_button(specs, item, part) {
            Some((label, panel, agent)) => match subjects.blocked.get(&agent) {
                Some(why) => format!(
                    "{item}'s {part}{NOT_MADE}the {agent} agent can't run: {why}. Connect a \
                     model that makes it, then press {label} in {panel}."
                ),
                None => format!("{item}'s {part}{NOT_MADE}{label} in {panel}."),
            },
            None => format!("{item} has no {part} file."),
        })
        .collect()
}

/// A line for each animated part in `subjects` with a state short of
/// frames: what it has, and the button in `specs` that makes the rest,
/// when one does (`character/frog's sprite has 2 of 4 idle frames; the rest
/// is not made yet: Regenerate in Characters.`).
fn short_frames(subjects: &Subjects, specs: &[(PanelSpec, String)]) -> Vec<String> {
    let short = subjects.short.iter();
    short
        .map(|(item, part, has)| match maker_button(specs, item, part) {
            Some((label, panel, _)) => {
                format!("{item}'s {part} {has}; the rest{NOT_MADE}{label} in {panel}.")
            }
            None => format!("{item}'s {part} {has}."),
        })
        .collect()
}

/// The button in `specs` that makes `item`'s `part`, its panel's title
/// and the agent it starts: a `ctl.invoke` whose `item` is the item's
/// key, or a selection of its kind, and whose `slot`, when it names one,
/// is the part.
fn maker_button(
    specs: &[(PanelSpec, String)],
    item: &str,
    part: &str,
) -> Option<(String, String, String)> {
    let kind = item.split_once('/').map(|(kind, _)| kind)?;
    specs.iter().find_map(|(spec, _)| {
        let packs = spec.header.iter().chain(&spec.components);
        let mut packs = packs.flat_map(|instance| &instance.controllers);
        let found = packs.find(|pack| {
            let aimed = pack
                .param_str("item")
                .is_some_and(|aim| match aim.strip_prefix('$') {
                    Some(selection) => {
                        spec.selections
                            .get(selection)
                            .and_then(|selection| selection.kind.as_deref())
                            == Some(kind)
                    }
                    None => aim == item,
                });
            let slot = pack.param_str("slot").is_none_or(|slot| slot == part);
            pack.id == INVOKE && aimed && slot
        })?;
        let label = found.param_str("label").unwrap_or("Make it").to_owned();
        let agent = found.param_str("agent").unwrap_or_default().to_owned();
        Some((label, spec.title.clone(), agent))
    })
}

/// Whether `instance` in `spec` names the part `part`: its binding's (or
/// its named binding's) `asset`, or a prop of its own or its binding's.
fn names_part(spec: &PanelSpec, instance: &ComponentInstance, part: &str) -> bool {
    let binding = instance.bind.as_ref().map(|binding| match &binding.source {
        Source::Named(name) => spec.bindings.get(name).unwrap_or(binding),
        _ => binding,
    });
    let asset = binding.and_then(|binding| binding.asset.as_deref()) == Some(part);
    let props = instance.props.values().chain(
        binding
            .into_iter()
            .flat_map(|binding| binding.props.values()),
    );
    asset || props.into_iter().any(|value| value.as_str() == Some(part))
}

/// Whether a component that accepts `accepts` shows a file of one of
/// `mimes`: one, or one of each of many items.
fn shows(accepts: &Shape, mimes: &[String]) -> bool {
    mimes.iter().any(|mime| {
        let one = Shape::asset(mime);
        let many = Shape::collection(one.clone());
        matches(accepts, &one).is_ok() || matches(accepts, &many).is_ok()
    })
}

/// The gap of a tile map `instance` in `spec`, bound by `binding` to an
/// item of `kind` (not to one of its files), whose cells field `kind` hasn't, when it is
/// one.
fn cells_unread(
    spec: &PanelSpec,
    instance: &ComponentInstance,
    (binding, kind): (&Binding, &str),
    subjects: &Subjects,
) -> Option<String> {
    let (component, default) = TILE_MAP;
    if instance.component.as_deref() != Some(component) {
        return None;
    }
    let fields = subjects
        .fields
        .get(kind)
        .filter(|fields| !fields.is_empty())?;
    let props = instance
        .props
        .get("cells_from")
        .or_else(|| binding.props.get("cells_from"));
    let field = props.and_then(Value::as_str).unwrap_or(default);
    let on_a_file = binding.asset.is_some() || part_prop(instance, binding).is_some();
    (!on_a_file && !fields.contains(field)).then(|| {
        let slot = instance.slot.as_deref().unwrap_or("header");
        format!(
            "The {kind}'s tile map ({slot} in {}) reads its cells from the field {field}, which \
             a {kind} hasn't: it draws no {kind}'s layout.",
            spec.panel_id
        )
    })
}

/// The kind of the items `instance` in `spec` is bound to: its binding's
/// kind, the kind of a key it names, the kind of the selection it reads,
/// or, for a link, the kind the link points at (by `links`).
pub(crate) fn bound_kind(
    spec: &PanelSpec,
    instance: &ComponentInstance,
    links: &BTreeMap<(String, String), String>,
) -> Option<String> {
    let binding = instance.bind.as_ref()?;
    let binding = match &binding.source {
        Source::Named(name) => spec.bindings.get(name)?,
        _ => binding,
    };
    let kind_of = |item: &ItemRef| match item {
        ItemRef::Key(key) => key.split_once('/').map(|(kind, _)| kind.to_owned()),
        ItemRef::Selection(name) => spec.selections.get(name)?.kind.clone(),
    };
    match &binding.source {
        Source::Items { kind, .. } => Some(kind.clone()),
        Source::Selection(name) => spec.selections.get(name)?.kind.clone(),
        Source::Item(item) | Source::Field { item, .. } => kind_of(item),
        Source::Linked { from, link } => links.get(&(kind_of(from)?, link.clone())).cloned(),
        Source::Log(_) | Source::Named(_) => None,
    }
}

/// Whether the panel file `text` names `file` as a value of its own: a
/// whole string, anywhere but a title or a description.
fn names_file(text: &str, file: &str) -> bool {
    fn walk(value: &Value, file: &str) -> bool {
        match value {
            Value::String(text) => text == file,
            Value::Array(values) => values.iter().any(|value| walk(value, file)),
            Value::Object(map) => map
                .iter()
                .filter(|(key, _)| !matches!(key.as_str(), "title" | "description"))
                .any(|(_, value)| walk(value, file)),
            _ => false,
        }
    }
    panel_spec::yaml::from_yaml::<Value>(text).is_ok_and(|value| walk(&value, file))
}

/// Whether `instance` carries a pack that edits what it is bound to
/// ([`EDITS`]).
pub(crate) fn editing(catalog: &Catalog, instance: &ComponentInstance) -> bool {
    instance.controllers.iter().any(|pack| {
        let emits = catalog
            .pack(&pack.id)
            .map(|spec| spec.effective_emits(pack));
        emits
            .into_iter()
            .flatten()
            .any(|kind| EDITS.contains(&kind))
    })
}

/// The key an instance is bound to, when it is bound to one item by key.
fn bound_key(instance: &ComponentInstance) -> Option<String> {
    match &instance.bind.as_ref()?.source {
        Source::Item(ItemRef::Key(key)) => Some(key.clone()),
        _ => None,
    }
}

/// What `spec` reaches: the kinds it edits (its links' kinds by
/// `links`), the agents it can start, and the command items it runs (a
/// Run button's `command`, else the item it is bound to).
fn reach(catalog: &Catalog, spec: &PanelSpec, links: &BTreeMap<(String, String), String>) -> Reach {
    let mut reach = Reach::default();
    let (edited, started) = (&mut reach.edited, &mut reach.started);
    for instance in spec.header.iter().chain(&spec.components) {
        if editing(catalog, instance) {
            edited.extend(bound_kind(spec, instance, links));
        }
        for pack in instance.controllers.iter().filter(|pack| pack.id == INVOKE) {
            let agent = pack.param_str("agent").map(str::to_owned);
            started.extend(agent.clone());
            reach.invoked.extend(agent);
        }
        for pack in instance.controllers.iter().filter(|pack| pack.id == RUN) {
            let command = pack.param_str("command").map(str::to_owned);
            reach.runs.extend(command.or_else(|| bound_key(instance)));
        }
        if instance.component.as_deref() == Some(AGENT_STATUS) {
            let key = bound_key(instance);
            started.extend(key.and_then(|key| key.rsplit('/').next().map(str::to_owned)));
        }
    }
    reach
}

/// What the panels `specs` (each with its file's text) leave uncovered of
/// `subjects`, a line each, with `covers` the jobs each panel covers, by
/// panel id.
pub(crate) fn gaps(
    subjects: &Subjects,
    specs: &[(PanelSpec, String)],
    covers: &BTreeMap<String, Vec<String>>,
) -> Vec<String> {
    let catalog = Catalog::builtin();
    let unshown = unshown(&catalog, subjects, specs);
    let reaches: Vec<Reach> = specs
        .iter()
        .map(|(spec, _)| reach(&catalog, spec, &subjects.links))
        .collect();
    let ids: BTreeSet<&str> = specs
        .iter()
        .map(|(spec, _)| spec.panel_id.as_str())
        .collect();
    let edited: BTreeSet<&String> = reaches.iter().flat_map(|reach| &reach.edited).collect();
    let dispatched: BTreeSet<&str> = reaches
        .iter()
        .flat_map(|reach| &reach.started)
        .map(String::as_str)
        .collect();
    let mut lines = Vec::new();
    for kind in &subjects.kinds {
        if !edited.contains(kind) {
            lines.push(format!("The kind {kind} is edited in no panel."));
        }
    }
    let mut agents: Vec<&str> = subjects.agents.iter().map(String::as_str).collect();
    for (_, starts) in &subjects.jobs {
        agents.extend(starts.iter().map(String::as_str));
    }
    let mut named = BTreeSet::new();
    for agent in agents.into_iter().filter(|agent| named.insert(*agent)) {
        lines.extend(agent_gap(agent, subjects, &reaches, &dispatched));
    }
    lines.extend(command_gaps(subjects, &reaches));
    let registry = MimeRegistry::builtin();
    let texts: Vec<&str> = specs.iter().map(|(_, text)| text.as_str()).collect();
    let mut listed = BTreeSet::new();
    for file in &subjects.files {
        let shown = texts.iter().any(|text| names_file(text, file));
        if listed.insert(file.as_str()) && !shown && !is_text(file, &registry) {
            lines.push(format!("The file {file} is editable in no panel."));
        }
    }
    lines.extend(unshown);
    lines.extend(empty_parts(subjects, specs));
    lines.extend(short_frames(subjects, specs));
    lines.extend(subjects.stubs.iter().map(|stub| format!("{stub}.")));
    lines.extend(subjects.missing.iter().cloned());
    lines.extend(crate::tuning::untuned(subjects, specs));
    lines.extend(subjects.bindings.iter().cloned());
    for (job, _) in &subjects.jobs {
        let planned: Vec<&str> = covers
            .iter()
            .filter(|(_, jobs)| jobs.contains(job))
            .map(|(panel, _)| panel.as_str())
            .collect();
        if planned.iter().any(|panel| ids.contains(panel)) {
            continue;
        }
        lines.push(match planned.as_slice() {
            [] => no_panel(job),
            panels => format!(
                "The job {job} has no panel: {} was planned for it, but not added.",
                crate::panels::join(panels)
            ),
        });
    }
    lines
}

/// The gap of `agent`, if it has one: an agent that makes items needs a
/// button that starts it in a panel where they are edited (where none is,
/// the kinds' own gaps say so); any other agent, a button or its status
/// somewhere.
fn agent_gap(
    agent: &str,
    subjects: &Subjects,
    reaches: &[Reach],
    dispatched: &BTreeSet<&str>,
) -> Option<String> {
    let makes = subjects.makes.get(agent).filter(|kinds| !kinds.is_empty());
    if let Some(kinds) = makes {
        let editing: Vec<&Reach> = reaches
            .iter()
            .filter(|reach| kinds.iter().any(|kind| reach.edited.contains(kind)))
            .collect();
        if !editing.is_empty() {
            let started = editing.iter().any(|reach| reach.invoked.contains(agent));
            return (!started).then(|| {
                format!(
                    "The agent {agent} makes {} items, but no panel where they are edited has \
                     a button that starts it.",
                    kinds.join(", ")
                )
            });
        }
    }
    (!dispatched.contains(agent))
        .then(|| format!("The agent {agent} can be started from no panel."))
}

/// The gaps of the commands the jobs run: each needs a Run button for the
/// command item that runs it, and one no item runs can have none.
fn command_gaps(subjects: &Subjects, reaches: &[Reach]) -> Vec<String> {
    let mut lines = Vec::new();
    for (job, text, item) in &subjects.commands {
        let line = match item {
            None => format!(
                "The job {job} runs `{text}`, but no command item runs it, so no Run button \
                 can: make a command item for it."
            ),
            Some(key) if !reaches.iter().any(|reach| reach.runs.contains(key)) => format!(
                "The job {job} runs `{text}` ({key}), but no panel has a Run button for it."
            ),
            Some(_) => continue,
        };
        if !lines.contains(&line) {
            lines.push(line);
        }
    }
    lines
}

/// The gap of `job`, which needs a panel and was planned none.
fn no_panel(job: &str) -> String {
    format!("The job {job} needs a panel and has none.")
}

/// The gaps the designer is asked again for: each job of `subjects` that
/// needs a panel and that no panel was planned for, by `covers`. A job
/// whose planned panel was not added is left out: it is reported instead.
pub(crate) fn unplanned(
    subjects: &Subjects,
    covers: &BTreeMap<String, Vec<String>>,
) -> Vec<String> {
    subjects
        .jobs
        .iter()
        .filter(|(job, _)| !covers.values().any(|jobs| jobs.contains(job)))
        .map(|(job, _)| no_panel(job))
        .collect()
}

/// Whether PolyWright's editor edits the file at `path` as text.
pub(crate) fn is_text(path: &str, registry: &MimeRegistry) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    registry.from_name(name).is_some_and(|mime| {
        let mime = mime.as_str();
        mime.starts_with("text/") || TEXT_TYPES.contains(&mime)
    })
}

/// The files of `planned` (the slice's code pieces' files, a file in as
/// many pieces as changed it) that a panel must show, in the project at
/// `root`: each once, and none PolyWright's editor edits as text, by its
/// name or, for a name the registry doesn't know (`src/main.cpp`), by
/// what the file holds.
pub(crate) fn needing_a_panel(root: &std::path::Path, planned: Vec<String>) -> Vec<String> {
    let registry = MimeRegistry::builtin();
    let mut seen = BTreeSet::new();
    let text = |path: &str| {
        if is_text(path, &registry) {
            return true;
        }
        let Ok(bytes) = std::fs::read(root.join(path)) else {
            return false;
        };
        let mime = registry.resolve(None, Some(path), &bytes);
        let mime = mime.as_str();
        mime.starts_with("text/") || TEXT_TYPES.contains(&mime)
    };
    planned
        .into_iter()
        .filter(|path| seen.insert(path.clone()) && !text(path))
        .collect()
}

/// The question offering to update the panels for `added`.
pub(crate) fn offer_question(added: &[String]) -> Question {
    Question {
        id: QuestionId::generate(),
        prompt: format!(
            "Since the panels were planned, the project gained {}. Update the panels for them? \
             The jobs are worked out again, the panel designer plans for what is new, and what \
             is still uncovered is reported.",
            crate::panels::join(&added.iter().map(String::as_str).collect::<Vec<_>>())
        ),
        options: vec![
            QuestionOption {
                label: "Update the panels".to_string(),
                description: "Plan panels for what is new, from the project's jobs.".to_string(),
            },
            QuestionOption {
                label: "Not now".to_string(),
                description: "Keep the panels as they are. Ask for a panel any time.".to_string(),
            },
        ],
        recommended: None,
        allow_free_text: false,
        long_answer: false,
        door: Door::TwoWay,
        category: DecisionCategory::Design,
        impact: Impact::Low,
    }
}

impl Service {
    /// What the review checks in this project, with the slice `record`
    /// built.
    pub(crate) fn subjects(&self, record: Option<&CreationRecord>) -> Subjects {
        let jobs = self.store.load_jobs().ok().flatten().unwrap_or_default();
        let files = record
            .and_then(|record| record.slice.clone())
            .and_then(|slice| serde_json::from_value::<SlicePlanned>(slice).ok())
            .map(|plan| plan.code.into_iter().flat_map(|code| code.files).collect())
            .unwrap_or_default();
        let files = needing_a_panel(&self.project.root, files);
        let kinds = self.seen().kinds;
        let mut subjects = Subjects::default();
        let catalog = self.kinds().map(|(catalog, _)| catalog).ok();
        let kinds_of = |catalog| (catalog, KindCatalog::kinds(catalog));
        let each = catalog.iter().map(kinds_of);
        let each =
            each.flat_map(|(catalog, kinds)| kinds.into_iter().map(move |kind| (catalog, kind)));
        for (catalog, kind) in each {
            let id = kind.id.to_string();
            for link in &kind.refs {
                if let Some(to) = &link.kind {
                    let key = (id.clone(), link.name.clone());
                    subjects.links.insert(key, to.to_string());
                }
            }
            if !kinds.contains(&id) {
                continue;
            }
            let parts = kind.parts.iter();
            let parts = parts.map(|part| (part.name.clone(), part.accepts.clone()));
            subjects.parts.insert(id.clone(), parts.collect());
            subjects.empty.extend(self.empty_parts_of(kind));
            subjects.short.extend(self.short_frames_of(kind));
            subjects.stubs.extend(self.stub_parts_of(catalog, kind));
            // A kind whose schema names no fields has an empty set: unknown.
            let schema = kind.fields.iter();
            let fields = schema.filter_map(|schema| schema["properties"].as_object());
            let names = fields.flat_map(|fields| fields.keys().cloned());
            subjects.fields.insert(id, names.collect());
        }
        let makers: Vec<_> = self
            .project_specialists()
            .into_iter()
            .filter(|agent| !agent.produces.is_empty())
            .collect();
        let known = self.command_items();
        let commands = jobs.jobs.iter().flat_map(|job| {
            job.commands.iter().map(|text| {
                let item = crate::seed_commands::command_for(text, &known);
                (job.id.clone(), text.clone(), item)
            })
        });
        let missing = crate::references::missing(&self.project.root);
        // Which of the agents the panels start can run, checked now.
        self.check_agents(None);
        Subjects {
            blocked: self.panels.availability.blocked(),
            unread: self.unread_fields(),
            bindings: self.binding_gaps(),
            kinds,
            missing: missing
                .iter()
                .map(crate::references::Missing::words)
                .collect(),
            agents: makers.iter().map(|agent| agent.id.clone()).collect(),
            makes: makers
                .iter()
                .map(|agent| {
                    let kinds = agent.produces.iter().map(|made| made.kind.to_string());
                    (agent.id.clone(), kinds.collect())
                })
                .collect(),
            commands: commands.collect(),
            files,
            jobs: jobs
                .jobs
                .iter()
                .filter(|job| job.need == Need::Panel)
                .map(|job| (job.id.clone(), job.agents.clone()))
                .collect(),
            ..subjects
        }
    }

    /// Each of the items of `kind` with a part of `kind` that holds no
    /// file, by key and part, in the order the store lists them; none when
    /// they can't be read.
    fn empty_parts_of(&self, kind: &polywright_core::kind::KindDef) -> Vec<(String, String)> {
        let items = self.model().backend().load_items(&kind.id);
        let items = items.unwrap_or_default().into_iter();
        let live = items.filter(|item| item.tombstone.is_none());
        let mut empty = Vec::new();
        for item in live {
            for part in &kind.parts {
                if !item.parts.iter().any(|held| held.slot == part.name) {
                    empty.push((item.key().to_string(), part.name.clone()));
                }
            }
        }
        empty
    }

    /// Each of the items of `kind` with an animated part whose index lists
    /// a state with fewer frames than even a first, cheap version draws of
    /// it ([`Budget::Cheap`]): by key and part, with what it has. A state
    /// the index leaves out is not counted: an item may have only some of
    /// its kind's states (a beetle that only walks).
    ///
    /// [`Budget::Cheap`]: polywright_core::kind::animation::job::Budget::Cheap
    pub(crate) fn short_frames_of(
        &self,
        kind: &polywright_core::kind::KindDef,
    ) -> Vec<(String, String, String)> {
        use polywright_core::kind::animation::{files, job::Budget};
        let items = self.model().backend().load_items(&kind.id);
        let items = items.unwrap_or_default().into_iter();
        let live = items.filter(|item| item.tombstone.is_none());
        let mut short = Vec::new();
        for item in live {
            for part in &kind.parts {
                let Some(spec) = &part.animation else {
                    continue;
                };
                let index = files::load_index(&self.project.root, &item, &part.name);
                let states = index.into_iter().flat_map(|(_, index)| index.states);
                for state in states {
                    let Some(declared) = spec.state(&state.name) else {
                        continue;
                    };
                    let (has, wants) = (state.frames.len(), Budget::Cheap.frames(declared.frames));
                    if has < wants as usize {
                        let what = format!("has {has} of {wants} {} frames", state.name);
                        short.push((item.key().to_string(), part.name.clone(), what));
                    }
                }
            }
        }
        short
    }

    /// The stub data parts of the items of `kind`, a line each
    /// ([`crate::data_parts::stubs`]).
    fn stub_parts_of(
        &self,
        catalog: &KindCatalog,
        kind: &polywright_core::kind::KindDef,
    ) -> Vec<String> {
        let items = self.model().backend().load_items(&kind.id);
        let items = items.unwrap_or_default().into_iter();
        let live = items.filter(|item| item.tombstone.is_none());
        let root = &self.project.root;
        live.flat_map(|item| crate::data_parts::stubs(catalog, root, &item))
            .collect()
    }

    /// What the project's panels leave uncovered, with `covers` the jobs
    /// each covers.
    pub(crate) fn panel_gaps(&self, record: Option<&CreationRecord>) -> Vec<String> {
        self.reviewed(record).0
    }

    /// What the project's panels leave uncovered, and of that what goes
    /// back to the designer: the jobs no panel was planned for
    /// ([`unplanned`]).
    fn reviewed(&self, record: Option<&CreationRecord>) -> (Vec<String>, Vec<String>) {
        let covers = self
            .store
            .load_jobs()
            .ok()
            .flatten()
            .unwrap_or_default()
            .covers;
        let specs: Vec<(PanelSpec, String)> = panel::read_panels(&self.project.root)
            .into_iter()
            .filter_map(|(_, read)| {
                read.ok().and_then(|file| {
                    let text = panel::to_text(&file);
                    panel_spec::yaml::parse_panel(&text)
                        .ok()
                        .map(|spec| (spec, text))
                })
            })
            .collect();
        let subjects = self.subjects(record);
        (
            gaps(&subjects, &specs, &covers),
            unplanned(&subjects, &covers),
        )
    }

    /// Keep which jobs each panel in `covers` covers with the project's
    /// jobs, once they were worked out.
    pub(crate) fn note_covers(&self, covers: &BTreeMap<String, Vec<String>>) {
        let Some(mut jobs) = self.store.load_jobs().ok().flatten() else {
            return;
        };
        if covers.is_empty() {
            return;
        }
        jobs.covers
            .extend(covers.iter().map(|(id, jobs)| (id.clone(), jobs.clone())));
        if let Err(error) = self.store.save_jobs(&jobs) {
            self.store_failed(&error);
        }
    }

    /// Review what the panels leave uncovered: send the jobs no panel was
    /// planned for back to the designer once, then report what is left.
    pub(crate) fn review_gaps(self: &Arc<Self>, home: &ConversationId, record: &CreationRecord) {
        let panels_failed = matches!(
            record.step(CreationStep::Panels).map(|known| &known.state),
            Some(StepState::Failed(_))
        );
        if panels_failed && record.gap_rounds == 0 {
            self.progress(CreationStep::GapReview, StepState::Skipped, None);
            return self.spawn(Box::new(|service| service.advance_setup()));
        }
        let (found, back) = self.reviewed(Some(record));
        if found.is_empty() {
            let detail = Some(NO_GAPS.to_string());
            self.progress(CreationStep::GapReview, StepState::Done, detail);
            return self.spawn(Box::new(|service| service.advance_setup()));
        }
        if record.gap_rounds == 0 && !back.is_empty() {
            self.change_record(&mut |record| record.gap_rounds = 1);
            let detail = format!(
                "Sending {} back to the panel designer",
                plural_gaps(back.len())
            );
            self.progress(CreationStep::GapReview, StepState::Running, Some(detail));
            let request = format!(
                "{}\n\n{GAPS_BACK}\n- {}",
                panels_request(record),
                back.join("\n- ")
            );
            {
                let mut state = self.state();
                conversation(&mut state, home).generation = Some(Generation {
                    designer: Designer::Waiting(request),
                });
            }
            return self.advance_designer(home.clone());
        }
        let detail = format!("{} left", plural_gaps(found.len()));
        self.progress(CreationStep::GapReview, StepState::Done, Some(detail));
        self.gap_notice(home, &found);
        self.spawn(Box::new(|service| service.advance_setup()));
    }

    /// Say in `home` what the panels still leave uncovered.
    fn gap_notice(&self, home: &ConversationId, found: &[String]) {
        let (absent, found): (Vec<&String>, Vec<&String>) = found
            .iter()
            .partition(|line| line.contains(crate::references::NOT_THERE));
        let (unmade, uncovered): (Vec<&String>, Vec<&String>) =
            found.into_iter().partition(|line| line.contains(NOT_MADE));
        let listed = |lines: &[&String]| {
            let lines: Vec<&str> = lines.iter().map(|line| line.as_str()).collect();
            lines.join("\n- ")
        };
        let mut parts = Vec::new();
        if !uncovered.is_empty() {
            parts.push(format!(
                "The panels still leave these uncovered: ask the Project Agent for a panel for \
                 any of them.\n- {}",
                listed(&uncovered)
            ));
        }
        if !unmade.is_empty() {
            parts.push(format!(
                "Not made yet, each with the button in its panel that makes it:\n- {}",
                listed(&unmade)
            ));
        }
        if !absent.is_empty() {
            parts.push(format!(
                "The project's code names files that aren't there, so it can't load them, each \
                 with its fix:\n- {}",
                listed(&absent)
            ));
        }
        let text = parts.join("\n\n");
        let mut state = self.state();
        let conversation = conversation(&mut state, home);
        let tone = NoticeTone::Warning;
        self.post(
            home,
            conversation,
            Role::System,
            MessageContent::Notice { text, tone },
        );
    }

    /// Offer to update the panels when the project has gained kinds or
    /// agents since its jobs were worked out and it was last offered:
    /// once, in the Project Agent conversation open, never while it is
    /// being set up.
    pub(crate) fn offer_panel_update(&self) {
        let setting_up = self
            .creation_record()
            .is_some_and(|record| !record.finished);
        let Some(jobs) = self.store.load_jobs().ok().flatten() else {
            return;
        };
        let now = self.seen();
        let added = jobs.offered.added_in(&now);
        let mut offer = self
            .panel_offer
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if setting_up || added.is_empty() || offer.asked.is_some() || offer.designer.is_some() {
            return;
        }
        let mut state = self.state();
        let Some(home) = state.current.clone() else {
            return;
        };
        let conversation = conversation(&mut state, &home);
        if conversation.kind != ConversationKind::ProjectAgent {
            return;
        }
        let question = offer_question(&added);
        offer.asked = Some((question.id.clone(), now));
        self.post(
            &home,
            conversation,
            Role::Agent,
            MessageContent::Question(question),
        );
    }

    /// Whether `question` is the offer to update the panels.
    pub(crate) fn offers_panels(&self, question: &QuestionId) -> bool {
        let offer = self
            .panel_offer
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        offer
            .asked
            .as_ref()
            .is_some_and(|(asked, _)| asked == question)
    }

    /// The user answered the offer to update the panels: either way it is
    /// not made again for what it named; yes works the jobs out again.
    pub(crate) fn panel_offer_answered(
        self: &Arc<Self>,
        id: &ConversationId,
        question: &Question,
        answer: &Answer,
        choice: &str,
    ) {
        let asked = self
            .panel_offer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .asked
            .take();
        let seen = asked.map(|(_, seen)| seen).unwrap_or_default();
        let mut jobs = self.store.load_jobs().ok().flatten().unwrap_or_default();
        jobs.offered = jobs.offered.with(&seen);
        if let Err(error) = self.store.save_jobs(&jobs) {
            self.store_failed(&error);
        }
        let yes = *answer == Answer::Option(0);
        let status = match yes {
            true => DecisionStatus::Accepted,
            false => DecisionStatus::Rejected,
        };
        self.decided(id, question, choice, status);
        if !yes {
            return;
        }
        let args = setup_args(
            &self.catalog.job_deriver.id,
            "Work out the project's jobs again",
            JOBS_TASK_TEXT.to_string(),
        );
        let context = vec![
            ("slice".to_string(), String::new()),
            ("kinds".to_string(), self.kinds_input()),
            ("workflow".to_string(), self.workflow_input()),
        ];
        let definition = self.catalog.job_deriver.clone();
        if let Err(problem) = self.launch_in(id, REFRESH_JOBS, args, definition, context) {
            self.warn(format!("The panels couldn't be updated: {problem}"));
        }
    }

    /// The job deriver updating the panels ended: keep the jobs, and have
    /// the panel designer plan for what is new.
    pub(crate) fn jobs_refreshed(self: &Arc<Self>, task: &TaskRecord) {
        let derived = answer::<JobsDerived>(task).filter(|derived| !derived.jobs.is_empty());
        let (Some(derived), Some(home)) = (derived, task.conversation.clone()) else {
            return self.warn(
                "The panels weren't updated: the job deriver didn't hand back the project's \
                 jobs."
                    .to_string(),
            );
        };
        let old = self.store.load_jobs().ok().flatten().unwrap_or_default();
        let added = old.seen.added_in(&self.seen());
        let jobs = Jobs {
            offered: old.offered,
            covers: old.covers,
            ..Jobs::derived(derived, self.seen())
        };
        if let Err(error) = self.store.save_jobs(&jobs) {
            self.store_failed(&error);
        }
        let added = crate::panels::join(&added.iter().map(String::as_str).collect::<Vec<_>>());
        let args = setup_args(
            PANEL_DESIGNER,
            "Update the panels",
            format!(
                "Update the workspace's panels for what the project gained since they were \
                 planned: {added}. Plan from `jobs`: a panel for each job that needs one and no \
                 panel covers yet, adding to the panels there are."
            ),
        );
        match self.begin_task(&home, "setup-refresh-panels", args, None) {
            Ok(task) => {
                let mut offer = self
                    .panel_offer
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                offer.designer = task;
            }
            Err(problem) => self.warn(format!("The panels couldn't be updated: {problem}")),
        }
    }

    /// A task ended: when it was the panel designer updating the panels,
    /// review what they still leave uncovered and say so.
    pub(crate) fn refresh_finished(&self, record: &TaskRecord) {
        let mut offer = self
            .panel_offer
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if offer.designer.as_ref() != Some(&record.id) {
            return;
        }
        offer.designer = None;
        drop(offer);
        let found = self.panel_gaps(None);
        if let (false, Some(home)) = (found.is_empty(), record.conversation.as_ref()) {
            self.gap_notice(home, &found);
        }
    }
}

/// "1 gap", "3 gaps".
pub(crate) fn plural_gaps(count: usize) -> String {
    match count {
        1 => "1 gap".to_string(),
        count => format!("{count} gaps"),
    }
}

#[cfg(test)]
mod tests;
