//! What `polywright chat` prints while the project is set up: one line per
//! step each time its state (or what it came to) changes, the line saying
//! what a running step's agent is doing only when that changes, what
//! setting up has cost each time that reads differently (the setup card's
//! own words: [`SetupSpend::said`]), and every step's outcome once setting
//! up is over, then what it cost and what it made.
//!
//! A setup read back that comes to a step which had not started is paused
//! there (issue #250): opening the project starts nothing. One whose
//! starting setup didn't make it into the project pauses before its
//! commands, in the session it began in too (issue #326). The chat says
//! so, in the setup card's words for why ([`Creation::pause`]), and
//! `/continue` carries it on ([`Creation::continued`]), as the card's
//! Continue setting up does.

use std::collections::BTreeMap;

use polywright_core::creation::{SetupPause, SetupSpend};
use polywright_core::progress::Doing;
use polywright_core::{Command, CreationProgress, CreationStep, StepState};
use polywright_ui::setup_text::{READY_WITH_GAPS, SOME_FAILED, WORKSPACE_READY, paused_note};

use super::capability::Act;

/// What the chat says, in its own words (the card shows such a step's row
/// as running), of the steps still running once setting up is over: the
/// live view client's coder, which "is set up" does not wait for.
const STILL_RUNNING: &str = "Still running by itself:";

/// What the chat says of a setup read back that is not over, above where
/// each of its steps stands.
const LEFT_AT: &str = "Setting the project up, where it was left:";

/// How a paused setup is carried on, after the card's words for the pause.
pub const CONTINUE_HOW: &str = "/continue carries setting up on.";

/// What `/continue` says as it carries a paused setup on.
pub const CONTINUING: &str = "Setting up continues.\n";

/// What `/continue` says when setting up is not paused.
pub const NOT_PAUSED: &str = "Setting up isn't paused: there is nothing to continue.\n";

/// What the session knows of setting the project up.
#[derive(Debug, Default)]
pub struct Creation {
    /// Each step's latest news.
    steps: BTreeMap<CreationStep, CreationProgress>,
    /// What each running step's agent was last said to be doing.
    doing: BTreeMap<CreationStep, String>,
    /// Setting up's news has come: a step's, its end, or its record when
    /// it resumed.
    begun: bool,
    /// Setting up is over, as its end, or its record when it resumed,
    /// said. It is false before the first news too: `begun` says whether
    /// any has come.
    over: bool,
    /// What setting up has cost so far.
    spend: SetupSpend,
    /// The line last printed of what setting up cost.
    said: Option<String>,
    /// Setting up paused (read back at a step that had not started, or
    /// stopped for its starting setup): only the user's `/continue`
    /// carries it on. Its end lifts the pause too.
    paused: bool,
}

impl Creation {
    /// Whether setting up is under way: it has begun and is not over. Only
    /// then do its agents' proposals and its model requests hold it.
    pub fn under_way(&self) -> bool {
        self.begun && !self.over
    }

    /// Whether setting up is in hand: under way, or over with a step of it
    /// running again by itself (an agent tried again, the live view
    /// client's coder). Read from what is true each time, never latched: a
    /// setup read back over, with agents it could not make, sends no end of
    /// its own, and a retry after the end sends none either, so a latch held
    /// every later wait for good (issue #246). Over agrees with the window's
    /// card: finished, with a step still running shown as running.
    ///
    /// A paused setup is in hand only while a run it already had still
    /// goes: nothing else of it moves until the user continues it, so it
    /// holds no wait (issue #250).
    pub fn in_hand(&self) -> bool {
        (self.under_way() && !self.paused) || self.steps.values().any(runs)
    }

    /// Whether setting up is paused (read back at a step that had not
    /// started, or stopped for its starting setup), and it was not
    /// continued yet.
    pub fn paused(&self) -> bool {
        self.paused
    }

    /// `/continue`: the user carries a paused setup on
    /// ([`Command::ContinueSetup`]), which starts its next step; from
    /// there it goes step to step as any setup does, and holds the wait
    /// as one does.
    pub fn continued(&mut self) -> Act {
        match std::mem::take(&mut self.paused) {
            true => Act::Send(vec![Command::ContinueSetup], CONTINUING.to_string()),
            false => Act::Say(NOT_PAUSED.to_string()),
        }
    }

    /// The steps that can still move by themselves: those running, but for
    /// the `held` ones, which a model request holds on the user's answer
    /// (it names the step it holds, which still reads as running). The
    /// Agents step runs only while an agent is still being designed, and is
    /// done once those left wait for the user's OK.
    pub fn moving(&self, held: &[CreationStep]) -> Vec<CreationStep> {
        self.steps
            .values()
            .filter(|progress| runs(progress))
            .map(|progress| progress.step)
            .filter(|step| !held.contains(step))
            .collect()
    }

    /// A step moved on: its line, when its state or what it came to
    /// changed.
    pub fn progressed(&mut self, progress: CreationProgress) -> String {
        self.begun = true;
        if self.steps.get(&progress.step) == Some(&progress) {
            return String::new();
        }
        let line = format!("setup: {}\n", step_line(&progress));
        if progress.state != StepState::Running {
            self.doing.remove(&progress.step);
        }
        self.steps.insert(progress.step, progress);
        line
    }

    /// A running step's agent moved on: its line, when what it is doing
    /// reads differently from last time.
    pub fn doing(&mut self, step: CreationStep, doing: &Doing) -> String {
        let words = doing_words(doing);
        if words.is_empty() || self.doing.get(&step) == Some(&words) {
            return String::new();
        }
        self.doing.insert(step, words.clone());
        format!("  {}: {words}\n", step_name(step))
    }

