//! Re-partitioning a graph's review stages at dispatch, by what is
//! connected.
//!
//! [`super::expand`] orders a review stage's models with the maker of the
//! reviewed stage's declared head last. The head may not be what runs: with
//! no provider connected that serves it, Leviath falls through the author's
//! list, and the review could land on the author's actual maker.
//! [`repartition`] reads the catalog at dispatch: the author's **effective
//! head** ([`effective_head`]) is the first model of its list a configured
//! provider serves, and the review list is re-ordered by that model's maker.
//! A review list the user changed (trimmed, reordered, replaced) is no
//! review role list any more, and is left exactly as saved.

use serde_json::{Value, json};

use super::{Role, StageRole, table};
use crate::capability::ModelInfo;
use crate::capability::resolve::{Catalog, StageNeed, bare_id, place};
use crate::specialist::stage_models;

/// A review stage that still runs on its author's family once
/// re-partitioned: only that family is connected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SameFamily {
    /// The review stage.
    pub review: String,
    /// The stage whose work it reviews.
    pub author: String,
    /// The maker both run on.
    pub family: String,
}

impl SameFamily {
    /// What the user is told, once per task.
    pub fn notice(&self) -> String {
        format!(
            "Review of {} runs on the same model family as its author ({}): only that family \
             is connected. Connect another provider for an independent review.",
            self.author, self.family
        )
    }
}

/// The model a list of `names` (bare, best first) effectively runs on: the
/// first that a configured model in `catalog` serves and that runs `need`
/// (what it reads, writes, and whether it browses), as the catalog entry on
/// the provider the user's order puts first. `None` when none is served.
pub fn effective_head<'a>(
    names: &[String],
    need: &StageNeed,
    catalog: &Catalog<'a>,
) -> Option<&'a ModelInfo> {
    let content = need.content();
    let roles = table();
    names.iter().find_map(|name| {
        let name = roles.canonical(name);
        catalog
            .models
            .iter()
            .filter(|model| model.configured && bare_id(&model.model) == name)
            .filter(|model| need.runs_on(model, &content))
            .min_by_key(|model| place(catalog.order, &model.provider))
    })
}

/// The maker of the catalog entry `model`.
fn family(model: &ModelInfo) -> String {
    table().maker_of_route(&model.provider, &model.model)
}

/// The bare names the stage `name` of `graph` lists, when it has one.
fn listed(graph: &Value, name: &str) -> Option<Vec<String>> {
    stage_models(graph)
        .into_iter()
        .find(|stage| stage.stage == name)
        .map(|stage| stage.models)
}

/// The need of the stage `name`: the one `needs` gives, else a text stage's.
fn need_of(needs: &[StageNeed], name: &str) -> StageNeed {
    needs
        .iter()
        .find(|need| need.stage == name)
        .cloned()
        .unwrap_or_else(|| StageNeed {
            stage: name.to_string(),
            ..StageNeed::default()
        })
}

/// Re-partition each review stage of `graph` that `roles` names by the
/// maker its author effectively runs on in `catalog`.
///
/// For each `StageRole { role: Review, reviews: Some(author) }` whose
/// review still lists the review role's models (as they stand, or as a
/// partition of them: [`super::Roles::is_role_list`]), the review's
/// `model.models` become the review list with the maker of the author's
/// [`effective_head`] last. A review list the user changed is left as it
/// is, as is a review whose author no configured provider serves. `needs`
/// describe the stages (a stage they leave out works in text).
///
/// Returns each review that still runs on its author's family, so the user
/// can be told only that family is connected.
pub fn repartition(
    graph: &mut Value,
    roles: &[StageRole],
    needs: &[StageNeed],
    catalog: &Catalog<'_>,
) -> Vec<SameFamily> {
    let table = table();
    let mut same = Vec::new();
    for role in roles.iter().filter(|role| role.role == Role::Review) {
        let Some(author) = role.reviews.as_deref() else {
            continue;
        };
        let Some(written) = listed(graph, author) else {
            continue;
        };
        let Some(head) = effective_head(&written, &need_of(needs, author), catalog) else {
            continue;
        };
        let author_family = family(head);
        let Some(current) = listed(graph, &role.stage) else {
            continue;
        };
        if table.is_role_list(&current) != Some(Role::Review) {
            continue;
        }
        let names: Vec<String> = table
            .reviewer_list(Some(&author_family))
            .iter()
            .map(|model| model.id.clone())
            .collect();
        let need = need_of(needs, &role.stage);
        let runs = effective_head(&names, &need, catalog).map(family);
        if runs.as_deref() == Some(author_family.as_str()) {
            same.push(SameFamily {
                review: role.stage.clone(),
                author: author.to_string(),
                family: author_family.clone(),
            });
        }
        let entries: Vec<Value> = names.iter().map(|name| json!({"model": name})).collect();
        let stages = graph["stages"].as_array_mut().into_iter().flatten();
        for stage in stages.filter(|stage| stage["name"] == role.stage.as_str()) {
            stage["model"]["models"] = Value::Array(entries.clone());
        }
    }
    same
}

#[cfg(test)]
mod tests;
