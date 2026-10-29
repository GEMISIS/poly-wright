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

use std::collections::BTreeSet;

use leviath_core::mime::MimeRegistry;
use polywright_core::capability::lookup::{Answer, Query, find_models};
use polywright_core::capability::resolve::{Catalog, StageNeed, bare_id};
use polywright_core::capability::routing::UnfitMarks;
use polywright_core::capability::{Direction, Fitness, ModelInfo};
use serde_json::{Value, json};

use crate::designing::is_named;
use crate::muse_first::{is_muse_name, muse_handles};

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
/// id (`openai` for `openai/sora-2` on OpenRouter), else the provider.
fn maker(provider: &str, model: &str) -> String {
    match model.split_once('/') {
        Some((vendor, _)) => vendor.to_ascii_lowercase(),
        None => provider.to_ascii_lowercase(),
    }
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
        // A stage that names none is routed; one that spans makers has
        // somewhere to go; and one on Muse models where one makes what it
        // makes stays on Muse ([`crate::muse_first`]).
        let on_muse = names.iter().all(|name| is_muse_name(name))
            && !muse_handles(need, catalog.models).is_empty();
        if names.is_empty() || makers.len() > 1 || on_muse {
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

#[cfg(test)]
mod tests;
