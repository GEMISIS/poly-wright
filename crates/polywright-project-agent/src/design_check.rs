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
//! and is checked again after the run.
//!
//! In a live setup run (magic-demo, 2026-11-10) three runs resubmitted the
//! same refused design until PolyWright stopped the run or its design stage
//! ran out of replies and the run ended cancelled. So each refusal is kept
//! on the run's desk ([`model_tools::write_refusal`]), where Leviath reads
//! it into the `refused_design` and `design_problems` regions as a stage
//! starts. The design stage gets
//! [`DESIGN_REFUSALS`](polywright_agents::model_tools::DESIGN_REFUSALS)
//! submissions, which its replies bound, and the run goes on to its fix
//! stage ([`FIX_STAGE`]), which repairs exactly what the last refusal
//! listed. After [`FIX_REFUSALS`] refusals there, or [`MOST_REFUSALS`] in
//! all whatever stage each names, the run is stopped, and the task fails
//! with the problems the last refusal listed ([`Service::refused_design`]).
//!
//! The run stopped is the one whose design was refused, found by the
//! design's whole key ([`DesignAsk::key`]): its call and the agent it was
//! asked under. In the same live run the six agents a proposal named were
//! all designed for the proposal's one call, and the run was found by the
//! call alone: the Composer's last refusal stopped the Sprite Artist's run,
//! whose end found no refusal under its own key and said only that "the
//! agent creator cancelled", while the Sound Designer's refusals stopped
//! the Composer's and its own run went on. A run that ends any other way
//! without a design says the problems of its latest refusal
//! ([`Service::last_refusal`]).

use std::sync::Arc;

use polywright_agents::model_tools::{DESIGN_REFUSALS, FIX_STAGE};
use polywright_backend::tools::{CreateSpecialistArgs, SpecialistDraft};
use polywright_core::worker::Subject;
use serde_json::{Value, json};

use crate::designing::{By, Design, Unusable};
use crate::model_tools::{self, ModelDesk};
use crate::service::Service;
use crate::specialists::RETRY;

/// How many submissions of the fix stage ([`FIX_STAGE`]) the check
/// refuses before it stops the run and fails the task. The design stage's
/// refusals don't count here: Leviath moves the run on to the fix stage.
pub(crate) const FIX_REFUSALS: u32 = 2;

/// How many submissions of one run the check refuses, whatever stage each
/// says it came from, before it stops the run: the design stage's and the
/// fix stage's. A run whose submissions name no stage (launched without
/// the validator's arguments) is still bounded.
pub(crate) const MOST_REFUSALS: u32 = DESIGN_REFUSALS + FIX_REFUSALS;

/// The refusals one run's submissions have had so far.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Refusals {
    /// Every refusal, whatever stage submitted.
    pub(crate) all: u32,
    /// The fix stage's.
    pub(crate) fixes: u32,
    /// Whether the run was stopped for them.
    pub(crate) stopped: bool,
}

impl Refusals {
    /// Whether the run has had as many refusals as it gets: [`FIX_REFUSALS`]
    /// at its fix stage, or [`MOST_REFUSALS`] in all.
    fn spent(&self) -> bool {
        self.fixes >= FIX_REFUSALS || self.all >= MOST_REFUSALS
    }
}

