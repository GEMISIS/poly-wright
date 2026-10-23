//! An agent's live state as panels see it: what an `agent_status` source
//! emits ([`AgentStatus`]), and what a `dispatch` sink says of a run it
//! started or refused ([`DispatchState`]).
//!
//! A panel never says an agent is "being set up" in static text: it binds
//! its badge to the source's `status`, its buttons' `busy` and `disabled`
//! to the source's ports of those names, and the source sends them again
//! whenever the agent is set up, starts or ends a run, or fails.

use pipeui_core::wellknown::{Level, Status};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Where an agent stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentState {
    /// It can be started.
    Ready,
    /// The project is still designing it, or it waits for the user.
    BeingSetUp,
    /// The project has no such agent.
    Missing,
    /// Setting it up failed.
    Failed,
}

/// One of an agent's runs still going.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRun {
    /// Its task's id.
    pub task: String,
    /// Its task's title.
    pub title: String,
    /// The items it works on, by key.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<String>,
}

/// An agent's last run that ended.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastRun {
    /// Its task's id.
    pub task: String,
    /// Its task's title.
    pub title: String,
    /// How it ended: `succeeded`, `failed` or `cancelled`.
    pub outcome: String,
    /// What it cost, in millionths of a US dollar, when that is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_micros: Option<u64>,
    /// What the run says it did, in its own words.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary: String,
    /// What changed, counted from the files: "2 edited, 1 added".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub diff: String,
    /// The top-level folders the changed files are in (`crates`, `docs`), or
    /// `.` for the project's own top level.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub areas: Vec<String>,
    /// Whether its changes were taken back (undone or discarded), so what
    /// `diff` and `areas` say is no longer in the project.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub undone: bool,
    /// What PolyWright noted while collecting the result: problems, and
    /// anything the run did beyond its focus.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

/// What an `agent_status` source emits on `value`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentStatus {
    /// The agent, by id.
    pub agent: String,
    /// Its name, when the project knows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Where it stands.
    pub state: AgentState,
    /// Why, when it failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// How many of its runs are going.
    pub running: usize,
    /// Its runs still going.
    pub tasks: Vec<AgentRun>,
    /// Its last run that ended this session, when one did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<LastRun>,
    /// Its latest runs that ended this session, newest first, the last
    /// among them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent: Vec<LastRun>,
}

impl AgentStatus {
    /// The status `agent` has when nothing more is known: missing, idle.
    pub fn missing(agent: &str) -> Self {
        Self {
            agent: agent.to_owned(),
            name: None,
            state: AgentState::Missing,
            why: None,
            running: 0,
            tasks: Vec::new(),
            last: None,
            recent: Vec::new(),
        }
    }

    /// What it is called: its name, or its id.
    fn called(&self) -> &str {
        self.name.as_deref().unwrap_or(&self.agent)
    }

    /// Whether a run is going.
    pub fn busy(&self) -> bool {
        self.running > 0
    }

    /// Whether it can't be started: it is not ready.
    pub fn disabled(&self) -> bool {
        self.state != AgentState::Ready
    }

    /// It as a badge's status: its level, a short label, and its last run
    /// (with what it cost) on hover.
    pub fn badge(&self) -> Status {
        let called = self.called();
        let (level, text) = match self.state {
            AgentState::Ready if self.busy() => (
                Level::Pending,
                match self.running {
                    1 => format!("{called}: working"),
                    many => format!("{called}: {many} runs going"),
                },
            ),
            AgentState::Ready => (Level::Ok, format!("{called}: ready")),
            AgentState::BeingSetUp => (Level::Pending, format!("{called}: being set up")),
            AgentState::Missing => (Level::Error, format!("{called}: not set up")),
            AgentState::Failed => (Level::Error, format!("{called}: setup failed")),
        };
        let mut detail: Vec<String> = self.tasks.iter().map(|run| run.title.clone()).collect();
        detail.extend(self.why.clone());
        detail.extend(self.last.as_ref().map(last_words));
        Status {
            level,
            text,
            detail: (!detail.is_empty()).then(|| detail.join("\n")),
        }
    }

    /// It on each of the source's ports: `value`, `status`, `busy` and
    /// `disabled`, as JSON.
    pub fn ports(&self) -> [(&'static str, Value); 4] {
        [
            ("value", json!(self)),
            ("status", json!(self.badge())),
            ("busy", json!(self.busy())),
            ("disabled", json!(self.disabled())),
        ]
    }
}

/// `last` in words: "Last run: Make art (succeeded, $0.12)".
fn last_words(last: &LastRun) -> String {
    let cost = last.cost_micros.map(dollars);
    let said = [Some(last.outcome.clone()), cost];
    let said: Vec<String> = said.into_iter().flatten().collect();
    format!("Last run: {} ({})", last.title, said.join(", "))
}

/// `micros` millionths of a dollar, as "$1.09", or "<$0.01" when less.
pub fn dollars(micros: u64) -> String {
    match micros {
        0 => "$0.00".to_owned(),
        under if under < 10_000 => "<$0.01".to_owned(),
        micros => {
            let cents = (micros + 5_000) / 10_000;
            format!("${}.{:02}", cents / 100, cents % 100)
        }
    }
}

/// What a `dispatch` sink emits on `state` for one value: the run it
/// started, or why it refused it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DispatchState {
    /// Whether it started a run.
    pub started: bool,
    /// Whether the agent is busy with these items: it just started, or a
    /// run on them was going already.
    pub busy: bool,
    /// The run started, or the one already going.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    /// What it says, for a status line.
    pub message: String,
}

impl DispatchState {
    /// It as a badge's status.
    pub fn badge(&self) -> Status {
        let level = match self.started {
            true => Level::Pending,
            false => Level::Warn,
        };
        Status {
            level,
            text: self.message.clone(),
            detail: None,
        }
    }
}

#[cfg(test)]
mod tests;
