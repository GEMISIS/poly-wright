//! Which Muse model a graph's text stages run on, settled in code as each
//! task launches, and the catalog kept from the last time Leviath was read.
//!
//! - **Open work on Muse Wonder** ([`deepen`]): always on, a stage marked open, or marked `by_task`
//!   in a task flagged ambiguous ([`Clarity`]), runs on Muse Wonder with
//!   Muse Spark behind it, when Muse Wonder is set up and can do the stage's
//!   work (tools, and room to browse). Otherwise it stays on Muse Spark,
//!   quietly. The markings are taken out of the graph first, since Leviath
//!   does not know them, and a model list never keeps a Muse Wonder an
//!   agent wrote itself ([`no_wonder`]): the code alone decides.
//! - **Muse spellings** ([`muse_names`]): `muse-wonder`, `meta/muse-spark`
//!   and the like, wherever an agent wrote them, become the one name
//!   PolyWright uses ([`bare_id`]), and a Meta-pinned Muse entry written by
//!   an earlier version becomes bare: the provider route is Leviath's.
//! - **The cached catalog** ([`Service::cached_snapshot`]): what Leviath
//!   reported the last time it was read, which a dispatch checks a saved
//!   agent's browsing stages against ([`Service::reroute_browsing`])
//!   without reading Leviath again.

use std::sync::{Arc, PoisonError};

use leviath_core::mime::MimeRegistry;
use polywright_backend::TurnRequest;
use polywright_core::ConversationId;
use polywright_core::capability::clarity::{self, Clarity};
use polywright_core::capability::resolve::{
    Catalog, MUSE_SPARK, MUSE_WONDER, Scope, StageNeed, StagePick, bare_id, reason, resolve,
};
use polywright_core::capability::{ModelInfo, can_browse};
use polywright_core::settings::UserSettings;
use polywright_core::specialist::{StageModels, stage_models};
use serde_json::{Value, json};

use crate::capabilities::Snapshot;
use crate::repair;
use crate::service::Service;

/// Every model list in `graph`'s stages.
fn model_lists(graph: &mut Value) -> impl Iterator<Item = &mut Vec<Value>> {
    graph
        .get_mut("stages")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
        .filter_map(|stage| {
            stage
                .get_mut("model")
                .and_then(|model| model.get_mut("models"))
                .and_then(Value::as_array_mut)
        })
}

/// Name every Muse text model a bare entry of `graph`'s model lists names
/// by its one name: a gateway's `meta/muse-…` id, or a short or
/// differently cased spelling, becomes [`MUSE_SPARK`] or [`MUSE_WONDER`].
/// An entry that names a provider keeps the id that provider takes.
/// Whether anything changed.
pub(crate) fn muse_names(graph: &mut Value) -> bool {
    let mut changed = false;
    let bare = model_lists(graph)
        .flatten()
        .filter(|entry| entry.get("provider").is_none());
    for entry in bare {
        let written = entry["model"].as_str().unwrap_or_default();
        let named = bare_id(written);
        if [MUSE_SPARK, MUSE_WONDER].contains(&named) && named != written {
            entry["model"] = json!(named);
            changed = true;
        }
    }
    for list in model_lists(graph) {
        changed |= unpin_meta(list);
    }
    changed
}

/// Make every Muse entry of `list` that pins Meta (`{"provider": "meta"}`,
/// written by earlier versions) bare, for Leviath's provider order to route,
/// and drop a repeat. Whether anything changed.
fn unpin_meta(list: &mut Vec<Value>) -> bool {
    let had = list.len();
    let mut kept: Vec<Value> = Vec::with_capacity(had);
    let mut changed = false;
    for mut entry in list.drain(..) {
        let id = bare_id(entry["model"].as_str().unwrap_or_default()).to_string();
        let pinned = entry.get("provider").and_then(Value::as_str) == Some("meta");
        if pinned && id.starts_with("muse-") {
            entry = json!({"model": id});
            changed = true;
        }
        if kept.contains(&entry) {
            changed = true;
        } else {
            kept.push(entry);
        }
    }
    *list = kept;
    changed
}

