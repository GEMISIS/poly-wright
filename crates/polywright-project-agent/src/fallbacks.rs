//! Fallbacks from another provider for a media stage.
//!
//! A stage that makes media runs its declared models in order: when the
//! first can't be reached, Leviath moves to the next. A stage whose models
//! all come from one provider has nowhere to go when that provider stops
//! serving them: the Campaign Video Maker named only `sora-2` and
//! `sora-2-pro`, OpenAI retired both, and its run failed with every route
//! `model-unavailable` while three connected Grok video models sat unused.
//!
//! So a media stage whose declared models are all one provider's gets the
//! best other connected makers for its purpose appended, as
//! [`find_models`] ranks them, at most [`MAX_FALLBACKS`]:
//!
//! - the creator's choices are never removed or reordered, only added to;
//! - a model marked unfit for the purpose ([`UnfitMarks`]) or known not to
//!   do it is never added;
//! - a stage whose models already span two providers is left as it is.
//!
//! It runs where a design is repaired ([`crate::designing`]) and where a
//! saved agent is made ready to run, so an agent designed before this
//! still gets its fallbacks on its next run, without being redesigned.
//!
//! [`dropped_unfit`] takes the models a run showed can't do a stage's
//! purpose out of the graph a dispatch runs (never the saved agent), when
//! the stage keeps another, so a retired model is not tried first again.
//!
//! [`dropped_short`] does the same for a model recorded as unable to make
//! as long a sound or clip as a part's spec asks, or as making a longer one
//! ([`polywright_core::capability::limits`]): it is passed over for that
//! run, and the next of the agent's own list that is set up runs first.

use std::collections::BTreeSet;

use leviath_core::mime::MimeRegistry;
use polywright_core::capability::limits::{self, Limits, Reach};
use polywright_core::capability::lookup::{Answer, Candidate, Query, find_models};
use polywright_core::capability::resolve::{Catalog, StageNeed, bare_id};
use polywright_core::capability::roles;
use polywright_core::capability::routing::UnfitMarks;
use polywright_core::capability::{Direction, Fitness, ModelInfo};
use polywright_core::task::PassedOver;
use serde_json::{Value, json};

use crate::designing::is_named;

/// How many fallbacks a stage gets at most.
pub(crate) const MAX_FALLBACKS: usize = 3;

/// The models `stage` (a graph stage) declares, as its list names them.
fn declared(stage: &Value) -> Vec<String> {
    polywright_core::specialist::stage_models(&json!({ "stages": [stage] }))
        .into_iter()
        .flat_map(|named| named.models)
        .collect()
}

/// Who makes `model` on `provider`: the vendor a gateway names before its
/// id (`openai` for `openai/sora-2` on OpenRouter), else the maker its name
/// says, else the provider ([`roles::Roles::maker_of_route`]).
fn maker(provider: &str, model: &str) -> String {
    roles::table().maker_of_route(provider, model)
}

/// The makers of the models `names` names in `models`.
fn makers_of(names: &[String], models: &[ModelInfo]) -> BTreeSet<String> {
    models
        .iter()
        .filter(|model| names.iter().any(|name| is_named(model, name)))
        .map(|model| maker(&model.provider, &model.model))
        .collect()
}

/// The stage of `graph` called `name`.
fn stage_mut<'a>(graph: &'a mut Value, name: &str) -> Option<&'a mut Value> {
    graph["stages"]
        .as_array_mut()?
        .iter_mut()
        .find(|stage| stage["name"] == name)
}

/// Append to each media stage of `graph` that `needs` describes, whose
/// declared models all come from one maker, the best connected models of
/// other makers for its purpose, as [`find_models`] ranks them over
/// `catalog`, passing over what `unfit` marks. Returns each stage changed,
/// with the models added.
pub(crate) fn media_fallbacks(
    graph: &mut Value,
    needs: &[StageNeed],
    catalog: &Catalog<'_>,
    unfit: &UnfitMarks,
    registry: &MimeRegistry,
) -> Vec<(String, Vec<String>)> {
    let mut added = Vec::new();
    for need in needs {
        let (Some(purpose), Some(mime)) = (need.purpose.as_deref(), need.writes.first()) else {
            continue;
        };
        let Some(stage) = stage_mut(graph, &need.stage) else {
            continue;
        };
        let names = declared(stage);
        let makers = makers_of(&names, catalog.models);
        // A stage that names none is routed, and one that spans makers has
        // somewhere to go.
        if names.is_empty() || makers.len() > 1 {
            continue;
        }
        let query = Query {
            mime: mime.clone(),
            direction: Direction::Write,
            purpose: Some(purpose.to_string()),
            needs_tools: false,
            family: None,
        };
        let Answer::Candidates { candidates, .. } =
            find_models(&query, catalog, &unfit.unfit, registry)
        else {
            continue;
        };
        let mut more: Vec<String> = Vec::new();
        for candidate in candidates {
            let usable = candidate.configured && candidate.fitness != Fitness::Unfit;
            let theirs = maker(&candidate.route.provider, &candidate.route.model);
            let named = names
                .iter()
                .chain(&more)
                .any(|name| bare_id(name) == candidate.name);
            if usable && !makers.contains(&theirs) && !named {
                more.push(candidate.name);
            }
        }
        more.truncate(MAX_FALLBACKS);
        if more.is_empty() {
            continue;
        }
        // The stage names models, so it has the list they are named in.
        let lists = stage["model"]["models"].as_array_mut().into_iter();
        lists.for_each(|list| list.extend(more.iter().map(|name| json!({ "model": name }))));
        added.push((need.stage.clone(), more));
    }
    added
}

