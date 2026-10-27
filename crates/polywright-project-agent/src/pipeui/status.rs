//! The project's agents as they stand, live in panels: the `agent_status`
//! source ([`StatusHub`]), sent again whenever one is set up, starts or ends
//! a run, or fails; and the `dispatch` sink's busy guard ([`Going`]), which
//! refuses to start an agent on items it is already working on, so a click
//! made twice never starts two runs.
//!
//! The hub never reads the service's state while the service emits: an
//! event that may change an agent only asks for a refresh, which runs on
//! the blocking pool, one at a time, and sends each source its agent's
//! status only when it changed.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use pipeui_core::host::{HostOutput, Named, Subscription};
use pipeui_core::mime::Mime;
use pipeui_core::payload::Payload;
use pipeui_core::wellknown::STATUS;
use polywright_core::TaskId;
use polywright_core::pipe_items::key_text;
use polywright_core::pipe_status::{AgentRun, AgentState, AgentStatus, LastRun};
use polywright_core::task::{ChangedFile, FileChange, TaskDisposition, TaskRecord, TaskStatus};
use polywright_core::worker::Event;

use super::{PanelDispatch, lock, with_service};
use crate::service::Service;

/// `status` on the `agent_status` source's ports.
pub(crate) fn status_outputs(status: &AgentStatus) -> Vec<Named> {
    status
        .ports()
        .into_iter()
        .map(|(port, value)| {
            let payload = match port {
                "status" => {
                    Payload::json_as(Mime::parse(STATUS).expect("a well-known type"), &value)
                }
                _ => Payload::json(&value),
            };
            Named {
                port: port.to_owned(),
                payload,
            }
        })
        .collect()
}

/// One live `agent_status` source.
struct Watcher {
    /// The agent it shows.
    agent: String,
    /// Where its values go.
    output: HostOutput,
    /// What it last sent.
    last: Mutex<Option<AgentStatus>>,
    /// Cleared when its subscription ends.
    live: AtomicBool,
}

impl Watcher {
    /// Send `status` when it is not what was sent last.
    fn send(&self, status: AgentStatus) {
        let mut last = lock(&self.last);
        if !self.live.load(Ordering::SeqCst) || last.as_ref() == Some(&status) {
            return;
        }
        (self.output)(Ok(status_outputs(&status)));
        *last = Some(status);
    }
}

/// A live source's subscription.
struct Watching(Arc<Watcher>);

impl Subscription for Watching {
    fn cancel(&self) {
        self.0.live.store(false, Ordering::SeqCst);
    }
}

/// Every live `agent_status` source, and each agent's latest runs that ended.
#[derive(Default)]
pub(crate) struct StatusHub {
    /// The sources, while they are live.
    watchers: Mutex<Vec<Arc<Watcher>>>,
    /// Each agent's latest runs that ended this session, newest first, by
    /// agent ([`RECENT`] at most).
    last: Mutex<BTreeMap<String, Vec<LastRun>>>,
    /// Refreshes asked for.
    asked: Mutex<Asked>,
}

impl StatusHub {
    /// Watch `agent` for a source, sending to `output`.
    pub(crate) fn watch(
        &self,
        agent: &str,
        output: HostOutput,
    ) -> (Box<dyn Subscription>, AgentWatch) {
        let watcher = Arc::new(Watcher {
            agent: agent.to_owned(),
            output,
            last: Mutex::new(None),
            live: AtomicBool::new(true),
        });
        let mut watchers = lock(&self.watchers);
        watchers.retain(|known| known.live.load(Ordering::SeqCst));
        watchers.push(Arc::clone(&watcher));
        let first = AgentWatch(Arc::clone(&watcher));
        (Box::new(Watching(watcher)), first)
    }

    /// Send each live source its agent's status as `status_of` says, when
    /// it changed.
    pub(crate) fn refresh(&self, status_of: &dyn Fn(&str) -> AgentStatus) {
        let watchers: Vec<Arc<Watcher>> = {
            let mut watchers = lock(&self.watchers);
            watchers.retain(|watcher| watcher.live.load(Ordering::SeqCst));
            watchers.clone()
        };
        // Each agent is asked once, however many sources show it.
        let mut statuses: BTreeMap<String, AgentStatus> = BTreeMap::new();
        for watcher in watchers {
            let agent = &watcher.agent;
            let status = statuses
                .entry(agent.clone())
                .or_insert_with(|| status_of(agent));
            watcher.send(status.clone());
        }
    }