/// What an agent creator run was asked to design.
#[derive(Debug, Clone)]
pub(crate) struct DesignAsk {
    /// The request, as the Project Agent or a proposal wrote it.
    pub(crate) args: CreateSpecialistArgs,
    /// The id its design must have, when one was proposed for it.
    pub(crate) id: Option<String>,
    /// The user's own latest words in the conversation that asked for it:
    /// what alone counts as the user asking for a model
    /// ([`crate::roles_first`]).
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

/// What a task whose design was refused too often says, before how often
/// and the problems.
pub(crate) const GAVE_UP: &str = "its design was refused";

/// What a run that ended without a design says before the problems its
/// latest refused design had.
pub(crate) const LAST_REFUSED: &str = "Its last design was refused for:";

/// The problems `problems`, a line each.
fn listed(problems: &[String]) -> String {
    let lines: Vec<String> = problems
        .iter()
        .map(|problem| format!("- {}", problem.replace(RETRY, "").trim()))
        .collect();
    lines.join("\n")
}

/// The verdict Leviath reads that lets a design through.
fn passed() -> Value {
    json!({"ok": true})
}

/// The verdict Leviath reads that refuses a design for `problems`.
fn refused(problems: &[String]) -> Value {
    json!({"ok": false, "reason": format!("{REFUSED}\n{}", listed(problems))})
}

impl Service {
    /// Answer each design check asked in `desk`, for the run asked to
    /// design `asked`, whose submissions had `refusals` so far; the ones
    /// they have had now. Each refusal is kept on the desk for the fix
    /// stage to read, and the refusal that spends the run's (see
    /// [`Refusals`]) stops it, once ([`Service::give_up_design`]). A run
    /// with nothing asked (it wasn't started for a design) has each
    /// submission pass.
    pub(crate) fn answer_designs(
        self: &Arc<Self>,
        desk: &ModelDesk,
        asked: Option<&DesignAsk>,
        refusals: Refusals,
    ) -> Refusals {
        let mut refusals = refusals;
        for request in model_tools::design_requests(desk) {
            let checked = match asked {
                Some(asked) => self.checked_design(asked, &request.submission),
                None => Ok(()),
            };
            let (Some(asked), Err(problems)) = (asked, checked) else {
                model_tools::write_design_answer(desk, &request.id, &passed());
                continue;
            };
            // Kept before the answer: the stage a refusal ends starts after
            // the answer, and reads it.
            model_tools::write_refusal(desk, &request.submission, &listed(&problems));
            model_tools::write_design_answer(desk, &request.id, &refused(&problems));
            let key = asked.key();
            self.state().last_refusals.insert(key, problems.clone());
            refusals.all += 1;
            refusals.fixes += u32::from(request.stage == FIX_STAGE);
            if refusals.spent() && !refusals.stopped {
                refusals.stopped = true;
                self.give_up_design(asked, &refusals, &problems);
            }
        }
        refusals
    }

    /// Stop the run designing `asked`, its submissions refused as
    /// `refusals` count, the last for `problems`: keep why for its task's
    /// end ([`Service::refused_design`]) and stop its task.
    fn give_up_design(
        self: &Arc<Self>,
        asked: &DesignAsk,
        refusals: &Refusals,
        problems: &[String],
    ) {
        let after_fix = match refusals.fixes {
            0 => String::new(),
            fixes => format!(", the last {fixes} after its fix stage"),
        };
        let why = format!(
            "{GAVE_UP} {} times{after_fix}, so PolyWright stopped it. What was still wrong:\n{}",
            refusals.all,
            listed(problems)
        );
        let task = {
            let mut state = self.state();
            state.refused_designs.insert(asked.key(), why);
            let creator = &self.catalog.agent_creator.id;
            // By the whole key, never the call alone: the agents a proposal
            // names are all designed for its one call, so the call alone
            // finds whichever of them comes first (the live run's Sprite
            // Artist, stopped for the Composer's refusals).
            let key = asked.key();
            state
                .tasks
                .iter()
                .find(|(_, live)| {
                    live.record.specialist == *creator
                        && live.caller.as_ref().is_some_and(|caller| {
                            caller
                                .after
                                .design_request()
                                .is_some_and(|(_, id)| design_key(&caller.call, id) == key)
                        })
                })
                .map(|(task, _)| task.clone())
        };
        tracing::warn!("the agent creator's design was refused too often: its run is stopped");
        if let Some(task) = task {
            self.stop_task(&task, Subject::Task(task.clone()));
        }
    }

    /// Why the design keyed `key` failed, when its run was stopped for its
    /// refusals ([`Service::give_up_design`]): how often it was refused,
    /// how often after its fix stage, and the problems its last refusal
    /// listed. Taken, so it is said once.
    pub(crate) fn refused_design(&self, key: &str) -> Option<String> {
        self.state().refused_designs.remove(key)
    }

    /// What the latest refusal of the design keyed `key` listed, when one
    /// was refused in its run: said when the run ends without a design, so
    /// a cancelled run's notice still carries the problems. Taken, so it is
    /// said once.
    pub(crate) fn last_refusal(&self, key: &str) -> Option<String> {
        let problems = self.state().last_refusals.remove(key)?;
        Some(format!("{LAST_REFUSED}\n{}", listed(&problems)))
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
