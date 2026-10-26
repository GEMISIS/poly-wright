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
        let world = World::new(BTreeMap::new(), read_agents(work), read);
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
                 command's state (polywright__panel_block's agent_status and command blocks come \
                 fed); or make it plain text if it is a label.",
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
pub(super) fn fixed_index(pointer: &str) -> bool {
    pointer
        .split('/')
        .skip(1)
        .any(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
}