    /// Note that `record`'s run ended, when it did, as its agent's last: with
    /// what it says it did, what changed and what was noted.
    pub(crate) fn ended(&self, record: &TaskRecord) {
        let outcome = match &record.status {
            TaskStatus::Succeeded => "succeeded",
            TaskStatus::Failed { .. } => "failed",
            TaskStatus::Cancelled => "cancelled",
            _ => return,
        };
        let result = record.result.as_ref();
        let files = result.map(|result| result.changed_files.as_slice());
        let last = LastRun {
            task: record.id.0.clone(),
            title: record.title.clone(),
            outcome: outcome.to_owned(),
            cost_micros: result.and_then(|result| result.cost_micros),
            summary: result
                .map(|result| clip(&result.summary, SUMMARY_BYTES))
                .unwrap_or_default(),
            undone: matches!(
                record.disposition,
                TaskDisposition::Undone | TaskDisposition::Discarded
            ),
            diff: diff_words(files.unwrap_or_default()),
            areas: areas_of(files.unwrap_or_default()),
            notes: result
                .map(|result| result.notes.clone())
                .unwrap_or_default(),
        };
        let mut all = lock(&self.last);
        let runs = all.entry(record.specialist.clone()).or_default();
        // A run updated again after it ended is replaced where it stands;
        // only a new one goes in front.
        match runs.iter_mut().find(|run| run.task == last.task) {
            Some(known) => *known = last,
            None => {
                runs.insert(0, last);
                runs.truncate(RECENT);
            }
        }
    }

    /// `agent`'s latest runs that ended, newest first.
    pub(crate) fn recent(&self, agent: &str) -> Vec<LastRun> {
        lock(&self.last).get(agent).cloned().unwrap_or_default()
    }

    /// Ask for a refresh: `true` when none is running, and the caller is
    /// to run one ([`StatusHub::drain`]); a refresh running takes it.
    fn want(&self) -> bool {
        let mut asked = lock(&self.asked);
        asked.wanted = true;
        !std::mem::replace(&mut asked.running, true)
    }

    /// Run refreshes with `status_of` until none is wanted.
    fn drain(&self, status_of: &dyn Fn(&str) -> AgentStatus) {
        loop {
            {
                let mut asked = lock(&self.asked);
                if !asked.wanted {
                    asked.running = false;
                    return;
                }
                asked.wanted = false;
            }
            self.refresh(status_of);
        }
    }
}

/// Refreshes asked for and not yet done.
#[derive(Debug, Default)]
struct Asked {
    /// Whether one is wanted.
    wanted: bool,
    /// Whether one is running (it takes what is wanted).
    running: bool,
}

/// A new source's watcher, for its first value.
pub(crate) struct AgentWatch(Arc<Watcher>);

impl AgentWatch {
    /// Send its first value.
    pub(crate) fn first(&self, status: AgentStatus) {
        self.0.send(status);
    }

    /// The agent it watches.
    pub(crate) fn agent(&self) -> &str {
        &self.0.agent
    }
}

/// Whether `event` may change how an agent stands: a task's record or
/// list, the agents, a design's outcome, or setup's progress.
fn moves_agents(event: &Event) -> bool {
    matches!(
        event,
        Event::TaskUpdated(_)
            | Event::Tasks(_)
            | Event::Agents(_)
            | Event::SpecialistProposed { .. }
            | Event::MessageAdded { .. }
            | Event::CreationProgress(_)
    )
}

/// What one dispatch is: its agent, its items and its target.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct DispatchKey {
    /// The agent.
    agent: String,
    /// The items, sorted.
    items: Vec<String>,
    /// The item its output fills.
    target: Option<String>,
}

impl DispatchKey {
    /// The key of `dispatch`.
    fn of(dispatch: &PanelDispatch) -> Self {
        let mut items: Vec<String> = dispatch.request.items.iter().map(key_text).collect();
        items.sort();
        Self {
            agent: dispatch.agent.clone(),
            items,
            target: dispatch.request.target.as_ref().map(key_text),
        }
    }
}

/// The runs panels started, by what they were started on, for the busy
/// guard.
#[derive(Debug, Default)]
pub(crate) struct Going(Mutex<BTreeMap<DispatchKey, (TaskId, String)>>);

impl Going {
    /// The run started on what `dispatch` asks for that `live` says is
    /// still going: its task and title.
    pub(crate) fn of(
        &self,
        dispatch: &PanelDispatch,
        live: impl Fn(&TaskId) -> bool,
    ) -> Option<(TaskId, String)> {
        let mut going = lock(&self.0);
        going.retain(|_, (task, _)| live(task));
        going.get(&DispatchKey::of(dispatch)).cloned()
    }

    /// Note that `task`, titled `title`, was started on what `dispatch`
    /// asks for.
    pub(crate) fn started(&self, dispatch: &PanelDispatch, task: TaskId, title: String) {
        lock(&self.0).insert(DispatchKey::of(dispatch), (task, title));
    }
}

/// What a panel's dispatch came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Dispatched {
    /// It started a task: its id and title.
    Started(TaskId, String),
    /// A task on the same items was going already: its id and title.
    Going(TaskId, String),
}

