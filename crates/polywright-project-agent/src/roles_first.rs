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
//! [`check`] holds a design to it: a text stage is fine when it carries a
//! `model_role`, when its list is one of the role lists as it stands or as
//! a reviewer partition ([`roles::Roles::is_role_list`]), or when it names
//! a model the user asked for by name in what the agent is for (recorded in
//! the agent's `model_reason`). Any other list gives way to a `model_role`:
//! `review` when the stage says in `reviews` which stage it judges, else the
//! first listed model's home role (the first stage role whose list holds
//! it), `open` for a model only the review list holds, and `defined` when no
//! list holds it. A stage's name never makes it a review: a stage called
//! `verify-and-fix` that edits code is no judge of another's work.
//!
//! The live setup run of 2026-11-10 lost three of six agents to two
//! mechanical slips the creator's prompt already warns against; its Sprite
//! Artist listed claude-opus-5.5 on a text stage, was refused for it and
//! dropped. A strong model repeats the slip, so a retry loop is the wrong
//! tool: PolyWright gives the stage a role and says so in `model_reason`.
//! The role is only written here; the one expansion that follows
//! ([`roles::expand_noting`]) fills every stage, checks every review and
//! infers what a review that names nothing judges, on the same graph.
//!
//! A media stage keeps the models it names: only fallbacks
//! ([`crate::fallbacks`]) and purpose fitness apply to it. Only the
//! creator's designs are held to this: a model the user picks on an
//! agent's page is the user asking for it, and a saved agent runs on what
//! it names.

use polywright_core::capability::resolve::{StageNeed, bare_id};
use polywright_core::capability::roles::{self, Role};
use polywright_core::specialist::stage_models;
use serde_json::{Value, json};

/// What [`check`] did to a design's models, in words for `model_reason`:
/// each stage that keeps a model the user asked for, and each given a role
/// for the models it listed.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Verdict {
    /// The sentences, in stage order.
    pub(crate) reasons: Vec<String>,
}

/// Whether `asked` (what the user asked the agent to be for) names the
/// model `name`, by its bare name, in any case.
fn asked_for(asked: &str, name: &str) -> bool {
    asked
        .to_ascii_lowercase()
        .contains(&bare_id(name).to_ascii_lowercase())
}

/// Give each text stage of `graph` (described by `needs`) that lists models
/// of its own a `model_role` in their place, for [`roles::expand_noting`] to
/// fill; the user `asked` for the agent in those words.
pub(crate) fn check(graph: &mut Value, needs: &[StageNeed], asked: &str) -> Verdict {
    check_with(roles::table(), graph, needs, asked)
}

/// The role a text stage that listed `models` runs as instead: `review`
/// when it names the stage it `reviews`, else its first model's home role
/// in `table`, `open` for a model only the review list holds.
fn role_for(table: &roles::Roles, models: &[String], reviews: bool) -> Role {
    if reviews {
        return Role::Review;
    }
    let home = models.first().and_then(|first| {
        let id = table.canonical(bare_id(first));
        Role::STAGE
            .into_iter()
            .find(|role| table.names(*role).iter().any(|named| named == id))
    });
    match home {
        Some(Role::Review) => Role::Open,
        Some(role) => role,
        None => Role::Defined,
    }
}

/// [`check`] against the role lists of `table`.
fn check_with(
    table: &roles::Roles,
    graph: &mut Value,
    needs: &[StageNeed],
    asked: &str,
) -> Verdict {
    let mut verdict = Verdict::default();
    let written = graph["stages"].as_array().map_or(&[][..], Vec::as_slice);
    let mut given = Vec::new();
    for (stage, value) in stage_models(graph).into_iter().zip(written) {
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
        let fine = !need.writes.is_empty()
            || value.get("model_role").is_some()
            || !named.is_empty()
            || rest.is_empty()
            || table.is_role_list(&rest).is_some();
        if fine {
            continue;
        }
        let reviews = value
            .get("reviews")
            .map(|reviewed| match reviewed.as_str() {
                Some(name) => name.to_string(),
                None => reviewed.to_string(),
            });
        let role = role_for(table, &stage.models, reviews.is_some());
        given.push((stage, role, reviews));
    }
    for (stage, role, reviews) in given {
        graph["stages"]
            .as_array_mut()
            .into_iter()
            .flatten()
            .filter(|found| found["name"] == stage.stage.as_str())
            .for_each(|found| {
                found["model_role"] = json!(role.word());
                found["model"]
                    .as_object_mut()
                    .into_iter()
                    .for_each(|model| drop(model.remove("models")));
            });
        let reviewing = reviews
            .map(|reviewed| format!(", reviewing the {reviewed} stage"))
            .unwrap_or_default();
        verdict.reasons.push(format!(
            "PolyWright gave the {} stage the {} role{reviewing}: it named {} rather than a role.",
            stage.stage,
            role.word(),
            stage.models.join(", ")
        ));
    }
    verdict
}

#[cfg(test)]
mod tests;
