//! Routing what a stage's model makes to where PolyWright reads it back.
//!
//! An agent creator's design may make its media in a stage of its own and
//! end the run in a report stage after it, whose answer is text: the model
//! makes the file, the report names none, and the run hands nothing back,
//! so nothing lands. Each stage whose declared model makes a media type
//! the agent's produced kinds keep, and that routes none of what it makes,
//! has those types routed to [`MADE_REGION`], a pinned region taking them.
//! The parts held there are the run's outputs when its answer names no file
//! (the Leviath backend reads them with the run's result), and they land as
//! the agent's items ([`crate::outputs`]). An output stage so routed
//! declares them as its artifacts too, so Leviath hands them back as its
//! answer without a `submit_output` call.
//!
//! It runs on the creator's design and again on each dispatch, so an agent
//! saved before the rule makes its files the same way. Routing also makes
//! the stage a media stage for every later repair: prompted from its brief
//! ([`crate::repair::media_stages`]), and given a purpose.

use leviath_core::mime::MimeRegistry;
use polywright_core::capability::{ModelInfo, overlaps};
use polywright_core::kind::{KindCatalog, KindRef};
use polywright_core::task::MADE_REGION;
use serde_json::{Map, Value, json};

use crate::designing::is_named;
use crate::repair::{media_types, push_new, stage_needs};

/// The share of the window [`MADE_REGION`] gets when PolyWright adds it.
const MADE_BUDGET: &str = "2%";

/// The one tool a stage that makes media may name: an output stage's.
const SUBMIT: &str = "submit_output";

/// The media families the slots of `produces` keep (`image/*`), each once.
pub(crate) fn wanted(
    produces: &[KindRef],
    catalog: &KindCatalog,
    registry: &MimeRegistry,
) -> Vec<String> {
    let mut families = Vec::new();
    for kind in produces {
        for pattern in media_types(kind, catalog, registry) {
            push_new(&mut families, family(&pattern));
        }
    }
    families
}

/// The media families `graph`'s stages make: what they route and declare.
pub(crate) fn makes(graph: &Value, registry: &MimeRegistry) -> Vec<String> {
    let mut families = Vec::new();
    for need in stage_needs(graph, registry) {
        for pattern in &need.writes {
            push_new(&mut families, family(pattern));
        }
    }
    families
}

/// Route what each stage of `graph` that makes one of `wanted` (as its
/// first declared model in `models` does) to [`MADE_REGION`], when it calls
/// no tool and routes nothing yet; the stages routed.
pub(crate) fn route(graph: &mut Value, models: &[ModelInfo], wanted: &[String]) -> Vec<String> {
    let mut routed = Vec::new();
    let mut made: Vec<String> = Vec::new();
    let stages = graph.get_mut("stages").and_then(Value::as_array_mut);
    for stage in stages.into_iter().flatten() {
        let routes = stage.get("output_routing").and_then(Value::as_object);
        if routes.is_some_and(|routes| !routes.is_empty()) || calls_tools(stage) {
            continue;
        }
        let families = made_by(stage, models, wanted);
        if families.is_empty() {
            continue;
        }
        let table: Map<String, Value> = families
            .iter()
            .map(|family| (family.clone(), json!(MADE_REGION)))
            .collect();
        stage["output_routing"] = Value::Object(table);
        let declared = stage["output"]["artifacts"].as_array();
        if stage["mode"] == "output" && declared.is_none_or(Vec::is_empty) {
            stage["output"]["artifacts"] = artifacts(&families);
        }
        if let Some(layout) = stage.get_mut("layout") {
            made_region(layout, &families);
        }
        families
            .iter()
            .for_each(|family| push_new(&mut made, family.clone()));
        routed.push(stage["name"].as_str().unwrap_or_default().to_string());
    }
    if let Some(layout) = graph.get_mut("layout").filter(|_| !made.is_empty()) {
        made_region(layout, &made);
    }
    routed
}

/// Whether `stage` names a tool besides `submit_output`: a model that makes
/// media calls none.
fn calls_tools(stage: &Value) -> bool {
    let tools = stage["tools"].as_array().into_iter().flatten();
    tools.filter_map(Value::as_str).any(|tool| tool != SUBMIT)
}

/// Which of `wanted` the first model `stage` declares that `models` knows
/// makes.
fn made_by(stage: &Value, models: &[ModelInfo], wanted: &[String]) -> Vec<String> {
    let declared = stage["model"]["models"].as_array().into_iter().flatten();
    let named = declared.filter_map(|entry| {
        let model = entry["model"].as_str()?;
        Some(match entry["provider"].as_str() {
            Some(provider) => format!("{provider}/{model}"),
            None => model.to_string(),
        })
    });
    let known = named
        .filter_map(|name| models.iter().find(|model| is_named(model, &name)))
        .next();
    let Some(model) = known else {
        return Vec::new();
    };
    wanted
        .iter()
        .filter(|family| {
            let made = &model.output_types;
            made.iter().any(|output| overlaps(output, family))
        })
        .cloned()
        .collect()
}

/// The artifacts an output stage that makes `families` declares: one of
/// each, required.
fn artifacts(families: &[String]) -> Value {
    let declared: Vec<Value> = families
        .iter()
        .map(|family| {
            let name = family.split('/').next().unwrap_or_default();
            json!({
                "name": name,
                "mime_type": family,
                "required": true,
                "description": format!("The {name} this stage makes."),
            })
        })
        .collect();
    Value::Array(declared)
}

/// Give `layout` [`MADE_REGION`], taking `families`; widen what it takes
/// when it has it.
fn made_region(layout: &mut Value, families: &[String]) {
    let regions = layout.get_mut("regions").and_then(Value::as_array_mut);
    let Some(regions) = regions else {
        return;
    };
    match regions
        .iter_mut()
        .find(|region| region["name"] == MADE_REGION)
    {
        Some(region) => {
            let mut accepts: Vec<String> = region["accepts"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect();
            families
                .iter()
                .for_each(|family| push_new(&mut accepts, family.clone()));
            region["accepts"] = json!(accepts);
        }
        None => regions.push(json!({
            "name": MADE_REGION,
            "kind": "pinned",
            "budget": MADE_BUDGET,
            "volatility": "grows",
            "accepts": families,
            "description": "What this agent's media stages made, for PolyWright to land.",
        })),
    }
}

/// The family of `pattern`: `image/*` for `image/png`.
fn family(pattern: &str) -> String {
    let family = pattern.split('/').next().unwrap_or_default();
    format!("{family}/*")
}

#[cfg(test)]
mod tests;
