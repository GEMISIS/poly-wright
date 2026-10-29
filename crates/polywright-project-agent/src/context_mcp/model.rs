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
//! no further with it.

use polywright_backend::tools::{ModelDesigned, ModelVerdict, ProposedKind};
use serde_json::{Value, json};

use super::args::CheckModel;
use crate::starting::model_problems;

/// What `check_model` answers for `args`: `{"ok", "reason"}` for a
/// submission, `{"ok", "problems", "kinds"}` for a model.
pub(super) fn check_model(args: &CheckModel) -> Value {
    if let Some(text) = &args.submission {
        return submission(text);
    }
    let model = args.model.as_ref().unwrap_or(&Value::Null);
    let kinds = serde_json::from_value::<Vec<ProposedKind>>(model["kinds"].clone());
    match kinds {
        Ok(kinds) => {
            let (_, problems) = model_problems(&kinds);
            json!({"ok": problems.is_empty(), "problems": problems, "kinds": kinds.len()})
        }
        Err(error) => json!({
            "ok": false,
            "problems": [format!("the model is {{\"kinds\": [...]}}, each kind as a proposal writes it: {error}")],
            "kinds": 0,
        }),
    }
}

/// The verdict on the model designer's whole answer `text`.
fn submission(text: &str) -> Value {
    let answer = match serde_json::from_str::<ModelDesigned>(text) {
        Ok(answer) => answer,
        Err(error) => {
            return json!({"ok": false, "reason": format!("the answer isn't a ModelDesigned: {error}")});
        }
    };
    let (_, mut problems) = model_problems(&answer.kinds);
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
