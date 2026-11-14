//! A job the user asked for in the conversation, waiting for their
//! approval (the Project Agent's `run_job`): printed once in the words the
//! window's approval uses, numbered, and answered with `/run once`,
//! `/run always` (two-way commands only) or `/run deny`, which send the
//! panel's own answer. It is answered only by these, one at a time:
//! `/approve`, `/deny` and their wider reaches (`/approve step`, `task`,
//! `all`) are a task's, and never cover a job. An answer in the window
//! closes it here too: it goes when the worker closes it.
//!
//! A run waiting for a press's approval is the window's alone, and so is
//! one asked for in another conversation: only a run asked for in this
//! session's conversation shows here ([`RunAsk::asked_in`]). A job's
//! number is never used again in a session.

use polywright_core::Command;
use polywright_core::worker::{PanelCommand, RunAsk, RunVerdict};

use super::{ChatState, Plan, Reply, Wait};

/// What `/run` says with no job waiting.
pub(super) const NO_JOB: &str = "No job is waiting for /run.\n";

/// A job waiting for the user's approval.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct WaitingJob {
    /// Its number in this session.
    pub(super) number: usize,
    /// The panel whose run it is.
    pub(super) panel: String,
    /// What it asks.
    pub(super) ask: RunAsk,
}

impl ChatState {
    /// A run waits for the user's approval on `panel`: printed once, and
    /// kept until the worker closes it, when it was asked for in this
    /// conversation; nothing otherwise.
    pub(super) fn job_asked(&mut self, panel: String, ask: RunAsk) -> String {
        let known = self.jobs.iter().any(|job| job.ask.run == ask.run);
        let here = self.conversation.is_some() && ask.asked_in == self.conversation;
        if !here || known {
            return String::new();
        }
        self.jobs_numbered += 1;
        let number = self.jobs_numbered;
        let argv = ask.argv.join(" ");
        let mut text = format!(
            "job {number} waits for your approval: {} {argv} ({})\n",
            ask.question(),
            ask.category
        );
        if let Some(context) = ask.context() {
            text.push_str(&format!("  {context}\n"));
        }
        let panel_named = format!("the {} panel", ask.panel_title);
        match ask.remembers(&panel_named) {
            Some(remembers) => text.push_str(&format!(
                "  /run once {number} runs it; /run always {number} runs it and always allows \
                 it; /run deny {number} refuses.\n  {remembers}\n"
            )),
            None => text.push_str(&format!(
                "  /run once {number} runs it; /run deny {number} refuses. It can't be always \
                 allowed: {} commands ask each time.\n",
                ask.category
            )),
        }
        self.jobs.push(WaitingJob { number, panel, ask });
        self.block(text)
    }

    /// The worker closed the approval of `run`, answered here or in the
    /// window: it waits no more.
    pub(super) fn job_closed(&mut self, run: u64) -> String {
        self.jobs.retain(|job| job.ask.run != run);
        self.take_reply(&Reply::Job(run));
        String::new()
    }

    /// `/run once`, `/run always` or `/run deny` for job `number` (the
    /// latest when `None`): the panel's own answer, then wait for the
    /// worker to close it. Always for a command that can't be always
    /// allowed sends nothing.
    pub(super) fn job_plan(&self, number: Option<usize>, verdict: RunVerdict) -> Plan {
        let found = match number {
            Some(number) => self.jobs.iter().find(|job| job.number == number),
            None => self.jobs.last(),
        };
        let Some(job) = found else {
            return Plan::Say(match (number, self.jobs.is_empty()) {
                (Some(number), false) => format!("No job {number} is waiting for /run.\n"),
                _ => NO_JOB.to_string(),
            });
        };
        if verdict == RunVerdict::Always && !job.ask.can_remember {
            return Plan::Say(format!(
                "{} can't be always allowed: {} commands ask each time. Use /run once {} or \
                 /run deny {}.\n",
                job.ask.title, job.ask.category, job.number, job.number
            ));
        }
        let run = job.ask.run;
        let command = Command::Panel(PanelCommand::Approve {
            panel: job.panel.clone(),
            run,
            verdict,
        });
        Plan::send(command, Wait::Reply(Reply::Job(run)))
    }

    /// What waits for `/run` when the input ends, in a sentence; empty
    /// when nothing does. A waiting job isn't kept past the session.
    pub(super) fn jobs_left(&self) -> String {
        if self.jobs.is_empty() {
            return String::new();
        }
        let named: Vec<String> = self
            .jobs
            .iter()
            .map(|job| format!("job {} ({})", job.number, job.ask.title))
            .collect();
        format!(
            "Waiting for /run: {}. A job isn't kept once this session ends: ask for it again.\n",
            named.join(", ")
        )
    }
}
