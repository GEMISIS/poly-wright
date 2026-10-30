//! Meta's Muse models first: the agents PolyWright designs run on them.
//!
//! The owner's standing rule: every stage of an agent the agent creator
//! designs runs on a Muse model (Muse Spark for defined work, Muse Wonder
//! for open work, a Muse media model for media), and on another only where
//! no Muse model handles what the stage reads and makes, as Leviath's
//! catalog says of each model's types. Live run 9's agent creator saved its
//! Godot Developer on claude-sonnet-5 and gpt-5.4 ("strong code models"),
//! though code is Muse Spark's work, and gave its Sprite Artist's picture
//! stages gpt-image-1-mini behind muse-image-1.0.
//!
//! [`check`] holds a design to it: a stage that names another model where
//! a Muse one handles its types is a problem the creator is sent back to
//! fix (choosing Spark or Wonder by the stage's nature, which only it can
//! judge); a stage no Muse model handles keeps its models, and why is
//! recorded in the agent's `model_reason`, as is a model the user asked
//! for by name in what the agent is for. Only the creator's designs are
//! held to it: a model the user picks on an agent's page is the user
//! asking for it, and a saved agent runs on what it names.

use polywright_core::capability::resolve::{StageNeed, bare_id, is_muse};
use polywright_core::capability::{Fitness, ModelInfo, suits_all};
use polywright_core::specialist::stage_models;
use serde_json::Value;

/// Whether `name` names one of Meta's Muse models.
pub(crate) fn is_muse_name(name: &str) -> bool {
    bare_id(name).starts_with("muse-")
}

/// The Muse models of `models` that handle what `need`'s stage reads and
/// makes, by bare name, each once, in catalog order.
pub(crate) fn muse_handles(need: &StageNeed, models: &[ModelInfo]) -> Vec<String> {
    let content = need.content();
    let mut found: Vec<String> = Vec::new();
    let fits = models.iter().filter(|model| {
        is_muse(model)
            && need.runs_on(model, &content)
            && suits_all(model, &content) != Fitness::Unfit
    });
    for model in fits {
        let name = bare_id(&model.model).to_owned();
        if !found.contains(&name) {
            found.push(name);
        }
    }
    found
}

/// What [`check`] found of a design's models.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Verdict {
    /// Each stage that names another model where a Muse one fits, in words
    /// for the creator to fix.
    pub(crate) problems: Vec<String>,
    /// Each stage that keeps another model because no Muse model handles
    /// its types, in words for `model_reason`.
    pub(crate) reasons: Vec<String>,
}

/// The types `need`'s stage handles, in words: `image/png in, audio/* out`,
/// or `text` when it handles nothing beyond text.
fn types(need: &StageNeed) -> String {
    let mut said: Vec<String> = need.reads.iter().map(|mime| format!("{mime} in")).collect();
    said.extend(need.writes.iter().map(|mime| format!("{mime} out")));
    match said.is_empty() {
        true => "text".to_owned(),
        false => said.join(", "),
    }
}

/// Whether `asked` (what the user asked the agent to be for) names the
/// model `name`, by its bare name, in any case.
fn asked_for(asked: &str, name: &str) -> bool {
    asked
        .to_ascii_lowercase()
        .contains(&bare_id(name).to_ascii_lowercase())
}

/// `graph`'s stages, each described by `needs`, against the Muse rule over
/// the catalog's `models`, the user having `asked` for the agent in those
/// words.
pub(crate) fn check(
    graph: &Value,
    needs: &[StageNeed],
    (models, asked): (&[ModelInfo], &str),
) -> Verdict {
    let mut verdict = Verdict::default();
    for stage in stage_models(graph) {
        let (named, other): (Vec<&str>, Vec<&str>) = stage
            .models
            .iter()
            .map(String::as_str)
            .filter(|name| !is_muse_name(name))
            .partition(|name| asked_for(asked, name));
        if !named.is_empty() {
            verdict.reasons.push(format!(
                "PolyWright kept {} on the {} stage: you asked for it.",
                named.join(", "),
                stage.stage
            ));
        }
        let Some(need) = needs.iter().find(|need| need.stage == stage.stage) else {
            continue;
        };
        if other.is_empty() {
            continue;
        }
        let named = other.join(", ");
        let muse = muse_handles(need, models);
        let what = types(need);
        match (muse.is_empty(), need.text_only()) {
            (true, _) => verdict.reasons.push(format!(
                "PolyWright kept {named} on the {} stage: no Muse model handles its {what}.",
                stage.stage
            )),
            (false, true) => verdict.problems.push(format!(
                "Stage '{}' names {named}: PolyWright's agents run on Meta's Muse models, and \
                 Muse handles this stage's text. Name muse-spark-1.3 for defined work \
                 (building, writing code, implementing a plan, verifying, reporting) or \
                 muse-wonder-1.0 then muse-spark-1.3 for open work (investigating, clarifying, \
                 designing), and no other model.",
                stage.stage
            )),
            (false, false) => verdict.problems.push(format!(
                "Stage '{}' names {named}: {} handles its {what}, and PolyWright's agents run \
                 on Meta's Muse models where one fits. Name only Muse models there.",
                stage.stage,
                muse.join(", ")
            )),
        }
    }
    verdict
}

#[cfg(test)]
mod tests;
