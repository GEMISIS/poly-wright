//! Expanding a graph's stage roles into Leviath's model lists.
//!
//! A graph PolyWright writes names a `model_role` per stage (and `reviews` on
//! a review stage) instead of a `models` list. [`expand`] fills each stage's
//! `model.models` from the role table and removes the two keys, which
//! Leviath's `ModelChoice` and stage reject.

use serde_json::{Value, json};
use thiserror::Error;

use super::{Role, StageRole, table};

/// Why a graph's roles could not be expanded.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ExpandError {
    /// A stage names a role and also lists its own models.
    #[error("stage `{0}` names a role and lists models; give it one or the other")]
    Both(String),
    /// A review stage does not say which stage it reviews.
    #[error("review stage `{0}` must name the stage it reviews in `reviews`")]
    NoReviewed(String),
    /// A review stage names a stage the graph does not have.
    #[error("stage `{stage}` reviews `{reviewed}`, which is not a stage of the graph")]
    UnknownReviewed {
        /// The review stage.
        stage: String,
        /// The stage it names.
        reviewed: String,
    },
    /// A stage uses `role`, the spelling before `model_role`; the creator's
    /// workflow stages use `role` for something else.
    #[error("stage `{0}` has a `role` key; a stage's model role is `model_role`")]
    OldRoleKey(String),
    /// A review stage reviews itself.
    #[error("review stage `{0}` reviews itself; name the stage whose work it judges")]
    SelfReview(String),
    /// A stage's `model` is not an object.
    #[error("stage `{stage}` has a `model` that is {found}, not an object")]
    BadModelShape {
        /// The stage.
        stage: String,
        /// What its `model` is.
        found: String,
    },
    /// A stage's `reviews` is not a stage name.
    #[error("stage `{stage}` has `reviews` {found}, not a stage name")]
    BadReviews {
        /// The stage.
        stage: String,
        /// What its `reviews` is.
        found: String,
    },
    /// A stage names a role that does not exist.
    #[error("stage `{stage}` names the role `{role}`; the roles are {known}")]
    UnknownRole {
        /// The stage.
        stage: String,
        /// The word it names.
        role: String,
        /// The roles there are.
        known: String,
    },
    /// A stage names the chat role, which is the Project Agent's own.
    #[error(
        "stage `{0}` names the role `chat`, which is for the Project Agent's own conversation \
         only, never an agent stage"
    )]
    ChatRole(String),
}

impl ExpandError {
    /// The stage it is about.
    pub fn stage(&self) -> &str {
        match self {
            Self::Both(stage)
            | Self::NoReviewed(stage)
            | Self::OldRoleKey(stage)
            | Self::SelfReview(stage)
            | Self::ChatRole(stage)
            | Self::UnknownReviewed { stage, .. }
            | Self::BadModelShape { stage, .. }
            | Self::BadReviews { stage, .. }
            | Self::UnknownRole { stage, .. } => stage,
        }
    }
}

/// The name of `stage`.
fn name_of(stage: &Value) -> String {
    stage["name"].as_str().unwrap_or_default().to_string()
}

/// The first model `stage` lists, bare.
fn head_of(stage: &Value) -> Option<&str> {
    stage["model"]["models"][0]["model"].as_str()
}

/// `stage`'s role and the stage it reviews, when it names a role.
fn declared(stage: &Value) -> Result<Option<(Role, Option<String>)>, ExpandError> {
    let name = name_of(stage);
    if stage.get("role").is_some() {
        return Err(ExpandError::OldRoleKey(name));
    }
    let Some(word) = stage.get("model_role") else {
        return Ok(None);
    };
    let word = word
        .as_str()
        .map_or_else(|| word.to_string(), str::to_string);
    if Role::parse(&word) == Some(Role::Chat) {
        return Err(ExpandError::ChatRole(name));
    }
    let role = Role::parse(&word).ok_or_else(|| ExpandError::UnknownRole {
        stage: name.clone(),
        role: word,
        known: Role::ALL
            .into_iter()
            .filter(|role| *role != Role::Chat)
            .map(Role::word)
            .collect::<Vec<_>>()
            .join(", "),
    })?;
    let model = &stage["model"];
    if !model.is_null() && !model.is_object() {
        return Err(ExpandError::BadModelShape {
            stage: name,
            found: model.to_string(),
        });
    }
    if model.get("models").is_some() {
        return Err(ExpandError::Both(name));
    }
    let reviews = match stage.get("reviews") {
        None => None,
        Some(Value::String(reviewed)) if *reviewed == name => {
            return Err(ExpandError::SelfReview(name));
        }
        Some(Value::String(reviewed)) => Some(reviewed.clone()),
        Some(other) => {
            return Err(ExpandError::BadReviews {
                stage: name,
                found: other.to_string(),
            });
        }
    };
    Ok(Some((role, reviews)))
}

/// The models of the review stage `stage` of `stages`: the review list, with
/// the maker of the first model of the stage it reviews after the others.
fn reviewers(
    stages: &[Value],
    stage: &Value,
    reviewed: Option<&str>,
) -> Result<Vec<Value>, ExpandError> {
    let reviewed = reviewed.ok_or_else(|| ExpandError::NoReviewed(name_of(stage)))?;
    let author = stages
        .iter()
        .find(|other| other["name"] == reviewed)
        .ok_or_else(|| ExpandError::UnknownReviewed {
            stage: name_of(stage),
            reviewed: reviewed.to_string(),
        })?;
    let roles = table();
    let family = head_of(author).and_then(|head| roles.family_of(head));
    Ok(roles
        .reviewer_list(family)
        .iter()
        .map(|model| json!({"model": model.id}))
        .collect())
}

/// Fill every stage of `graph` that names a `model_role` with its models, and
/// say which role each one has.
///
/// A stage's `models` become the role's bare names, best first; a review
/// stage's become the review list with the maker of the reviewed stage's
/// first model after the others. Reviews are filled after every other
/// stage, so a review reads its author's list wherever the author stands;
/// a review of a review reads that one as it stands. Stages without a
/// `model_role` are left as they are.
///
/// # Errors
///
/// A stage that names a role and lists models, a role word that is not one,
/// the old `role` key, a `model` or `reviews` of the wrong shape, a review
/// that names no stage, itself, or one the graph does not have.
pub fn expand(graph: &mut Value) -> Result<Vec<StageRole>, ExpandError> {
    let Some(stages) = graph.get_mut("stages").and_then(Value::as_array_mut) else {
        return Ok(Vec::new());
    };
    let mut wanted = Vec::new();
    for stage in stages.iter() {
        wanted.push(declared(stage)?);
    }
    for review in [false, true] {
        for (index, want) in wanted.iter().enumerate() {
            let Some((role, reviews)) = want else {
                continue;
            };
            if (*role == Role::Review) != review {
                continue;
            }
            let entries = if review {
                reviewers(stages, &stages[index], reviews.as_deref())?
            } else {
                table().entries(*role)
            };
            let stage = &mut stages[index];
            stage["model"]["models"] = Value::Array(entries);
            stage.as_object_mut().into_iter().for_each(|object| {
                object.remove("model_role");
                object.remove("reviews");
            });
        }
    }
    Ok(wanted
        .into_iter()
        .zip(stages.iter())
        .filter_map(|(want, stage)| {
            want.map(|(role, reviews)| StageRole {
                stage: name_of(stage),
                role,
                reviews,
            })
        })
        .collect())
}

#[cfg(test)]
mod tests;
