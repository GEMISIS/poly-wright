//! Expanding a graph's stage roles into Leviath's model lists.
//!
//! A graph PolyWright writes names a `model_role` per stage (and `reviews` on
//! a review stage) instead of a `models` list. [`expand`] fills each stage's
//! `model.models` from the role table and removes the two keys, which
//! Leviath's `ModelChoice` and stage reject.
//!
//! A review stage that names no stage in `reviews` has one inferred
//! ([`reviewed_by_graph`]): the one stage whose edge leads into it, else the
//! text stage just before it. The live setup run of 2026-11-10 lost three of
//! six agents to two mechanical slips the creator's prompt already warns
//! against; two of them, Composer and Sound Designer, were review stages
//! with no `reviews`, refused three times and dropped. The graph says what
//! the review follows, so PolyWright reads it there and refuses only when
//! it can't: the refusal then lists the stages there are.

use serde_json::{Value, json};
use thiserror::Error;

use super::{Role, StageRole, table};

/// Why a graph's roles could not be expanded.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ExpandError {
    /// A stage names a role and also lists its own models.
    #[error("stage `{0}` names a role and lists models; give it one or the other")]
    Both(String),
    /// A review stage does not say which stage it reviews, and the graph
    /// does not show one: no single stage leads into it and the stage before
    /// it is no text stage.
    #[error(
        "review stage `{stage}` must name the stage it reviews in `reviews`; the graph's stages \
         are {known}"
    )]
    NoReviewed {
        /// The review stage.
        stage: String,
        /// The graph's stage names, for the author to pick from.
        known: String,
    },
    /// A review stage names a stage the graph does not have.
    #[error(
        "stage `{stage}` reviews `{reviewed}`, which is not a stage of the graph; its stages \
         are {known}"
    )]
    UnknownReviewed {
        /// The review stage.
        stage: String,
        /// The stage it names.
        reviewed: String,
        /// The graph's stage names, for the author to pick from.
        known: String,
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
            | Self::NoReviewed { stage, .. }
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
    let parsed = Role::parse(&word);
    if parsed == Some(Role::Chat) {
        return Err(ExpandError::ChatRole(name));
    }
    let role = parsed.ok_or_else(|| ExpandError::UnknownRole {
        stage: name.clone(),
        role: word,
        known: Role::STAGE
            .into_iter()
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

/// The names of `stages`, in order, as text for a refusal.
fn known(stages: &[Value]) -> String {
    stages
        .iter()
        .map(|stage| format!("`{}`", name_of(stage)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Whether `stage`, before expanding, is a text stage: it names a role, or
/// lists no models. A stage that lists its own models may make media.
fn declared_text(stage: &Value) -> bool {
    stage.get("model_role").is_some()
        || stage["model"]["models"]
            .as_array()
            .is_none_or(Vec::is_empty)
}

/// The stage the review stage `review` of `graph` reviews when it names
/// none: the one stage with an edge into it (an `error` or `dead_end` edge
/// aside), else the stage just before it when `text` says that one is a
/// text stage and it does not review `review` itself. None when the graph
/// shows neither.
pub fn reviewed_by_graph(
    graph: &Value,
    review: &str,
    text: &dyn Fn(&Value) -> bool,
) -> Option<String> {
    let stages = graph["stages"].as_array().map_or(&[][..], Vec::as_slice);
    let candidate = |stage: &Value| {
        let name = stage["name"].as_str().unwrap_or_default();
        name != review && stage["reviews"] != review
    };
    let mut sources: Vec<&str> = graph["edges"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|edge| edge["to"] == review)
        .filter(|edge| !matches!(edge["when"].as_str(), Some("error" | "dead_end")))
        .filter_map(|edge| edge["from"].as_str())
        .filter(|from| {
            stages
                .iter()
                .any(|stage| stage["name"] == *from && candidate(stage))
        })
        .collect();
    sources.sort_unstable();
    sources.dedup();
    if let [source] = sources.as_slice() {
        return Some((*source).to_string());
    }
    let at = stages.iter().position(|stage| stage["name"] == review)?;
    let before = &stages[at.checked_sub(1)?];
    (candidate(before) && text(before)).then(|| name_of(before))
}

/// The models of the review stage `stage` of `stages`: the review list, with
/// the maker of the first model of the stage it reviews after the others.
fn reviewers(
    stages: &[Value],
    stage: &Value,
    reviewed: Option<&str>,
) -> Result<Vec<Value>, ExpandError> {
    let reviewed = reviewed.ok_or_else(|| ExpandError::NoReviewed {
        stage: name_of(stage),
        known: known(stages),
    })?;
    let author = stages
        .iter()
        .find(|other| other["name"] == reviewed)
        .ok_or_else(|| ExpandError::UnknownReviewed {
            stage: name_of(stage),
            reviewed: reviewed.to_string(),
            known: known(stages),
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
/// say which role each one has. [`expand_noting`] also says which reviews
/// PolyWright inferred.
///
/// A stage's `models` become the role's bare names, best first; a review
/// stage's become the review list with the maker of the reviewed stage's
/// first model after the others. Reviews are filled after every other
/// stage, so a review reads its author's list wherever the author stands;
/// a review of a review reads that one as it stands. A review that names no
/// stage reviews the one the graph shows ([`reviewed_by_graph`]). Stages
/// without a `model_role` are left as they are.
///
/// # Errors
///
/// A stage that names a role and lists models, a role word that is not one,
/// the old `role` key, a `model` or `reviews` of the wrong shape, a review
/// that names itself or a stage the graph does not have, or names none and
/// the graph shows none.
pub fn expand(graph: &mut Value) -> Result<Vec<StageRole>, ExpandError> {
    expand_noting(graph).map(|(roles, _)| roles)
}

/// A review stage PolyWright gave a reviewed stage, and that stage:
/// (review, reviewed).
pub type Inferred = (String, String);

/// [`expand`], and each review stage PolyWright gave a reviewed stage
/// because it named none, as (review, reviewed), so the design can say so.
///
/// # Errors
///
/// As [`expand`].
pub fn expand_noting(graph: &mut Value) -> Result<(Vec<StageRole>, Vec<Inferred>), ExpandError> {
    let mut wanted = Vec::new();
    let mut inferred = Vec::new();
    for stage in graph["stages"].as_array().into_iter().flatten() {
        let mut want = declared(stage)?;
        if let Some((Role::Review, reviews @ None)) = &mut want {
            let review = name_of(stage);
            *reviews = reviewed_by_graph(graph, &review, &declared_text);
            if let Some(reviewed) = reviews {
                inferred.push((review, reviewed.clone()));
            }
        }
        wanted.push(want);
    }
    let Some(stages) = graph.get_mut("stages").and_then(Value::as_array_mut) else {
        return Ok((Vec::new(), inferred));
    };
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
    let roles = wanted
        .into_iter()
        .zip(stages.iter())
        .filter_map(|(want, stage)| {
            want.map(|(role, reviews)| StageRole {
                stage: name_of(stage),
                role,
                reviews,
            })
        })
        .collect();
    Ok((roles, inferred))
}

#[cfg(test)]
mod tests;
