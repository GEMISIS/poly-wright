//! PolyWright's role lists first: the text stages of the agents it designs
//! run on them.
//!
//! A text stage (one that makes no media) runs on the ranked list of a
//! role (defined, open, review, design, vision, fast; [`roles`]): the
//! agent creator writes `"model_role"` on the stage and PolyWright expands
//! it ([`roles::expand`]). Live run 9's agent creator saved its Godot
//! Developer on claude-sonnet-5 and gpt-5.4 ("strong code models"), a list
//! of its own that no provider order or review partition knows.
//!
//! [`check`] holds a design to it: a text stage is fine when it carried a
//! `model_role`, when its list is one of the role lists as it stands or as
//! a reviewer partition ([`roles::Roles::is_role_list`]), or when it names
//! a model the user asked for by name in what the agent is for (recorded in
//! the agent's `model_reason`). Any other list is replaced by a role's: the
//! first listed model's home role (the first stage role whose list holds
//! it), `defined` when no list does, and `review` for a stage named like a
//! review whose reviewed stage the graph shows
//! ([`roles::reviewed_by_graph`]). The live setup run of 2026-11-10 lost
//! three of six agents to two mechanical slips the creator's prompt already
//! warns against; its Sprite Artist listed claude-opus-5.5 on a text stage,
//! was refused for it and dropped. A strong model repeats the slip, so a
//! retry loop is the wrong tool: PolyWright maps the list to a role and
//! says so in `model_reason`. A media stage keeps the models it names: only
//! fallbacks ([`crate::fallbacks`]) and purpose fitness apply to it. Only
//! the creator's designs are held to this: a model the user picks on an
//! agent's page is the user asking for it, and a saved agent runs on what
//! it names.

use polywright_core::capability::resolve::{StageNeed, bare_id};
use polywright_core::capability::roles::{self, Role, StageRole};
use polywright_core::specialist::stage_models;
use serde_json::{Value, json};

/// What [`check`] found of a design's models.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Verdict {
    /// What PolyWright could not make of the stages' roles, in words for
    /// the creator to fix.
    pub(crate) problems: Vec<String>,
    /// Each stage that keeps a model the user asked for, or was given a
    /// role for the models it listed, in words for `model_reason`.
    pub(crate) reasons: Vec<String>,
}

/// The words a stage named like a review has in its name.
const REVIEW_WORDS: [&str; 4] = ["review", "verify", "check", "critique"];

/// Whether `asked` (what the user asked the agent to be for) names the
/// model `name`, by its bare name, in any case.
fn asked_for(asked: &str, name: &str) -> bool {
    asked
        .to_ascii_lowercase()
        .contains(&bare_id(name).to_ascii_lowercase())
}

/// `graph`'s stages, each described by `needs`, against the role lists: the
/// stages `stage_roles` names carried a `model_role`, and the user `asked`
/// for the agent in those words. A text stage on a list of its own is given
/// a role, its models the role's, and `stage_roles` gains it.
pub(crate) fn check(
    graph: &mut Value,
    needs: &[StageNeed],
    stage_roles: &mut Vec<StageRole>,
    asked: &str,
) -> Verdict {
    check_with(roles::table(), graph, needs, stage_roles, asked)
}

/// The role a text stage named `stage` of `graph`, which listed `models`,
/// runs as instead, and the stage it reviews; `text` says which stages are
/// text stages.
fn role_for(
    table: &roles::Roles,
    graph: &Value,
    (stage, models): (&str, &[String]),
    text: &dyn Fn(&Value) -> bool,
) -> (Role, Option<String>) {
    let home = models
        .first()
        .and_then(|first| {
            let id = table.canonical(bare_id(first));
            Role::STAGE
                .into_iter()
                .find(|role| table.names(*role).iter().any(|named| named == id))
        })
        .unwrap_or(Role::Defined);
    let lower = stage.to_ascii_lowercase();
    let reviewing = home == Role::Review || REVIEW_WORDS.iter().any(|word| lower.contains(word));
    match (reviewing, roles::reviewed_by_graph(graph, stage, text)) {
        (true, Some(reviewed)) => (Role::Review, Some(reviewed)),
        _ if home == Role::Review => (Role::Defined, None),
        _ => (home, None),
    }
}

/// [`check`] against the role lists of `table`.
fn check_with(
    table: &roles::Roles,
    graph: &mut Value,
    needs: &[StageNeed],
    stage_roles: &mut Vec<StageRole>,
    asked: &str,
) -> Verdict {
    let mut verdict = Verdict::default();
    let text = |stage: &Value| {
        needs
            .iter()
            .find(|need| stage["name"] == need.stage.as_str())
            .is_none_or(|need| need.writes.is_empty())
    };
    let mut given = Vec::new();
    for stage in stage_models(graph) {
        let (named, rest): (Vec<String>, Vec<String>) = stage
            .models
            .iter()
            .cloned()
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
        let carried = stage_roles.iter().any(|role| role.stage == stage.stage);
        let fine = !need.writes.is_empty()
            || carried
            || !named.is_empty()
            || rest.is_empty()
            || table.is_role_list(&rest).is_some();
        if fine {
            continue;
        }
        let (role, reviews) = role_for(table, graph, (&stage.stage, &stage.models), &text);
        given.push((stage, role, reviews));
    }
    for (stage, role, reviews) in &given {
        let mark = |found: &mut Value| {
            found["model_role"] = json!(role.word());
            if let Some(reviewed) = reviews {
                found["reviews"] = json!(reviewed);
            }
            found["model"]
                .as_object_mut()
                .into_iter()
                .for_each(|model| drop(model.remove("models")));
        };
        graph["stages"]
            .as_array_mut()
            .into_iter()
            .flatten()
            .filter(|found| found["name"] == stage.stage.as_str())
            .for_each(mark);
        let reviewing = reviews
            .as_ref()
            .map(|reviewed| format!(", reviewing the {reviewed} stage"))
            .unwrap_or_default();
        verdict.reasons.push(format!(
            "PolyWright gave the {} stage the {} role{reviewing}: it named {} rather than a role.",
            stage.stage,
            role.word(),
            stage.models.join(", ")
        ));
    }
    // Only the stages just given a role still name one: the design's own
    // were expanded before its repairs.
    match roles::expand(graph) {
        Ok(expanded) => {
            for role in expanded {
                stage_roles.retain(|kept| kept.stage != role.stage);
                stage_roles.push(role);
            }
        }
        Err(error) => verdict.problems.push(format!("{error}.")),
    }
    verdict
}

#[cfg(test)]
mod tests;
