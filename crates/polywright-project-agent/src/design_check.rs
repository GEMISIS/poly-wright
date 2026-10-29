//! The app's side of `check_design`: PolyWright's whole design check, on
//! each design the agent creator submits, while its run is still going.
//!
//! The design stage's validator ([`polywright_agents::model_tools`]) hands
//! each submission to the app through the run's desk
//! ([`crate::model_tools::check_design`]). The app runs on it exactly the
//! check a finished run's design gets ([`Service::drafted`]): parse, the
//! repairs, the model and kind checks, and Leviath's own validation of the
//! graph. A design it can use passes; one it can't is refused with every
//! problem, which Leviath hands the creator as the submission's refusal,
//! so the creator fixes it in the same run instead of a whole new one.
//!
//! The check never fails a run on its own account: what PolyWright can't
//! check now (the task runner out of reach, the kinds unreadable) passes,
//! and after [`MOST_REFUSALS`] refusals in one run the next submission
//! passes too, so the run ends and the design goes back to the creator the
//! old way ([`crate::designing::DESIGN_ROUNDS`]), with the list.

use polywright_backend::tools::{CreateSpecialistArgs, SpecialistDraft};
use serde_json::{Value, json};

use crate::designing::{Design, Unusable, first_value};
use crate::model_tools::{self, ModelDesk};
use crate::service::Service;
use crate::specialists::RETRY;

/// How many submissions of one run the check refuses before it lets the
/// next through to the check after the run.
pub(crate) const MOST_REFUSALS: u32 = 3;

/// What an agent creator run was asked to design.
#[derive(Debug, Clone)]
pub(crate) struct DesignAsk {
    /// The request, as the Project Agent or a proposal wrote it.
    pub(crate) args: CreateSpecialistArgs,
    /// The id its design must have, when one was proposed for it.
    pub(crate) id: Option<String>,
    /// The user's own latest words in the conversation that asked for it:
    /// what alone counts as the user asking for a model
    /// ([`crate::muse_first`]).
    pub(crate) said: String,
}

/// What a refusal starts with.
pub(crate) const REFUSED: &str = "PolyWright can't use this design yet. Fix every problem \
    below, then submit the whole corrected definition again:";

/// The verdict that lets a design through.
fn passes() -> Value {
    json!({"ok": true})
}

/// The verdict that refuses a design for `problems`.
fn refused(problems: &[String]) -> Value {
    let listed: Vec<String> = problems
        .iter()
        .map(|problem| format!("- {}", problem.replace(RETRY, "").trim()))
        .collect();
    json!({"ok": false, "reason": format!("{REFUSED}\n{}", listed.join("\n"))})
}

impl Service {
    /// Answer each design check asked in `desk`, for the run asked to
    /// design `asked`, whose submissions were refused `refusals` times so
    /// far; how many times they have been now. A run with nothing asked
    /// (it wasn't started for a design) has each submission pass.
    pub(crate) fn answer_designs(
        &self,
        desk: &ModelDesk,
        asked: Option<&DesignAsk>,
        refusals: u32,
    ) -> u32 {
        let mut refusals = refusals;
        for (id, submission) in model_tools::design_requests(desk) {
            let verdict = match asked {
                Some(asked) if refusals < MOST_REFUSALS => self.check_design(asked, &submission),
                _ => passes(),
            };
            if verdict["ok"] == false {
                refusals += 1;
            }
            model_tools::write_design_answer(desk, &id, &verdict);
        }
        refusals
    }

    /// The verdict on `submission`, a design of what `asked` asked for.
    pub(crate) fn check_design(&self, asked: &DesignAsk, submission: &str) -> Value {
        if let Err(error) = first_value::<SpecialistDraft>(submission) {
            return refused(&[format!(
                "The answer is not a specialist definition ({error}). Submit one JSON object, as \
                 the output instructions describe."
            )]);
        }
        match self
            .drafted(&asked.args, asked.id.as_deref(), submission, &asked.said)
            .map(Design::by_creator)
        {
            Ok(design) if design.issues.is_empty() => passes(),
            Ok(design) => refused(&design.issues),
            Err(Unusable::Design(problem)) => refused(&[problem]),
            Err(Unusable::Elsewhere(_)) => passes(),
        }
    }
}

#[cfg(test)]
mod tests;
