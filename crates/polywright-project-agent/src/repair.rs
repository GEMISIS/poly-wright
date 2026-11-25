//! Repairing an agent creator's design in code, before anything is checked
//! or shown: what a model writes loosely is made exact here, so a design
//! never fails on what PolyWright can work out itself.
//!
//! - **Region shapes** ([`region_shapes`]): a history or window region
//!   written flat (`"kind": "compact_history", "source": "files"`) is folded
//!   into the kind table Leviath reads.
//! - **Kind regions** ([`kind_regions`]): each kind the agent consumes
//!   whose slots take media gets a region named after it, taking those
//!   types, which is where a dispatch puts its items' files
//!   ([`crate::items::region_for`]).
//! - **Stage needs** ([`stage_needs`]): what each stage reads (the types
//!   of the regions it sees) and writes (what its output routes and
//!   declares), which the resolver picks its model by.
//! - **Media stages** ([`media_stages`]): a stage that makes media prompts
//!   its model from the `brief` alone, hides every input PolyWright
//!   declares, and is entered only through a gated edge, so a planning stage
//!   that failed never renders from nothing.
//! - **Routes by kind** ([`route_by_kind`]): media stages for different
//!   kinds designed one after another branch from their planning stage by
//!   the task instead, so a task for one kind never makes another's: each
//!   stage's kind is the one its declaration names.
//! - **Purposes** ([`declared_purposes`]): what each stage's output is for,
//!   as the design declares it in its `stages` ([`stage_problems`] holds
//!   each declaration to what the graph makes), which the resolver picks
//!   its model by. An agent saved before stages were declared keeps the
//!   purposes its saved needs give its types ([`stage_needs_for`]); nothing
//!   is read from a stage's words.

use leviath_core::mime::MimeRegistry;
use polywright_core::capability::overlaps;
use polywright_core::capability::resolve::StageNeed;
use polywright_core::kind::KindCatalog;
use polywright_core::specialist::{ProjectSpecialist, needs_a_model};
use serde_json::Value;

mod needs;

/// The strings of `value`'s array, or none.
fn strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

/// Push `item` onto `list` unless it is there.
pub(crate) fn push_new(list: &mut Vec<String>, item: String) {
    if !list.contains(&item) {
        list.push(item);
    }
}

/// Whether `stage`'s model is given the region `name`: one it does not
/// hide, and, when its prompt is made of named regions (`prompt_regions`,
/// as a media stage's is of its brief), one of those. A media model's
/// prompt is only those regions, so the rest are nothing it reads.
fn shown(stage: &Value, name: &str) -> bool {
    let prompted = strings(stage.get("prompt_regions"));
    !strings(stage.get("hide")).iter().any(|hide| hide == name)
        && (prompted.is_empty() || prompted.iter().any(|region| region == name))
}

/// What each stage of `graph` needs its model to handle beyond text: the
/// media types of the regions it is given ([`shown`]: its own layout's or
/// the graph's, less what it hides, only its prompt's when it names them,
/// and none of one that takes whatever comes, [`needs::catch_all`]), and of
/// what it routes and declares as output.
pub(crate) fn stage_needs(graph: &Value, registry: &MimeRegistry) -> Vec<StageNeed> {
    let media = |pattern: &str| needs_a_model(pattern, registry);
    let stages = graph["stages"].as_array().into_iter().flatten();
    stages
        .map(|stage| {
            let layout = match stage["layout"]["regions"].is_array() {
                true => &stage["layout"],
                false => &graph["layout"],
            };
            let output_targets: Vec<(&str, &str)> = stage["output_routing"]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(mime, region)| region.as_str().map(|region| (mime.as_str(), region)))
                .collect();
            let mut reads = Vec::new();
            let seen = layout["regions"].as_array().into_iter().flatten();
            for region in seen.filter(|region| {
                region["name"].as_str().is_none_or(|name| {
                    shown(stage, name)
                        && !output_targets.iter().any(|(mime, target)| {
                            *target == name
                                && strings(region.get("accepts"))
                                    .iter()
                                    .any(|accepts| overlaps(mime, accepts))
                        })
                })
            }) {
                for pattern in needs::region_media(region, registry) {
                    push_new(&mut reads, pattern);
                }
            }
            let mut writes = Vec::new();
            let routed = stage["output_routing"].as_object().into_iter().flatten();
            for (pattern, _) in routed {
                if media(pattern) {
                    push_new(&mut writes, pattern.clone());
                }
            }
            let declared = stage["output"]["artifacts"]
                .as_array()
                .into_iter()
                .flatten();
            for artifact in declared {
                let pattern = artifact["mime_type"].as_str().unwrap_or_default();
                if media(pattern) {
                    push_new(&mut writes, pattern.to_string());
                }
            }
            // `submit_output` is a model tool call too. Excluding it made a
            // text-only final stage look tool-free, so routing could pin a
            // model that cannot make the call needed to finish the run.
            let tools = !strings(stage.get("tools")).is_empty();
            StageNeed {
                purpose: None,
                stage: stage["name"].as_str().unwrap_or_default().to_string(),
                reads,
                writes,
                tools,
                clarity: Default::default(),
            }
        })
        .collect()
}

/// A focus in words for `specialist` when it has none and consumes kinds:
/// an agent saved before focus existed works on its kinds' items, so its
/// focus is those kinds, by name and description from `catalog`, then what
/// it was originally made for (the first sentence of its description).
/// Plain text, never paths, on one line and capped
/// ([`crate::focus::one_line`]), and the same every time. `None` when it
/// has a focus of its own, or consumes no kind.
pub(crate) fn derived_focus(
    specialist: &ProjectSpecialist,
    catalog: &KindCatalog,
) -> Option<String> {
    if specialist.focus.is_some() || specialist.consumes.is_empty() {
        return None;
    }
    let kinds: Vec<String> = specialist
        .consumes
        .iter()
        .map(|named| {
            let def = catalog.get(named.kind.as_str());
            let name = def.map_or(named.kind.as_str(), |def| def.name.as_str());
            let name = match &named.slot {
                Some(slot) => format!("{name}'s {slot}"),
                None => name.to_string(),
            };
            let about = def.map(|def| def.description.trim().trim_end_matches('.'));
            match about.filter(|about| !about.is_empty()) {
                Some(about) => format!("{name} ({about})"),
                None => name,
            }
        })
        .collect();
    let centre = format!("Its work centres on the project's {}.", kinds.join(", "));
    let made_for = crate::focus::first_sentence(&specialist.description);
    let text = match made_for.is_empty() {
        true => centre,
        false => format!("{centre} Originally made for: {made_for}."),
    };
    crate::focus::one_line(&text)
}

#[cfg(test)]
pub(crate) mod tests;