/// Take Muse Wonder out of every stage's model settings in `graph`,
/// wherever it is named (the `models` list, a single `model`, a compaction
/// or fallback model): whether a stage runs on it is decided in code
/// ([`deepen`]).
pub(crate) fn no_wonder(graph: &mut Value) {
    let stages = graph
        .get_mut("stages")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten();
    for model in stages.filter_map(|stage| stage.get_mut("model")) {
        scrub(model);
    }
}

/// Whether `value` is an entry, or a model table, that names Muse Wonder.
fn is_wonder(value: &Value) -> bool {
    value
        .get("model")
        .and_then(Value::as_str)
        .is_some_and(|id| bare_id(id) == MUSE_WONDER)
}

/// [`no_wonder`] for `value`, a stage's model settings or a part of them: a
/// table that names Muse Wonder names Muse Spark instead, an entry that
/// names it leaves its list, and a list it leaves empty names Muse Spark.
fn scrub(value: &mut Value) {
    if is_wonder(value) {
        value["model"] = json!(MUSE_SPARK);
    }
    match value {
        Value::Array(items) => {
            let had = items.len();
            items.retain(|item| !is_wonder(item));
            if items.is_empty() && had > 0 {
                items.push(json!({"model": MUSE_SPARK}));
            }
            items.iter_mut().for_each(scrub);
        }
        Value::Object(fields) => fields.values_mut().for_each(scrub),
        _ => {}
    }
}

/// Put Muse Wonder in front of Muse Spark on each text stage of `graph`
/// whose work runs as open (`marks`, for a task that is `ambiguous` or
/// not), when `catalog` has it set up for the stage's work. A stage whose
/// list does not start with Muse Spark (a media model, or one the user
/// chose) is left as it is. Returns why each stage moved, in words.
pub(crate) fn deepen(
    graph: &mut Value,
    marks: &[(String, Clarity)],
    ambiguous: bool,
    catalog: &Catalog<'_>,
) -> Vec<String> {
    let registry = MimeRegistry::builtin();
    let open = |stage: &str| {
        marks
            .iter()
            .any(|(name, clarity)| name == stage && clarity.open(ambiguous))
    };
    let mut said = Vec::new();
    let needs = repair::stage_needs(graph, &registry);
    for need in needs.into_iter().filter(|need| open(&need.stage)) {
        let need = StageNeed {
            clarity: Clarity::Open,
            ..need
        };
        let pick = resolve(&need, catalog, Scope::Agent);
        let wonder = pick
            .route()
            .is_some_and(|route| bare_id(&route.model) == MUSE_WONDER);
        if wonder && put_first(graph, &need.stage, &pick) {
            said.push(reason(&need, &pick));
        }
    }
    said
}

/// Put `pick`'s entries in front of `stage`'s model list in `graph`, when
/// the list starts with Muse Spark; whether it did.
fn put_first(graph: &mut Value, stage: &str, pick: &StagePick) -> bool {
    let mut stages = graph["stages"].as_array_mut().into_iter().flatten();
    let Some(found) = stages.find(|found| found["name"] == stage) else {
        return false;
    };
    let Some(models) = found["model"]["models"].as_array_mut() else {
        return false;
    };
    let spark = models
        .first()
        .is_some_and(|first| bare_id(first["model"].as_str().unwrap_or_default()) == MUSE_SPARK);
    if spark {
        let mut entries = pick.entries();
        entries.append(models);
        *models = entries;
    }
    spark
}

/// Whether the model `named` puts first for `need`'s stage is known, from
/// `models`, not to browse: every row of it set up lacks tools or room.
/// Not known (no row, or no model named) is not bad.
fn known_bad(need: &StageNeed, named: &[StageModels], models: &[ModelInfo]) -> bool {
    let first = named
        .iter()
        .find(|stage| stage.stage == need.stage)
        .and_then(|stage| stage.models.first());
    let Some(first) = first else {
        return false;
    };
    let rows: Vec<&ModelInfo> = models
        .iter()
        .filter(|model| model.configured && crate::designing::is_named(model, first))
        .collect();
    !rows.is_empty() && !rows.into_iter().any(can_browse)
}

