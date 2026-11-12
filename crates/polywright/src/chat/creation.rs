//! What `polywright chat` prints while the project is set up: one line per
//! step each time its state (or what it came to) changes, the line saying
//! what a running step's agent is doing only when that changes, what
//! setting up has cost each time that reads differently (the setup card's
//! own words: [`SetupSpend::said`]), and every step's outcome once setting
//! up is over, then what it cost and what it made.

use std::collections::BTreeMap;

use polywright_core::creation::SetupSpend;
use polywright_core::progress::Doing;
use polywright_core::{CreationProgress, CreationStep, StepState};

/// What the session knows of setting the project up.
#[derive(Debug, Default)]
pub struct Creation {
    /// Each step's latest news.
    steps: BTreeMap<CreationStep, CreationProgress>,
    /// What each running step's agent was last said to be doing.
    doing: BTreeMap<CreationStep, String>,
    /// Setting up is under way: its news has come, and it is not over.
    running: bool,
    /// Setting up is over, as its end, or its record when it resumed,
    /// said: never taken from `running`, which is false before its first
    /// news too.
    over: bool,
    /// What setting up has cost so far.
    spend: SetupSpend,
    /// The line last printed of what setting up cost.
    said: Option<String>,
}

impl Creation {
    /// Whether setting up is under way.
    pub fn running(&self) -> bool {
        self.running
    }

    /// The steps that can still move by themselves: those running, but for
    /// the `held` ones, which a model request holds on the user's answer
    /// (it names the step it holds, which still reads as running). The
    /// Agents step runs only while an agent is still being designed, and is
    /// done once those left wait for the user's OK.
    pub fn moving(&self, held: &[CreationStep]) -> Vec<CreationStep> {
        self.steps
            .values()
            .filter(|progress| progress.state == StepState::Running)
            .map(|progress| progress.step)
            .filter(|step| !held.contains(step))
            .collect()
    }

    /// A step moved on: its line, when its state or what it came to
    /// changed.
    pub fn progressed(&mut self, progress: CreationProgress) -> String {
        self.running = true;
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

    /// Setting up was under way when PolyWright last closed and carries on:
    /// where each step stands, and what it has cost so far, `finished` or
    /// not.
    pub fn resumed(
        &mut self,
        steps: Vec<CreationProgress>,
        finished: bool,
        spend: SetupSpend,
    ) -> String {
        self.running = true;
        self.over = finished;
        let mut text = "Setting the project up carries on where it was:\n".to_string();
        for progress in steps {
            text.push_str(&format!("  {}\n", step_line(&progress)));
            self.steps.insert(progress.step, progress);
        }
        text.push_str(&self.spent(spend));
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
        self.running = false;
        self.over = true;
        self.doing.clear();
        let mut text = "Setup finished:\n".to_string();
        for progress in self.steps.values() {
            text.push_str(&format!("  {}\n", step_line(progress)));
        }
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
