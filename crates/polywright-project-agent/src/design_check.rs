//! The app's side of `check_design`: PolyWright's whole design check, on
//! each design the agent creator submits, while its run is still going.
//!
//! Leviath holds each submission to the `SpecialistDraft` schema first, so
//! a design that is not one whole JSON object of that shape is refused
//! back to the creator before PolyWright sees it. The design stage's
//! validator ([`polywright_agents::model_tools`]) then hands it to the app
//! through the run's desk ([`crate::model_tools::check_design`]). The app
//! runs on it exactly the check a finished run's design gets
//! ([`Service::drafted`]): parse, the repairs, the model and kind checks,
//! and Leviath's own validation of the graph. A design it can use passes;
//! one it can't is refused with every problem, which Leviath hands the
//! creator as the submission's refusal, so the creator fixes it in the
//! same run instead of a whole new one.
//!
//! A design is never let through unchecked. What PolyWright can't check
//! now (the task runner out of reach, the kinds unreadable) passes here
//! and is checked again after the run. After [`MOST_REFUSALS`] refusals in
//! one run the run is stopped, and the task fails with the problems the
//! last refusal listed ([`Service::refused_design`]).

use std::sync::Arc;

use polywright_backend::tools::{CreateSpecialistArgs, SpecialistDraft};
use polywright_core::worker::Subject;
use serde_json::{Value, json};

use crate::designing::{By, Design, Unusable};
use crate::model_tools::{self, ModelDesk};
use crate::service::Service;
use crate::specialists::RETRY;

/// How many submissions of one run the check refuses before it stops the
/// run and fails the task.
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
    /// The tool call that asked for it, which its task answers.
    pub(crate) call: String,
}

impl DesignAsk {
    /// The design's key: its call and agent, as its rounds are counted
    /// ([`design_key`]).
    pub(crate) fn key(&self) -> String {
        design_key(&self.call, self.id.as_deref())
    }
}

/// A design's key, by the call that asked for it and the id it was asked
/// under.
pub(crate) fn design_key(call: &str, id: Option<&str>) -> String {
    format!("{call}#{}", id.unwrap_or_default())
}

/// What a refusal starts with.
pub(crate) const REFUSED: &str = "PolyWright can't use this design yet. Fix every problem \
    below, then submit the whole corrected definition again:";

/// What a task whose design was refused [`MOST_REFUSALS`] times says,
/// before the problems.
pub(crate) const GAVE_UP: &str = "its design was refused";

/// The problems `problems`, a line each.
fn listed(problems: &[String]) -> String {
    let lines: Vec<String> = problems
        .iter()
        .map(|problem| format!("- {}", problem.replace(RETRY, "").trim()))
        .collect();
    lines.join("\n")
}

/// The verdict Leviath reads: one that lets a design through, or refuses
/// it for its problems.
fn verdict(checked: &Result<(), Vec<String>>) -> Value {
    match checked {
        Ok(()) => json!({"ok": true}),
        Err(problems) => {
            json!({"ok": false, "reason": format!("{REFUSED}\n{}", listed(problems))})
        }
    }
}

impl Service {
    /// Answer each design check asked in `desk`, for the run asked to
    /// design `asked`, whose submissions were refused `refusals` times so
    /// far; how many times they have been now. The refusal that makes
    /// [`MOST_REFUSALS`] stops the run ([`Service::give_up_design`]). A run
    /// with nothing asked (it wasn't started for a design) has each
    /// submission pass.
    pub(crate) fn answer_designs(
        self: &Arc<Self>,
        desk: &ModelDesk,
        asked: Option<&DesignAsk>,
        refusals: u32,
    ) -> u32 {
        let mut refusals = refusals;
        for (id, submission) in model_tools::design_requests(desk) {
            let checked = match asked {
                Some(asked) => self.checked_design(asked, &submission),
                None => Ok(()),
            };
            model_tools::write_design_answer(desk, &id, &verdict(&checked));
            let (Some(asked), Err(problems)) = (asked, checked) else {
                continue;
            };
            refusals += 1;
            if refusals == MOST_REFUSALS {
                self.give_up_design(asked, problems);
            }
        }
        refusals
    }

    /// Stop the run designing `asked`, its submissions refused
    /// [`MOST_REFUSALS`] times, the last for `problems`: keep them for its
    /// task's end ([`Service::refused_design`]) and stop its task.
    fn give_up_design(self: &Arc<Self>, asked: &DesignAsk, problems: Vec<String>) {
        let task = {
            let mut state = self.state();
            state.refused_designs.insert(asked.key(), problems);
            let creator = &self.catalog.agent_creator.id;
            state
                .tasks
                .iter()
                .find(|(_, live)| {
                    live.record.specialist == *creator
                        && live
                            .caller
                            .as_ref()
                            .is_some_and(|caller| caller.call == asked.call)
                })
                .map(|(task, _)| task.clone())
        };
        tracing::warn!(design = %asked.key(), "the agent creator's design was refused too often");
        if let Some(task) = task {
            self.stop_task(&task, Subject::Task(task.clone()));
        }
    }

    /// Why the design keyed `key` failed, when its run was stopped for its
    /// refusals ([`Service::give_up_design`]): the problems its last
    /// refusal listed. Taken, so it is said once.
    pub(crate) fn refused_design(&self, key: &str) -> Option<String> {
        let problems = self.state().refused_designs.remove(key)?;
        Some(format!(
            "{GAVE_UP} {MOST_REFUSALS} times, so PolyWright stopped it. What was still wrong:\n{}",
            listed(&problems)
        ))
    }

    /// Whether PolyWright can use `submission`, a design of what `asked`
    /// asked for, or its problems.
    fn checked_design(&self, asked: &DesignAsk, submission: &str) -> Result<(), Vec<String>> {
        if let Err(error) = serde_json::from_str::<SpecialistDraft>(submission.trim()) {
            return Err(vec![format!(
                "The answer is not a specialist definition ({error}). Submit one JSON object, as \
                 the output schema describes, and nothing else."
            )]);
        }
        match self
            .drafted(
                &asked.args,
                asked.id.as_deref(),
                submission,
                By::Creator(&asked.said),
            )
            .map(Design::by_creator)
        {
            Ok(design) if design.issues.is_empty() => Ok(()),
            Ok(design) => Err(design.issues),
            Err(Unusable::Design(problem)) => Err(vec![problem]),
            Err(Unusable::Elsewhere(_)) => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests;
