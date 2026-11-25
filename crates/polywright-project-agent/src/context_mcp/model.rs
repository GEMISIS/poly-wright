//! `check_model`: the kind design check, over MCP, for the model designer.
//!
//! The model designer's design stage calls it with the model it wrote
//! (`{"model": {"kinds": [...]}}`) and fixes what it says until it answers
//! ok; its output stage's validator calls it with the whole answer
//! (`{"submission": "<json>"}`), so a model handed back as approved holds to
//! every check PolyWright runs on a proposal's kinds
//! ([`crate::starting::model_problems`]): each part's contract and spec,
//! its links, its fields' schemas. A model handed back for revising is
//! taken as it is: PolyWright tells the user what the review found and goes
//! no further with it. A sound's or clip's length is held to `ceilings`,
//! the most the models connected were seen to make, which the model
//! designer's desk carries ([`crate::limits`]). A model that adds kinds to a project
//! that keeps some holds only the new ones, checked beside the project's,
//! which the desk carries too ([`model_problems_beside`]).

use polywright_backend::tools::{ModelDesigned, ModelVerdict, ProposedKind};
use polywright_core::capability::limits::{Ceiling, Ceilings, ceiling_of};
use polywright_core::kind::{KindDef, PartSlot};
use serde_json::{Value, json};

use super::args::CheckModel;
use crate::starting::model_problems_beside;

/// What `check_model` answers for `args`: `{"ok", "reason"}` for a
/// submission, `{"ok", "problems", "kinds"}` for a model. Its kinds are
/// checked beside the project's `kept` ones, when it adds to them.
pub(super) fn check_model(args: &CheckModel, ceilings: &[Ceiling], kept: &[KindDef]) -> Value {
    let ceiling = |kind: &KindDef, slot: &PartSlot| ceiling_of(ceilings, kind, slot);
    if let Some(text) = &args.submission {
        return submission(text, &ceiling, kept);
    }
    let model = args.model.as_ref().unwrap_or(&Value::Null);
    let kinds = serde_json::from_value::<Vec<ProposedKind>>(model["kinds"].clone());
    match kinds {
        Ok(kinds) => {
            let (_, problems) = model_problems_beside(kept, &kinds, &ceiling);
            json!({"ok": problems.is_empty(), "problems": problems, "kinds": kinds.len()})
        }
        Err(error) => json!({
            "ok": false,
            "problems": [format!("the model is {{\"kinds\": [...]}}, each kind as a proposal writes it: {error}")],
            "kinds": 0,
        }),
    }
}

/// The verdict on the model designer's whole answer `text`, lengths held
/// to `ceiling`, its kinds beside `kept`.
fn submission(text: &str, ceiling: Ceilings<'_>, kept: &[KindDef]) -> Value {
    let answer = match serde_json::from_str::<ModelDesigned>(text) {
        Ok(answer) => answer,
        Err(error) => {
            return json!({"ok": false, "reason": format!("the answer isn't a ModelDesigned: {error}")});
        }
    };
    let (_, mut problems) = model_problems_beside(kept, &answer.kinds, ceiling);
    if answer.verdict == ModelVerdict::Approve && !answer.findings.is_empty() {
        problems.push("an approved model has no findings: hand them back with revise".to_owned());
    }
    match answer.verdict == ModelVerdict::Revise || problems.is_empty() {
        true => json!({"ok": true}),
        false => json!({"ok": false, "reason": problems.join("\n")}),
    }
}

#[cfg(test)]
mod tests;
