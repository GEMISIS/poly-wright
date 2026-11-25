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
//! Such a stage calls no tool but `submit_output`: its model is a media
//! generator, which takes no tool definitions (Lyria answers a stage that
//! names any with the text `<instrumental>` and no audio, since a stage
//! that routes nothing asks for no audio), so every other tool it names is
//! dropped, with its routing. A stage that already routes what it makes
//! has its tools dropped the same way. Every stage routed to
//! [`MADE_REGION`] runs at most [`MEDIA_ITERATIONS`] times: each one is a
//! paid generation.
//!
//! It runs on the creator's design and again on each dispatch, so an agent
//! saved before the rule makes its files the same way. Routing also makes
//! the stage a media stage for every later repair: prompted from its brief
//! ([`crate::repair::media_stages`]), and given a purpose.

use leviath_core::mime::MimeRegistry;
use panel_spec::contract::media::{AudioSpec, VideoSpec};
use polywright_backend::Parameters;
use polywright_backend::tools::DispatchArgs;
use polywright_core::capability::resolve::bare_id;
use polywright_core::capability::{ModelInfo, overlaps};
use polywright_core::item::ItemKey;
use polywright_core::kind::{Contract, KindCatalog, KindRef};
use polywright_core::specialist::stage_models;
use polywright_core::task::MADE_REGION;
use serde_json::{Map, Value, json};

use crate::designing::is_named;
use crate::repair::{media_types, push_new, stage_needs};
use crate::service::Service;

/// The share of the window [`MADE_REGION`] gets when PolyWright adds it.
const MADE_BUDGET: &str = "2%";

/// The model parameter Leviath's providers read a sound's or clip's length
/// from, in whole seconds.
pub(crate) const DURATION: &str = "duration";

/// Send each stage of `graph` that makes a sound or clip (its writes are
/// audio or video) the length `seconds`, as [`DURATION`] in its model's
/// `params.extra`, rounded up to a whole second (Leviath refuses a
/// fraction, and a provider asked for nothing runs at its own default,
/// which can be longer and cost more); the stages set. Only a stage whose
/// first model `takes` the parameter is sent it: a provider drops one its
/// model doesn't list (a music model on a gateway makes what it makes
/// whatever it is sent), so a stage whose model isn't known to take it is
/// sent nothing, and its brief states the length alone. A design never
/// bakes one in: it would be the same for every item.
pub(crate) fn set_length(
    graph: &mut Value,
    registry: &MimeRegistry,
    seconds: f64,
    takes: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let whole = seconds.ceil().max(1.0);
    let timed = |pattern: &String| pattern.starts_with("audio/") || pattern.starts_with("video/");
    let named = stage_models(graph);
    let makers: Vec<usize> = stage_needs(graph, registry)
        .iter()
        .enumerate()
        .filter(|(_, need)| need.writes.iter().any(timed))
        .map(|(at, _)| at)
        .filter(|at| {
            let first = named.get(*at).and_then(|stage| stage.models.first());
            first.is_some_and(|model| takes(model))
        })
        .collect();
    let mut set = Vec::new();
    for at in makers {
        let stage = &mut graph["stages"][at];
        stage["model"]["params"]["extra"][DURATION] = json!(whole);
        set.push(stage["name"].as_str().unwrap_or_default().to_string());
    }
    set
}

impl Service {
    /// Send the length the dispatch `args` makes its media at, when its
    /// target's part says one ([`Self::spec_length`]), to the stages of
    /// `graph` that make it on a model that takes it ([`set_length`]).
    pub(crate) fn send_length(&self, args: &DispatchArgs, graph: &mut Value) {
        self.length_to((args.target.as_deref(), args.slot.as_deref()), graph);
    }

    /// [`Service::send_length`] for a task filling the part `slot` of the
    /// item `target` (`kind/id`): the stages of `graph` it was sent to.
    pub(crate) fn length_to(
        &self,
        (target, slot): (Option<&str>, Option<&str>),
        graph: &mut Value,
    ) -> Vec<String> {
        let seconds = self.spec_length(target, slot);
        let (Some(seconds), Ok((_, registry))) = (seconds, self.kinds()) else {
            return Vec::new();
        };
        let known = self.model_parameters();
        let takes = |model: &str| {
            let listed = known.get(bare_id(model));
            listed.is_some_and(|listed| listed.iter().any(|name| name == DURATION))
        };
        set_length(graph, &registry, seconds, &takes)
    }

