//! The smoke test's rules read from the panel's document alone, without
//! using it: missing agents, fixed picks beside a selection, static badges,
//! and the layout and command rules. Cheap enough to run on every edit a
//! builder makes ([`static_problems`]), as well as in every smoke run.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use pipeui_core::compile::Compiled;
use pipeui_core::diag::Report;
use pipeui_core::doc::{Element, Sink, Source, TransformEngine};
use pipeui_core::host::AssetReader;
use pipeui_core::pointer;
use serde_json::Value;

use super::areas::area_rules;
use super::templates::template_rules;
use super::{Rule, World, dedupe, layout_rules, problem, read_agents, reader, run_rules};

/// The rules [`super::smoke`] reads from the panel document `doc` alone, without
/// using it ([`statics`]): a badge nothing feeds, an agent the project
/// doesn't have, a picture drawn twice, a command started at once beside
/// another. Cheap enough for every edit's answer, so a builder sees them
/// while it builds: none of them reads an item, so the project's items are
/// never loaded, only the agents PolyWright left in the workspace `work`
/// and the files of `work` and the project at `project`. Nothing is found
/// in a document that doesn't compile.
pub(crate) fn static_problems(
    doc: &Value,
    assets: &dyn AssetReader,
    (work, project): (&Path, &Path),
) -> Report {
    let mut report = Report::new();
    let catalog = polywright_core::pipe_catalog::catalog();
    if let Ok(compiled) = pipeui_core::compile(doc, &catalog, assets) {
        let read = reader(Some(work.to_path_buf()), project.to_path_buf());
        let world =
            World::new(BTreeMap::new(), read_agents(work), read).with_docs(&[work, project]);
        statics(&compiled, &world, &mut report);
        dedupe(&mut report);
    }
    report
}