impl Service {
    /// What Leviath reported the last time it was read, if it has been.
    pub(crate) fn cached_snapshot(&self) -> Option<Arc<Snapshot>> {
        self.known_models
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Keep `snapshot` as what Leviath reported last.
    pub(crate) fn keep_snapshot(&self, snapshot: &Snapshot) {
        *self
            .known_models
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(snapshot.clone()));
    }

    /// Move each of `needs`' browsing text stages whose first model is
    /// known, from the cached catalog, to lack tools or room to browse onto
    /// the resolver's pick, when it has one. With no catalog cached, or a
    /// model it doesn't know, the stage is left alone: nothing is read.
    pub(crate) fn reroute_browsing(&self, graph: &mut Value, needs: &[StageNeed]) {
        let Some(snapshot) = self.cached_snapshot() else {
            return;
        };
        let (models, providers, order) = &*snapshot;
        let catalog = Catalog {
            models,
            providers,
            order,
        };
        let named = stage_models(graph);
        let picks: Vec<(String, StagePick)> = needs
            .iter()
            .filter(|need| need.browses() && need.text_only())
            .filter(|need| known_bad(need, &named, models))
            .map(|need| (need.stage.clone(), resolve(need, &catalog, Scope::Agent)))
            .filter(|(_, pick)| pick.route().is_some())
            .collect();
        repair::apply_picks(graph, &picks);
    }

    /// Ready `graph` for Leviath as a task launches: its clarity markings
    /// taken out, Muse Wonder in front of Muse Spark on its open stages
    /// when it is available ([`deepen`], `ambiguous` for the task's
    /// flag), with every Muse model named bare, for Leviath to route.
    /// Returns why any stage runs on Muse Wonder. What the task runner
    /// offers is read once here; when it can't be read, nothing moves.
    pub(crate) fn launch_graph(&self, graph: &mut Value, ambiguous: bool) -> Vec<String> {
        let marks = clarity::take(graph);
        no_wonder(graph);
        let Ok((models, providers, order)) = self.snapshot() else {
            return Vec::new();
        };
        let catalog = Catalog {
            models: &models,
            providers: &providers,
            order: &order,
        };
        deepen(graph, &marks, ambiguous, &catalog)
    }

    /// Run the setup interview `id`'s turn `request` on the model chosen
    /// for the interview ([`Service::interview_model`]): its work is
    /// clarifying what the user wants. What the model reads is asked of
    /// that model.
    pub(crate) fn interview(&self, id: &ConversationId, request: &mut TurnRequest) {
        let model = self.interview_model(id, &self.user_settings());
        if model == request.model {
            return;
        }
        if !request.input_types.is_empty() {
            request.input_types = self.model_inputs(&model);
        }
        request.model = model;
    }

    /// The model the setup interview `id` runs on, chosen at its first turn
    /// and kept, so an interview never changes model part way through:
    /// Muse Wonder on Meta when the user keeps Muse Spark and Leviath (as last read, or read now when it hasn't
    /// been) has Muse Wonder set up on Meta, taking tools with room to
    /// browse. Otherwise the user's model, quietly.
    pub(crate) fn interview_model(&self, id: &ConversationId, settings: &UserSettings) -> String {
        if let Some(chosen) = self.state().interview_models.get(id) {
            return chosen.clone();
        }
        let deeper = bare_id(&settings.model) == MUSE_SPARK;
        let wonder = deeper
            && self.models_known().is_some_and(|snapshot| {
                snapshot.0.iter().any(|model| {
                    model.configured && bare_id(&model.model) == MUSE_WONDER && can_browse(model)
                })
            });
        let chosen = match wonder {
            true => MUSE_WONDER.to_string(),
            false => settings.model.clone(),
        };
        let mut state = self.state();
        state.interview_models.insert(id.clone(), chosen.clone());
        chosen
    }

    /// What Leviath reported last, or, when it hasn't been read yet, what
    /// it reports now; `None` when it can't be read.
    fn models_known(&self) -> Option<Arc<Snapshot>> {
        self.cached_snapshot()
            .or_else(|| self.snapshot().ok().map(Arc::new))
    }
}

#[cfg(test)]
mod tests;
