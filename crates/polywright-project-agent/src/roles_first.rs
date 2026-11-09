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
//! the agent's `model_reason`). Any other list is
//! a problem the creator is sent back to fix. A media stage keeps the models
//! it names: only fallbacks ([`crate::fallbacks`]) and purpose fitness apply
//! to it. Only the creator's designs are held to this: a model the user
//! picks on an agent's page is the user asking for it, and a saved agent
//! runs on what it names.

use polywright_core::capability::resolve::{StageNeed, bare_id};
use polywright_core::capability::roles::{self, StageRole};
use polywright_core::specialist::stage_models;
use serde_json::Value;

/// What [`check`] found of a design's models.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Verdict {
    /// Each text stage whose models are no role list, in words for the
    /// creator to fix.
    pub(crate) problems: Vec<String>,
    /// Each stage that keeps a model the user asked for, in words for
    /// `model_reason`.
    pub(crate) reasons: Vec<String>,
}

/// Whether `asked` (what the user asked the agent to be for) names the
/// model `name`, by its bare name, in any case.
fn asked_for(asked: &str, name: &str) -> bool {
    asked
        .to_ascii_lowercase()
        .contains(&bare_id(name).to_ascii_lowercase())
}

/// `graph`'s stages, each described by `needs`, against the role lists: the
/// stages `roles` names carried a `model_role`, and the user `asked` for
/// the agent in those words.
pub(crate) fn check(
    graph: &Value,
    needs: &[StageNeed],
    stage_roles: &[StageRole],
    asked: &str,
) -> Verdict {
    check_with(roles::table(), graph, needs, stage_roles, asked)
}

/// [`check`] against the role lists of `table`.
fn check_with(
    table: &roles::Roles,
    graph: &Value,
    needs: &[StageNeed],
    stage_roles: &[StageRole],
    asked: &str,
) -> Verdict {
    let mut verdict = Verdict::default();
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
        if rest == table.names(roles::Role::Chat) {
            verdict.problems.push(format!(
                "{} names the chat list, which is for the Project Agent's own conversation \
                 only; give the stage a `model_role` ({}) instead.",
                stage.stage,
                roles::Role::STAGE.map(roles::Role::word).join("/"),
            ));
            continue;
        }
        verdict.problems.push(format!(
            "Text stages carry a `model_role` ({}) or name exactly one of the role lists; {} \
             names {}.",
            roles::Role::STAGE.map(roles::Role::word).join("/"),
            stage.stage,
            stage.models.join(", ")
        ));
    }
    verdict
}

#[cfg(test)]
mod tests;