/// The rules read from the document alone: missing agents, fixed picks
/// beside a selection, and static badges.
pub(super) fn statics(compiled: &Compiled, world: &World, report: &mut Report) {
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
    area_rules(compiled, &elements, world, report);
    run_rules(compiled, world, report);
    template_rules(compiled, world, report);
    let fed: BTreeSet<&str> = compiled
        .edges
        .iter()
        .map(|edge| edge.to.node.as_str())
        .collect();
    let badges: BTreeSet<&str> = elements
        .iter()
        .filter(|(_, element)| element.kind == "badge")
        .filter_map(|(_, element)| element.id.as_deref())
        .collect();
    // The ports of each element something feeds, by element.
    let fed_ports: BTreeSet<(&str, &str)> = compiled
        .edges
        .iter()
        .map(|edge| (edge.to.node.as_str(), edge.to.port.as_str()))
        .collect();
    for (at, element) in &elements {
        let id = element.id.as_deref().unwrap_or_default();
        let starts_disabled = element.props.get("disabled") == Some(&Value::Bool(true));
        let enabled_by = ["disabled", "enabled"].map(|port| fed_ports.contains(&(id, port)));
        if element.kind == "button" && starts_disabled && !enabled_by.contains(&true) {
            report.error(problem(
                Rule::NeverEnabled,
                at,
                format!(
                    "{} starts disabled and nothing ever enables it: no one can press it",
                    element.id.as_deref().unwrap_or("a button")
                ),
                "Pipe what makes it pressable to its disabled (or enabled) port, such as a \
                 small transform that says whether an item is open; or drop its disabled prop.",
            ));
        }
        if element.kind == "badge" && !fed.contains(id) {
            let hint = match id.is_empty() {
                true => STATIC_BADGE.to_owned(),
                false => feed_badge(compiled, (&badges, element), world),
            };
            report.error(problem(
                Rule::StaticBadge,
                at,
                "a badge nothing feeds shows the same words forever".to_owned(),
                &hint,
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

/// How a badge with no id that nothing feeds is fed.
const STATIC_BADGE: &str = "Feed it a live status: an agent_status source's status, a \
    dispatch's state, or a command's state (polywright__panel_block's agent_status and command \
    blocks come fed); or make it plain text if it is a label.";

/// How the badge `badge`, one of the panel's `badges` (by id), which
/// nothing feeds, is fed in `compiled`, as the calls that do it, the
/// likeliest first. The agent it shows comes first: the one its id or its
/// words name, of the panel's agents or the project's (`world`), shown
/// from the panel's agent_status source for it when there is one, else
/// made its live status in its place with the agent_status block. Then an
/// agent_status source's status that feeds nothing yet, or a command's
/// state no badge shows; then, when it names no agent, the panel's other
/// agents. Plain text, for a label, is always a way, with its call, and
/// the first when nothing could feed it.
///
/// Section builders told only that the blocks "come fed" kept wiring
/// their badges by hand. A live run's builders were offered the panel's
/// first three agents by name, never the one their badge showed
/// (sprite-artist, after audio-composer, background-artist and
/// game-coder), and rebuilt it by hand until their turns ran out.
fn feed_badge(
    compiled: &Compiled,
    (badges, badge): (&BTreeSet<&str>, &Element),
    world: &World,
) -> String {
    let doc = &compiled.doc;
    let id = badge.id.as_deref().unwrap_or_default();
    let leaving = |node: &str, port: &str| -> Vec<String> {
        let edges = compiled.edges.iter();
        let ends = edges.filter(|e| e.from.node == node && e.from.port == port);
        ends.map(|edge| edge.to.node.clone()).collect()
    };
    let mut agents: BTreeSet<&str> = BTreeSet::new();
    // The panel's agent_status source for each agent, the first by id.
    let mut watching: BTreeMap<&str, &str> = BTreeMap::new();
    let mut idle = Vec::new();
    for (source_id, source) in &doc.sources {
        if let Source::Host(host) = source
            && host.kind == "agent_status"
        {
            let agent = host.config.get("agent").and_then(Value::as_str);
            agents.extend(agent);
            if let Some(agent) = agent {
                watching.entry(agent).or_insert(source_id.as_str());
            }
            if leaving(source_id, "status").is_empty() {
                idle.push(source_id.as_str());
            }
        }
    }
    for sink in doc.sinks.values() {
        if let Sink::Host(host) = sink
            && host.kind == "dispatch"
        {
            agents.extend(host.config.get("agent").and_then(Value::as_str));
        }
    }
    let project = world.agent_names();
    let everyone = agents
        .iter()
        .copied()
        .chain(project.iter().map(String::as_str));
    let named = shown_agents(badge, everyone);
    let shown = |command: &&String| {
        let ends = leaving(command, "state");
        !ends.iter().any(|end| badges.contains(end.as_str()))
    };
    let unshown: Vec<&String> = doc.commands.keys().filter(shown).take(2).collect();
    let connect = |from: String| {
        format!("polywright__panel_connect {{\"from\": \"{from}\", \"to\": \"{id}.value\"}}")
    };
    let block = |agent: &str| {
        format!(
            "make it {agent}'s live status in its place: polywright__panel_block {{\"block\": \
             \"agent_status\", \"replace\": \"{id}\", \"agent\": \"{agent}\"}}"
        )
    };
    let mut ways: Vec<String> = named
        .iter()
        .map(|agent| match watching.get(agent) {
            Some(source) => format!(
                "show {agent}'s live status on it, from {source}: {}",
                connect(format!("{source}.status"))
            ),
            None => block(agent),
        })
        .collect();
    let told: Vec<&str> = named
        .iter()
        .filter_map(|a| watching.get(a).copied())
        .collect();
    ways.extend(
        idle.iter()
            .filter(|source| !told.contains(source))
            .take(2)
            .map(|source| {
                format!(
                    "show {source}'s status on it: {}",
                    connect(format!("{source}.status"))
                )
            }),
    );
    ways.extend(unshown.iter().map(|command| {
        format!(
            "show {command}'s state on it: {}",
            connect(format!("{command}.state"))
        )
    }));
    if named.is_empty() {
        ways.extend(agents.iter().take(3).map(|agent| block(agent)));
    }
    let text = format!(
        "make it plain text if it is a label: polywright__panel_patch {{\"id\": \"{id}\", \
         \"set\": {{\"kind\": \"text\", \"level\": null}}}}"
    );
    match ways.is_empty() {
        true => format!(
            "Nothing in the panel has a status to show on it, and it names none of the \
             project's agents: {text}; or, if it shows an agent, {}.",
            block("<the agent it shows>")
        ),
        false => format!(
            "Feed it a live status, one of: {}; or {text}.",
            ways.join("; or ")
        ),
    }
}

/// Words too common in a badge's id or words to name an agent by.
const COMMON_WORDS: [&str; 6] = ["agent", "badge", "live", "state", "status", "the"];

/// The agents of `agents` that `badge` shows by its id or its words: those
/// that share the most words with them (sprite-artist for
/// `status-sprite-badge`, or for one that says "sprite-artist"), at most
/// two; none when it names none.
fn shown_agents<'a>(badge: &Element, agents: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let words = |text: &str| -> BTreeSet<String> {
        let parts = text.split(|c: char| !c.is_alphanumeric());
        let parts = parts.map(str::to_lowercase);
        parts
            .filter(|word| word.len() > 2 && !COMMON_WORDS.contains(&word.as_str()))
            .collect()
    };
    let said: BTreeSet<String> = [
        badge.id.as_deref(),
        badge.props.get("text").and_then(Value::as_str),
    ]
    .into_iter()
    .flatten()
    .flat_map(&words)
    .collect();
    let mut scored: Vec<(usize, &str)> = agents
        .collect::<BTreeSet<&str>>()
        .into_iter()
        .map(|agent| (words(agent).intersection(&said).count(), agent))
        .filter(|(shared, _)| *shared > 0)
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
    let best = scored.first().map(|(shared, _)| *shared);
    scored
        .into_iter()
        .take_while(|(shared, _)| Some(*shared) == best)
        .take(2)
        .map(|(_, agent)| agent)
        .collect()
}

/// Whether `pointer` names a fixed array index: `/items/0`, `/0/fields`.
pub(super) fn fixed_index(pointer: &str) -> bool {
    pointer
        .split('/')
        .skip(1)
        .any(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
}
