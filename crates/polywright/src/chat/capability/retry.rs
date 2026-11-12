//! Setup's Try again in `polywright chat`: an agent setting the project up
//! could not make, which the window's setup card offers to design again
//! ([`Command::RetrySetupAgent`]).
//!
//! The Agents step's news lists each such agent ([`StepRetry`]); one whose
//! design waits for the user's OK is a proposal instead, answered with
//! `/accept`. Each agent offered is numbered from the same count as the
//! model requests, printed once, and answered with `/retry [N]`. It is
//! offered only while the step's latest news lists it: one the window
//! retried, or that is no longer listed, stops being offered and counted.
//! Listed again after that, it failed again, and is offered with the same
//! number. Before this, the chat said only that the step failed (the audit
//! in PR #237 found it).
//!
//! The service answers a retry at once with the Agents step's news, the
//! agent being designed again and so no longer listed (`agents_starting`
//! records it as designing and reports the step before its task starts),
//! or refuses it by the agent's id ([`Subject::SetupAgent`]). Until one of
//! the two comes, the retry is under way and the session's wait goes on:
//! news that still lists the agent is older than the answer and changes
//! nothing, and only the agent's own refusal offers it again.
//!
//! [`Subject::SetupAgent`]: polywright_core::Subject::SetupAgent

use polywright_core::creation::StepRetry;
use polywright_core::{Command, CreationProgress, CreationStep};

use super::{Act, Requests, numbered};

/// Where an agent setting up could not make stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stage {
    /// Offered: waiting for the user's `/retry`.
    Offered,
    /// Retried: waiting for the step's news or the agent's refusal.
    Retrying,
    /// No longer offered.
    Gone,
}

/// An agent setting up could not make.
#[derive(Debug, Clone)]
pub(super) struct Retry {
    retry: StepRetry,
    pub(super) stage: Stage,
}

impl Requests {
    /// A step of setting up moved on: for the Agents step, what to print of
    /// the agents it offers to design again.
    pub fn setup_progress(&mut self, progress: &CreationProgress) -> String {
        if progress.step != CreationStep::Agents {
            return String::new();
        }
        let offered: Vec<&StepRetry> = progress
            .retries
            .iter()
            .filter(|retry| !retry.awaiting)
            .collect();
        for known in self.retries.values_mut() {
            if !offered.iter().any(|retry| retry.id == known.retry.id) {
                known.stage = Stage::Gone;
            }
        }
        offered
            .into_iter()
            .map(|retry| self.offered(retry.clone()))
            .collect()
    }

    /// `retry` is offered: what to print. Only news prints: one offered
    /// already, or under way, prints nothing and stays as it is.
    fn offered(&mut self, retry: StepRetry) -> String {
        let number = numbered(&mut self.retry_numbers, &mut self.given, &retry.id);
        let before = self.retries.get(&number).map(|known| known.stage);
        let text = match before {
            Some(Stage::Offered | Stage::Retrying) => return String::new(),
            Some(Stage::Gone) => format!(
                "setup retry {number}: {} still couldn't be made. /retry {number} tries again.\n",
                retry.name
            ),
            None => couldnt(number, &retry.name),
        };
        let stage = Stage::Offered;
        self.retries.insert(number, Retry { retry, stage });
        text
    }

    /// The service refused to try the agent `id` again: it is offered
    /// again, with what to print. An agent not being retried changes
    /// nothing.
    pub fn retry_refused(&mut self, id: &str) -> String {
        let Some(&number) = self.retry_numbers.get(id) else {
            return String::new();
        };
        let known = self.retries.get_mut(&number).expect("numbered when known");
        if known.stage != Stage::Retrying {
            return String::new();
        }
        known.stage = Stage::Offered;
        format!(
            "setup retry {number} ({}) didn't start: /retry {number} tries again.\n",
            known.retry.name
        )
    }

    /// Whether setting up offers to design an agent again.
    pub(super) fn retries_wait(&self) -> bool {
        self.latest_retry().is_some()
    }

    /// Whether a retry is under way.
    pub(super) fn retries_busy(&self) -> bool {
        self.retries
            .values()
            .any(|known| known.stage == Stage::Retrying)
    }

    /// Whether `number` is a setup retry's.
    pub(super) fn is_retry(&self, number: usize) -> bool {
        self.retries.contains_key(&number)
    }

    /// Each retry offered, by number, in a phrase: "setup retry 2 (for
    /// Writer)", with the line `/requests` lists for it.
    pub(super) fn retries_offered(&self) -> impl Iterator<Item = (usize, String, String)> + '_ {
        self.retries
            .iter()
            .filter(|(_, known)| known.stage == Stage::Offered)
            .map(|(&number, known)| {
                let name = &known.retry.name;
                let said = format!("setup retry {number} (for {name})");
                (number, said, couldnt(number, name))
            })
    }

    /// The latest retry offered.
    fn latest_retry(&self) -> Option<usize> {
        self.retries_offered().map(|(number, _, _)| number).last()
    }

    /// `/retry [N]`: have the agent creator design the agent setup retry
    /// N (or the latest) names again.
    pub fn retry(&mut self, number: Option<usize>) -> Act {
        let number = match number.or_else(|| self.latest_retry()) {
            Some(number) => number,
            None => return Act::Say("Setting up offers no agent to try again.\n".to_string()),
        };
        let Some(known) = self.retries.get_mut(&number) else {
            return Act::Say(format!(
                "There is no setup retry {number}; /requests lists what is open.\n"
            ));
        };
        if known.stage != Stage::Offered {
            return Act::Say(format!(
                "Setup retry {number} isn't offered now; /requests lists what is open.\n"
            ));
        }
        known.stage = Stage::Retrying;
        let said = format!(
            "setup retry {number}: designing {} again.\n",
            known.retry.name
        );
        Act::Send(vec![Command::RetrySetupAgent(known.retry.id.clone())], said)
    }
}

/// Retry `number` of `name` offered, on its line, with how to answer it.
fn couldnt(number: usize, name: &str) -> String {
    format!(
        "setup retry {number}: {name} couldn't be made. /retry {number} has the agent creator \
         design it again.\n"
    )
}

#[cfg(test)]
#[path = "retry_tests.rs"]
mod tests;
