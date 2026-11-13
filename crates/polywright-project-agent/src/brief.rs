//! Seeding the brief a media stage is gated on.
//!
//! A project agent that makes media often plans in one stage, writes a
//! brief region, and moves to the stage that makes the media only once the
//! brief is written (an edge gated on `require_region_updated`, or on
//! `require_regions`, the gate PolyWright's repairs add). When the planning
//! stage never writes it (cut off at its iteration limit, or ended by
//! Leviath's loop guard), the run fails with nothing made.
//!
//! So PolyWright drafts the brief itself from the task and the items it
//! hands, and sends it as the brief region's input: the planning stage
//! starts from it and may replace it. Each gated edge also gets a fallback
//! taken at the iteration limit, which Leviath takes with no gate, so a
//! planning stage that ends without writing still hands the media stage
//! PolyWright's draft.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use polywright_backend::tools::DispatchArgs;
use polywright_core::item::{ItemKey, ItemRecord};
use serde_json::{Value, json};

use crate::items::{NONE_LINKED, empty_links};
use crate::service::Service;

/// What the fallback edge tells the media stage.
const ON_SEED: &str = "The stage ended without writing its brief: the media stage runs on the \
                       brief PolyWright drafted from the task and its items.";

/// An edge into a media stage that waits for a region to be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Gated {
    /// The region the gate waits for.
    pub(crate) region: String,
    /// The stage the edge leaves.
    pub(crate) from: String,
    /// The media stage it enters.
    pub(crate) to: String,
}

/// Every edge of `graph` from one stage into another that is a media
/// stage, once for each region its gate requires (updated, or present).
/// A media stage is an output stage that makes files: it declares the
/// artifacts it hands back, or routes them. An output stage that only
/// reports is none: live run 10's Level Designer handed off to its report
/// once its checks were in its notes, and the notes, taken for a brief,
/// were seeded with PolyWright's draft, so every gate on them was met
/// before any stage wrote them.
pub(crate) fn gated(graph: &Value) -> Vec<Gated> {
    let filled = |value: &Value| {
        value.as_array().is_some_and(|list| !list.is_empty())
            || value.as_object().is_some_and(|map| !map.is_empty())
    };
    let output = |name: &str| {
        graph["stages"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|stage| {
                stage["name"] == name
                    && stage["mode"] == "output"
                    && (filled(&stage["output"]["artifacts"]) || filled(&stage["output_routing"]))
            })
    };
    graph["edges"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|edge| {
            let gate = &edge["gate"];
            let updated = gate["require_region_updated"].as_str().into_iter();
            let present = gate["require_regions"].as_array().into_iter().flatten();
            let regions = updated.chain(present.filter_map(Value::as_str));
            let ends = edge["from"].as_str().zip(edge["to"].as_str());
            let ends = ends.filter(|(from, to)| from != to && output(to));
            regions.filter_map(move |region| {
                let (from, to) = ends?;
                Some(Gated {
                    region: region.to_string(),
                    from: from.to_string(),
                    to: to.to_string(),
                })
            })
        })
        .collect()
}

/// Give each of `gated`'s stages that has no edge taken at its iteration
/// limit one into its media stage, so it ends on the seeded brief instead
/// of failing the run. Whether it added any.
pub(crate) fn fall_back(graph: &mut Value, gated: &[Gated]) -> bool {
    let mut added_any = false;
    for edge in gated {
        let limited = graph["edges"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|known| known["from"] == edge.from.as_str() && known["when"] == "max_iterations");
        if limited {
            continue;
        }
        let added = json!({
            "name": format!("{}_on_seed", edge.to),
            "from": edge.from,
            "to": edge.to,
            "when": "max_iterations",
            "hint": ON_SEED,
        });
        match graph.get_mut("edges").and_then(Value::as_array_mut) {
            Some(edges) => edges.push(added),
            None => graph["edges"] = json!([added]),
        }
        added_any = true;
    }
    added_any
}

/// One line about `item`: its kind and its name or title (or its id), then
/// each other field.
pub(crate) fn item_line(item: &ItemRecord) -> String {
    let named = ["name", "title"]
        .into_iter()
        .find_map(|field| Some((field, item.fields.get(field)?.as_str()?)));
    let mut line = match named {
        Some((_, label)) => format!("{} \"{label}\"", item.kind),
        None => format!("{} {}", item.kind, item.id.0),
    };
    for (field, value) in &item.fields {
        if named.is_some_and(|(used, _)| used == field) {
            continue;
        }
        let shown = value
            .as_str()
            .map_or_else(|| value.to_string(), str::to_string);
        let _ = write!(line, "; {field}: {shown}");
    }
    line
}

/// The brief PolyWright drafts: the task, what it is for (`item_lines`, one
/// per line) and what to keep to.
pub(crate) fn seed(task: &str, item_lines: &[String], constraints: &[String]) -> String {
    let mut text = task.trim().to_string();
    if !item_lines.is_empty() {
        text.push_str("\n\nWhat it is for:");
        for line in item_lines {
            text.push('\n');
            text.push_str(line);
        }
    }
    let kept: Vec<&str> = constraints
        .iter()
        .map(|constraint| constraint.trim())
        .filter(|constraint| !constraint.is_empty())
        .collect();
    if !kept.is_empty() {
        let _ = write!(text, "\n\nKeep to: {}", kept.join("; "));
    }
    text
}

impl Service {
    /// When `graph` gates a media stage on a region, send that region a
    /// brief drafted from `args` (unless `context` already sends it) and
    /// give the gated stages a fallback at their iteration limit.
    pub(crate) fn seed_briefs(
        &self,
        args: &DispatchArgs,
        graph: &mut Value,
        context: &mut Vec<(String, String)>,
    ) {
        let gated = gated(graph);
        if gated.is_empty() {
            return;
        }
        let lines = self.brief_lines(args);
        for edge in &gated {
            if context.iter().any(|(name, _)| *name == edge.region) {
                continue;
            }
            let text = seed(&args.task, &lines, &args.constraints);
            context.push((edge.region.clone(), text));
        }
        fall_back(graph, &gated);
    }

    /// A line for each item `args` hands or fills that has a record, and
    /// one for each of its links as it is: the item it links to, that the
    /// item linked has no record, or, for a link its kind has and it
    /// leaves empty, that none is linked.
    pub(crate) fn brief_lines(&self, args: &DispatchArgs) -> Vec<String> {
        let mut seen = BTreeSet::new();
        let keys = args
            .items
            .iter()
            .chain(&args.target)
            .filter_map(|text| ItemKey::parse(text).ok())
            .filter(|key| seen.insert(key.clone()))
            .collect::<Vec<_>>();
        let mut lines = Vec::new();
        let catalog = self.kinds().ok().map(|(catalog, _)| catalog);
        for key in keys {
            let Some(item) = self.item(&key).ok().flatten() else {
                continue;
            };
            lines.push(format!("- {}", item_line(&item)));
            for link in &item.refs {
                let linked = match self.item(&link.key()).ok().flatten() {
                    Some(linked) => item_line(&linked),
                    None => format!("{}, which has no record", link.key()),
                };
                lines.push(format!("  - its {}: {linked}", link.name));
            }
            for name in empty_links(catalog.as_ref(), &item) {
                lines.push(format!("  - its {name}: {NONE_LINKED}"));
            }
        }
        lines
    }
}

#[cfg(test)]
mod tests;