    /// The request parameters each model takes, by its bare name, where the
    /// backend lists them; none when it lists none or can't be read.
    fn model_parameters(&self) -> Parameters {
        let listed = self.runtime.block_on(self.backend.model_parameters());
        listed.unwrap_or_else(|error| {
            tracing::warn!(%error, "the models' parameters could not be read");
            Parameters::new()
        })
    }

    /// The length the part a task fills on `target` (`kind/id`) is made
    /// at: the item's `audio@1` or `video@1` spec's `seconds`, resolved as
    /// the item is saved (the part `slot`, else the first such part of its
    /// kind). `None` with no target, no such part, or no `seconds`.
    pub(crate) fn spec_length(&self, target: Option<&str>, slot: Option<&str>) -> Option<f64> {
        let target = ItemKey::parse(target?).ok()?;
        let (catalog, _) = self.kinds().ok()?;
        let fields = self
            .item(&target)
            .ok()
            .flatten()
            .map(|item| item.fields)
            .unwrap_or_default();
        let def = catalog.get(target.kind.as_str())?;
        let slot = crate::limits::timed_slot(def, slot)?;
        let spec = catalog
            .part_spec(target.kind.as_str(), &slot.name, &fields)
            .and_then(Result::ok)?;
        match spec.contract.contract {
            Contract::Audio => AudioSpec::of(&spec.spec).and_then(|audio| audio.seconds),
            _ => VideoSpec::of(&spec.spec).and_then(|video| video.seconds),
        }
    }
}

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
/// first declared model in `models` does) to [`MADE_REGION`], when it routes
/// nothing yet, dropping every tool it names but `submit_output`
/// ([`drop_tools`]); the stages routed.
pub(crate) fn route(graph: &mut Value, models: &[ModelInfo], wanted: &[String]) -> Vec<String> {
    let mut routed = Vec::new();
    let mut made: Vec<String> = Vec::new();
    let stages = graph.get_mut("stages").and_then(Value::as_array_mut);
    for stage in stages.into_iter().flatten() {
        let families = made_by(stage, models, wanted);
        if families.is_empty() {
            continue;
        }
        drop_tools(stage);
        let routes = stage.get("output_routing").and_then(Value::as_object);
        if routes.is_some_and(|routes| !routes.is_empty()) {
            cap_iterations(stage);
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
        cap_iterations(stage);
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

/// The most paid generations a stage routed to [`MADE_REGION`] runs.
pub(crate) const MEDIA_ITERATIONS: u64 = 2;

/// Hold `stage`, when it routes anything to [`MADE_REGION`], to
/// [`MEDIA_ITERATIONS`], unless it sets fewer: each iteration of a media
/// stage is a paid generation, and a model whose answer Leviath does not
/// recognise as its output would otherwise be asked again and again (live
/// setup 2026-11-10: ten iterations of about 17,500 tokens, then "never
/// called submit_output"; GEMISIS/leviath#1100 is Leviath's side).
fn cap_iterations(stage: &mut Value) {
    let routes = stage.get("output_routing").and_then(Value::as_object);
    let made = routes.is_some_and(|routes| routes.values().any(|to| to == MADE_REGION));
    let set = stage.get("max_iterations").and_then(Value::as_u64);
    if made && set.is_none_or(|set| set > MEDIA_ITERATIONS) {
        stage["max_iterations"] = json!(MEDIA_ITERATIONS);
    }
}

/// Drop every tool `stage` names but `submit_output`, with the routing of
/// their results and leave to block on them: a model that makes media calls
/// none, and Leviath sends a stage that names any as a tool call rather than
/// a request for the media.
fn drop_tools(stage: &mut Value) {
    let Some(tools) = stage.get_mut("tools").and_then(Value::as_array_mut) else {
        return;
    };
    let before = tools.len();
    tools.retain(|tool| tool == SUBMIT);
    if tools.len() == before {
        return;
    }
    stage.as_object_mut().into_iter().for_each(|stage| {
        stage.remove("tool_routing");
        stage.remove("allow_blocking_tools");
    });
}

/// Which of `wanted` the first model `stage` declares that `models` knows
/// makes.
fn made_by(stage: &Value, models: &[ModelInfo], wanted: &[String]) -> Vec<String> {
    let declared = stage["model"]["models"].as_array().into_iter().flatten();
    let named = declared.filter_map(|entry| {
        entry["model"]
            .as_str()
            .map(|model| polywright_core::capability::resolve::bare_id(model).to_string())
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