impl Service {
    /// How `agent` stands now: ready when it is one of the project's own or
    /// a built-in agent, being set up while it is designed or waits for the
    /// user, failed when its design failed, missing otherwise; with the
    /// runs it has going and its last that ended.
    pub(crate) fn agent_status(&self, agent: &str) -> AgentStatus {
        let (starting, failed, tasks) = {
            let state = self.state();
            let starting = state
                .starting_agents
                .get(agent)
                .map(|agent| agent.name.clone());
            let failed = state.failed_agents.get(agent).cloned();
            let tasks: Vec<AgentRun> = state
                .tasks
                .values()
                .map(|live| &live.record)
                .filter(|record| record.specialist == agent && !record.status.is_terminal())
                .map(run_of)
                .collect();
            (starting, failed, tasks)
        };
        let own = self.project_specialist(agent).map(|known| known.name);
        let built_in = self
            .catalog
            .specialist(agent)
            .map(|known| known.name.clone());
        let mut status = AgentStatus::missing(agent);
        let (state, name) = match (own.or(built_in), starting, failed) {
            (Some(name), _, _) => (AgentState::Ready, Some(name)),
            (None, Some(name), _) => (AgentState::BeingSetUp, Some(name)),
            (None, None, Some((name, why))) => {
                status.why = Some(why);
                (AgentState::Failed, Some(name))
            }
            (None, None, None) => (AgentState::Missing, None),
        };
        status.state = state;
        status.name = name;
        status.running = tasks.len();
        status.tasks = tasks;
        status.recent = self.pipeui.statuses.recent(agent);
        status.last = status.recent.first().cloned();
        status
    }

    /// Note what `event` says of the agents: a run that ended is its
    /// agent's last, and the sources are refreshed off this thread.
    pub(crate) fn status_observe(&self, event: &Event) {
        if let Event::TaskUpdated(record) = event {
            self.pipeui.statuses.ended(record);
        }
        // Before the driver starts no source is live: there is nothing to
        // refresh.
        let Some(weak) = self.pipeui.service.get().cloned() else {
            return;
        };
        if moves_agents(event) && self.pipeui.statuses.want() {
            self.pipeui
                .jobs
                .run("refreshing an agent's status", move || refresh_with(&weak));
        }
    }

    /// The task already going on what `dispatch` asks for, when one is.
    pub(crate) fn dispatch_going(&self, dispatch: &PanelDispatch) -> Option<(TaskId, String)> {
        let live = |task: &TaskId| {
            let state = self.state();
            let record = state.tasks.get(task).map(|live| &live.record);
            record.is_some_and(|record| !record.status.is_terminal())
        };
        self.pipeui.going.of(dispatch, live)
    }

    /// Start `dispatch` from the panel `panel`, unless a run on the same
    /// items is going.
    pub(crate) fn dispatch_once(
        self: &Arc<Self>,
        panel: &str,
        dispatch: PanelDispatch,
    ) -> Result<Dispatched, String> {
        if let Some((task, title)) = self.dispatch_going(&dispatch) {
            return Ok(Dispatched::Going(task, title));
        }
        let (task, title) = self.dispatch_items(panel, dispatch.clone())?;
        self.pipeui
            .going
            .started(&dispatch, task.clone(), title.clone());
        Ok(Dispatched::Started(task, title))
    }
}

/// Refresh the sources of the service `weak` names, until none is wanted.
fn refresh_with(weak: &Weak<Service>) {
    with_service(weak, |service| {
        let status_of = |agent: &str| service.agent_status(agent);
        service.pipeui.statuses.drain(&status_of);
    });
}

/// How many ended runs of an agent a panel is told of.
const RECENT: usize = 10;

/// The most of a run's own summary a panel is told of, in bytes.
const SUMMARY_BYTES: usize = 2048;

/// `text` cut to at most `max` bytes at a character boundary, with an
/// ellipsis when it was cut.
fn clip(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let kept: String = text
        .char_indices()
        .take_while(|(at, ch)| at + ch.len_utf8() <= max)
        .map(|(_, ch)| ch)
        .collect();
    format!("{kept}...")
}

/// `files` counted by how they changed, in words: "2 edited, 1 added".
fn diff_words(files: &[ChangedFile]) -> String {
    let count = |wanted: FileChange| files.iter().filter(|file| file.change == wanted).count();
    let counts = [
        (count(FileChange::Modified), "edited"),
        (count(FileChange::Added), "added"),
        (count(FileChange::Deleted), "deleted"),
        (count(FileChange::Other), "changed"),
    ];
    let said: Vec<String> = counts
        .iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, what)| format!("{n} {what}"))
        .collect();
    said.join(", ")
}

/// The top-level folders `files` are in, sorted, each once; `.` for a file
/// at the project's top.
fn areas_of(files: &[ChangedFile]) -> Vec<String> {
    let areas: BTreeSet<String> = files
        .iter()
        .map(|file| match file.path.split_once('/') {
            Some((top, _)) => top.to_owned(),
            None => ".".to_owned(),
        })
        .collect();
    areas.into_iter().collect()
}

/// `record`'s run as an agent's run going.
fn run_of(record: &TaskRecord) -> AgentRun {
    let plan = record
        .landing
        .as_ref()
        .and_then(|landing| landing.items.as_ref());
    AgentRun {
        task: record.id.0.clone(),
        title: record.title.clone(),
        items: plan
            .map(|plan| plan.from.iter().map(key_text).collect())
            .unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests;
