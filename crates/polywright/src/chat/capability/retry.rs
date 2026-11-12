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
//! Listed again after it was retried, it failed again, and is offered with
//! the same number. Before this, the chat said only that the step failed
//! (the audit in PR #237 found it).
//!
//! The service answers a retry with the Agents step's news, or refuses it
//! about the settings; until either comes, the retry is under way and the
//! session's wait goes on, and a refusal offers it again.

use polywright_core::creation::StepRetry;
use polywright_core::{Command, CreationProgress, CreationStep};

use super::{Act, Requests};

/// Where an agent setting up could not make stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stage {
    /// Offered: waiting for the user's `/retry`.
    Offered,
    /// Retried: waiting for the step's news.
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
    /// already prints nothing again.
    fn offered(&mut self, retry: StepRetry) -> String {
        let number = match self.retry_numbers.get(&retry.id) {
            Some(&number) => number,
            None => {
                let number = self.give_number();
                self.retry_numbers.insert(retry.id.clone(), number);
                number
            }
        };
        let before = self.retries.get(&number).map(|known| known.stage);
        let name = retry.name.clone();
        self.retries.insert(
            number,
            Retry {
                retry,
                stage: Stage::Offered,
            },
        );
        match before {
            Some(Stage::Offered) => String::new(),
            Some(_) => format!(
                "setup retry {number}: {name} still couldn't be made. /retry {number} tries \
                 again.\n"
            ),
            None => format!(
                "setup retry {number}: {name} couldn't be made. /retry {number} has the agent \
                 creator design it again.\n"
            ),
        }
    }

    /// The service refused something about the settings: a retry under
    /// way is offered again, with what to print.
    pub fn settings_refused(&mut self) -> String {
        let mut text = String::new();
        for (number, known) in &mut self.retries {
            if known.stage == Stage::Retrying {
                known.stage = Stage::Offered;
                text.push_str(&format!(
                    "setup retry {number} ({}) didn't start: /retry {number} tries again.\n",
                    known.retry.name
                ));
            }
        }
        text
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

    /// Each retry offered, by number, in a phrase: "setup retry 2 (for
    /// Sprite Artist)", with the line `/requests` lists for it.
    pub(super) fn retries_offered(&self) -> impl Iterator<Item = (usize, String, String)> + '_ {
        self.retries
            .iter()
            .filter(|(_, known)| known.stage == Stage::Offered)
            .map(|(&number, known)| {
                let name = &known.retry.name;
                (
                    number,
                    format!("setup retry {number} (for {name})"),
                    format!(
                        "setup retry {number}: {name} couldn't be made. /retry {number} has the \
                         agent creator design it again.\n"
                    ),
                )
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

#[cfg(test)]
#[path = "retry_tests.rs"]
mod tests;