    /// Setting up was read back as PolyWright opened the project: where
    /// each step stands, and what it has cost so far. One not `finished`
    /// follows the runs it had, and where a step that had not started
    /// would start it pauses, which is said then ([`Creation::pause`]).
    /// One `finished` is read back only for what is left of it
    /// (agents to try again, the live view client's coder still running),
    /// and is said as setting up's end is said: over, with
    /// where each step ended, and the steps still running by themselves.
    pub fn resumed(
        &mut self,
        steps: Vec<CreationProgress>,
        finished: bool,
        spend: SetupSpend,
    ) -> String {
        self.begun = true;
        self.over = finished;
        let mut lines = String::new();
        for progress in steps {
            lines.push_str(&format!("  {}\n", step_line(&progress)));
            self.steps.insert(progress.step, progress);
        }
        let mut text = match finished {
            true => self.ended(),
            false => format!("{LEFT_AT}\n{lines}"),
        };
        text.push_str(&self.spent(spend));
        text
    }

    /// Setting up paused ([`polywright_core::Event::CreationPaused`]), for
    /// `why`: read back, it came to a step that had not started; or its
    /// starting setup didn't make it into the project. It is paused until
    /// the user continues it, which is said in the setup card's words,
    /// with how to.
    pub fn pause(&mut self, why: SetupPause) -> String {
        self.paused = true;
        let note = paused_note(why, self.steps.values().any(runs));
        format!("Setting up is paused. {note} {CONTINUE_HOW}\n")
    }

    /// Setting up is over, as its end or its record says: the setup card's
    /// tag for it, each step's line, the card's sentence when a step failed,
    /// and, in the chat's own words, the steps still running by themselves.
    fn ended(&self) -> String {
        let failed = self
            .steps
            .values()
            .any(|progress| matches!(progress.state, StepState::Failed(_)));
        let tag = match failed {
            true => READY_WITH_GAPS,
            false => WORKSPACE_READY,
        };
        let mut text = format!("Setup finished ({tag}):\n");
        for progress in self.steps.values() {
            text.push_str(&format!("  {}\n", step_line(progress)));
        }
        if failed {
            text.push_str(&format!("{SOME_FAILED}\n"));
        }
        let running: Vec<&str> = self
            .steps
            .values()
            .filter(|progress| runs(progress))
            .map(|progress| step_name(progress.step))
            .collect();
        if !running.is_empty() {
            text.push_str(&format!("{STILL_RUNNING} {}.\n", running.join(", ")));
        }
        text
    }

    /// What setting up has cost changed: its line, when it reads
    /// differently from the last one printed. "So far" while setting up is
    /// not over or a task of it still runs, as the spend itself says
    /// ([`SetupSpend::said`]), never from whether any news has come yet.
    pub fn spent(&mut self, spend: SetupSpend) -> String {
        self.spend = spend;
        let Some(line) = self.spend.said(self.over) else {
            return String::new();
        };
        if self.said.as_ref() == Some(&line) {
            return String::new();
        }
        self.said = Some(line.clone());
        format!("{line}\n")
    }

    /// Setting up is over: how each step ended, then what it `made` (its
    /// agents, panels, media and open requests, a line each).
    pub fn finished(&mut self, made: &[String]) -> String {
        self.begun = true;
        self.over = true;
        self.paused = false;
        self.doing.clear();
        let mut text = self.ended();
        let spend = std::mem::take(&mut self.spend);
        text.push_str(&self.spent(spend));
        if !made.is_empty() {
            text.push_str("What it made:\n");
            for line in made {
                text.push_str(&format!("  {line}\n"));
            }
        }
        text
    }
}

/// Whether the step `progress` tells of runs now: the one rule for what
/// counts as running, for setting up being in hand and for what moves.
fn runs(progress: &CreationProgress) -> bool {
    progress.state == StepState::Running
}

/// `progress` on a line: the step, where it stands, and what more is known.
fn step_line(progress: &CreationProgress) -> String {
    let state = match &progress.state {
        StepState::Pending => "waiting".to_string(),
        StepState::Running => "running".to_string(),
        StepState::Done => "done".to_string(),
        StepState::Failed(reason) => format!("failed: {reason}"),
        StepState::Skipped => "skipped".to_string(),
    };
    let detail = progress
        .detail
        .as_deref()
        .filter(|detail| !detail.is_empty())
        .map_or_else(String::new, |detail| format!(" ({detail})"));
    format!("{}: {state}{detail}", step_name(progress.step))
}

/// What a step is called.
pub fn step_name(step: CreationStep) -> &'static str {
    match step {
        CreationStep::SaveConfig => "Save the configuration",
        CreationStep::DesignModel => "Design the model",
        CreationStep::ReviewModel => "Review the model",
        CreationStep::Agents => "Agents",
        CreationStep::Scaffold => "Scaffold",
        CreationStep::SlicePlan => "Plan the slice",
        CreationStep::ApproveSlice => "Approve the slice",
        CreationStep::SliceBuild => "Build the slice",
        CreationStep::Jobs => "Jobs",
        CreationStep::Panels => "Panels",
        CreationStep::GapReview => "Gap review",
        CreationStep::LiveView => "Live view client",
    }
}

/// What an agent is doing, such as "Building, writing files"; empty when
/// nothing is known.
fn doing_words(doing: &Doing) -> String {
    let words: Vec<&str> = [doing.stage_word(), doing.tool_phrase()]
        .into_iter()
        .flatten()
        .collect();
    words.join(", ")
}

#[cfg(test)]
#[path = "creation_tests.rs"]
mod tests;
