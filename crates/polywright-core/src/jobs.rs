//! The jobs that recur in a project: what its user does again and again,
//! how often, and whether it needs a panel or only a request.
//!
//! Panels are built for jobs, not guessed from a description. While a
//! project is set up, the job deriver reads the project as it is (its
//! kinds, workflow, agents and files; a new project is blank) and lists
//! its jobs;
//! the panel planner plans from them and says which jobs each panel covers;
//! the gap review checks every job that needs eyes or hands has one.
//!
//! The list is kept with the project's local state ([`JOBS_FILE`]), with
//! the kinds and agents the project had when it was made ([`Jobs::seen`]),
//! so a kind or an agent added later can be noticed and a panel update
//! offered for it.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

/// The jobs' file, relative to `.polywright/`: on this machine only.
pub const JOBS_FILE: &str = "local/jobs.json";

/// How often a job comes round.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Frequency {
    /// All the time: every session works on it.
    Constant,
    /// About once a day.
    Daily,
    /// About once a week.
    Weekly,
    /// Once for each new item.
    PerItem,
    /// Now and then.
    #[default]
    Occasional,
}

impl Frequency {
    /// The frequency in words: "per item".
    pub fn words(self) -> &'static str {
        match self {
            Self::Constant => "constant",
            Self::Daily => "daily",
            Self::Weekly => "weekly",
            Self::PerItem => "per item",
            Self::Occasional => "occasional",
        }
    }
}

/// What a job needs from the workspace.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Need {
    /// Eyes or hands: the user looks at or edits something, so it needs a
    /// panel.
    #[default]
    Panel,
    /// Only a request: the user asks an agent, in chat or from a button
    /// some panel already has.
    Agent,
}

/// One job that recurs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Job {
    /// Its id: lowercase letters, digits and dashes.
    pub id: String,
    /// What it is called, in a few words: "Tune an enemy".
    pub title: String,
    /// What the user does, in a sentence or two.
    pub what: String,
    /// How often it comes round.
    pub frequency: Frequency,
    /// What it needs from the workspace.
    pub need: Need,
    /// The kinds of items it works on, by id.
    pub kinds: Vec<String>,
    /// The project files it works on, by path.
    pub files: Vec<String>,
    /// The agents it starts, by id.
    pub agents: Vec<String>,
    /// The commands it runs, as the project gives them.
    pub commands: Vec<String>,
}

/// The kinds and agents a project had at some point, by id.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Seen {
    /// The kinds, by id.
    pub kinds: Vec<String>,
    /// The agents, by id.
    pub agents: Vec<String>,
}

impl Seen {
    /// What `now` has that this does not, in words: "the kind enemy", "the
    /// agent sprite-artist".
    pub fn added_in(&self, now: &Seen) -> Vec<String> {
        let kinds = now
            .kinds
            .iter()
            .filter(|kind| !self.kinds.contains(kind))
            .map(|kind| format!("the kind {kind}"));
        let agents = now
            .agents
            .iter()
            .filter(|agent| !self.agents.contains(agent))
            .map(|agent| format!("the agent {agent}"));
        kinds.chain(agents).collect()
    }

    /// This with `other`'s kinds and agents added.
    pub fn with(&self, other: &Seen) -> Seen {
        let mut seen = self.clone();
        for kind in &other.kinds {
            if !seen.kinds.contains(kind) {
                seen.kinds.push(kind.clone());
            }
        }
        for agent in &other.agents {
            if !seen.agents.contains(agent) {
                seen.agents.push(agent.clone());
            }
        }
        seen
    }
}

/// What the job deriver hands back.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobsDerived {
    /// The jobs, the most frequent first.
    pub jobs: Vec<Job>,
    /// What the user should know about them, in a sentence or two.
    #[serde(default)]
    pub notes: String,
}

/// A project's jobs, as kept.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Jobs {
    /// The jobs, the most frequent first.
    pub jobs: Vec<Job>,
    /// What the deriver said the user should know.
    pub notes: String,
    /// The kinds and agents the project had when they were worked out.
    pub seen: Seen,
    /// The kinds and agents the user was last offered a panel update for,
    /// so the same offer is never made twice.
    pub offered: Seen,
    /// The jobs each panel covers, by panel id, as its planner said.
    pub covers: BTreeMap<String, Vec<String>>,
}

impl Jobs {
    /// The jobs `derived` lists, worked out when the project had `seen`.
    pub fn derived(derived: JobsDerived, seen: Seen) -> Self {
        Self {
            jobs: derived.jobs,
            notes: derived.notes,
            offered: seen.clone(),
            seen,
            covers: BTreeMap::new(),
        }
    }

    /// What is wrong with the list, a sentence each: an id that is empty,
    /// badly formed or given twice, a job with no title.
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        let mut ids: Vec<&str> = Vec::new();
        for job in &self.jobs {
            let shaped = !job.id.is_empty()
                && job
                    .id
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
            if !shaped {
                problems.push(format!(
                    "The job id {:?} is not lowercase letters, digits and dashes.",
                    job.id
                ));
            }
            if ids.contains(&job.id.as_str()) {
                problems.push(format!("Two jobs are called {:?}.", job.id));
            }
            ids.push(&job.id);
            if job.title.trim().is_empty() {
                problems.push(format!("The job {:?} has no title.", job.id));
            }
        }
        problems
    }

    /// The jobs that need a panel.
    pub fn panel_jobs(&self) -> impl Iterator<Item = &Job> {
        self.jobs.iter().filter(|job| job.need == Need::Panel)
    }

    /// The list as an agent reads it, one job a line: "- tune-enemy (per
    /// item, needs a panel): Tune an enemy. Adjusts its stats. Kinds: enemy.
    /// Agents: sprite-artist."
    pub fn text(&self) -> String {
        let lines: Vec<String> = self.jobs.iter().map(job_line).collect();
        let mut text = lines.join("\n");
        if !self.notes.trim().is_empty() {
            let _ = write!(text, "\nNotes: {}", self.notes.trim());
        }
        text
    }
}

/// One job in a line.
fn job_line(job: &Job) -> String {
    let need = match job.need {
        Need::Panel => "needs a panel",
        Need::Agent => "a request to an agent",
    };
    let mut line = format!(
        "- {} ({}, {need}): {}.",
        job.id,
        job.frequency.words(),
        job.title.trim().trim_end_matches('.')
    );
    if !job.what.trim().is_empty() {
        let _ = write!(line, " {}", job.what.trim());
    }
    for (label, list) in [
        ("Kinds", &job.kinds),
        ("Files", &job.files),
        ("Agents", &job.agents),
        ("Commands", &job.commands),
    ] {
        if !list.is_empty() {
            let _ = write!(line, " {label}: {}.", list.join(", "));
        }
    }
    line
}

#[cfg(test)]
mod tests;