/// Take out of each media stage of `graph` that `needs` describes the
/// models `unfit` marks unable to do its purpose, when the stage keeps one
/// that isn't. Returns each stage changed, with the models taken out.
pub(crate) fn dropped_unfit(
    graph: &mut Value,
    needs: &[StageNeed],
    unfit: &UnfitMarks,
) -> Vec<(String, Vec<String>)> {
    let mut dropped = Vec::new();
    for need in needs.iter().filter(|need| !need.writes.is_empty()) {
        let Some(purpose) = need.purpose.as_deref() else {
            continue;
        };
        let Some(list) =
            stage_mut(graph, &need.stage).and_then(|stage| stage["model"]["models"].as_array_mut())
        else {
            continue;
        };
        let marked = |entry: &Value| {
            entry["model"]
                .as_str()
                .is_some_and(|model| unfit.is_unfit(model, purpose))
        };
        let gone: Vec<String> = list
            .iter()
            .filter(|entry| marked(entry))
            .filter_map(|entry| entry["model"].as_str().map(str::to_string))
            .collect();
        if gone.is_empty() || gone.len() == list.len() {
            continue;
        }
        list.retain(|entry| !marked(entry));
        dropped.push((need.stage.clone(), gone));
    }
    dropped
}

/// The best models set up for `query`, as [`find_models`] ranks them over
/// the catalog, passing over what `unfit` marks, that `reaches` says can do
/// what is asked, at most [`MAX_FALLBACKS`]; none for a type no model
/// makes.
pub(crate) fn other_makers(
    query: &Query,
    (catalog, unfit, registry): (&Catalog<'_>, &UnfitMarks, &MimeRegistry),
    reaches: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let Answer::Candidates { candidates, .. } = find_models(query, catalog, &unfit.unfit, registry)
    else {
        return Vec::new();
    };
    let usable = |each: &&Candidate| each.configured && each.fitness != Fitness::Unfit;
    let usable = candidates.iter().filter(usable);
    let named = usable.filter(|each| reaches(&each.name));
    // A model set up on two providers is two candidates of one name.
    let mut found: Vec<String> = Vec::new();
    for each in named {
        if !found.contains(&each.name) {
            found.push(each.name.clone());
        }
    }
    found.truncate(MAX_FALLBACKS);
    found
}

/// `seconds` as the milliseconds a task's record keeps.
fn millis(seconds: f64) -> u64 {
    (seconds * 1000.0).round() as u64
}

/// Leave out of the stage `stage` of `graph` the models `limits` record as
/// unable to make `asked` seconds, as making less or as making more
/// ([`limits::reach`]). The rest of its list keeps its order, and the
/// first of it that is set up (one of `makers`) runs. When none of the
/// list is, the run goes to `others` instead, models set up for the
/// stage's purpose that reach it, appended to what is left. A stage with
/// no model known to miss it, or with nothing left to run it, is left as
/// it is. Returns what was done, as the task keeps it.
pub(crate) fn dropped_short(
    graph: &mut Value,
    stage: &str,
    (makers, limits, others): (&[ModelInfo], &Limits, &[String]),
    asked: f64,
) -> Option<PassedOver> {
    let list = stage_mut(graph, stage)?["model"]["models"].as_array_mut()?;
    let name = |entry: &Value| bare_id(entry["model"].as_str().unwrap_or_default()).to_string();
    let reach = |entry: &Value| limits::reach(limits, &name(entry), asked);
    let (mut gone, mut long) = (Vec::new(), Vec::new());
    for entry in list.iter() {
        match reach(entry) {
            Reach::Reaches => {}
            Reach::Short(most) => gone.push((name(entry), millis(most))),
            Reach::Long(least) => long.push((name(entry), millis(least))),
        }
    }
    let set_up = |entry: &&Value| {
        reach(entry).reaches()
            && makers
                .iter()
                .any(|maker| bare_id(&maker.model) == name(entry))
    };
    let first = list.iter().find(set_up).map(name);
    let started = first.clone().or_else(|| others.first().cloned());
    let missed = !gone.is_empty() || !long.is_empty();
    let started = started.filter(|_| missed)?;
    let extra = others.iter().filter(|_| first.is_none());
    list.retain(|entry| reach(entry).reaches());
    list.extend(extra.map(|model| json!({ "model": model })));
    let stage = stage.to_string();
    Some(PassedOver {
        stage,
        asked_ms: millis(asked),
        gone,
        long,
        started,
    })
}

#[cfg(test)]
mod tests;
