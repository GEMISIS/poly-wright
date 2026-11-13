//! A task's run and every run below it, as a tree of agents.
//!
//! An [`AgentBook`] keeps the tree of the run a [`crate::events::Tracker`]
//! follows. The subscription's frames grow it as sub-agents spawn and move
//! it as they change stage, call tools and end; the re-read of the run says
//! which runs below are still going; and [`TREE`], read on a timer, fills
//! in what no frame carries (titles, timings, tokens and cost) and mends
//! anything a dropped frame missed. The book says when it changed, so the
//! watcher sends the tree only then, and at most four times a second.
//!
//! What a run handed in and the end of its log are read apart from the
//! tree, by [`detail`], only for a row the user opens. The work item a
//! fan-out worker runs, which names its row, and the tool a run was in when
//! frames were lost, are read once ([`crate::agent_reads`]).

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use polywright_backend::BackendError;
use polywright_core::agents::{AgentDetail, AgentNode, AgentState, AgentTree, SubtreeTotals};
use polywright_core::provider_errors::without_sent_tags;
use serde::Deserialize;
use serde_json::json;

use crate::events::{cap, cost_micros};
use crate::gql::{Client, GqlError, backend_error, decode};
use crate::inputs::below;
use crate::ops::{Below, Cost, RunState, RunStatus, Specced, StageName, WaitReason};

/// A run and a page of the runs below it, oldest first, with what the tree
/// shows of each.
pub const TREE: &str = "query PolywrightTree($id: ID!, $below: RunInput!, $after: Cursor) {
  run(id: $id) {
    ...PolywrightAgent
    treeStatus {
      rollup { promptTokens completionTokens }
      cost { costUsd costPricedUsd unknownCalls }
      workingSecs workingNow
    }
  }
  below: runs(
    filter: $below
    first: 100
    after: $after
    orderBy: [{ field: STARTED_AT, direction: ASC }]
  ) {
    cursor
    results { ...PolywrightAgent }
  }
}

fragment PolywrightAgent on RunOutput {
  id parentId title blueprintName status error
  currentStage { name }
  waitReason { reason remedy needsAPerson }
  startedAt updatedAt workingSecs
  active { bankedSecs since }
  usage { promptTokens completionTokens }
  cost { costUsd costPricedUsd unknownCalls }
}";

/// What a run handed in, and the end of its current stage's log.
pub const DETAIL: &str = "query PolywrightAgentDetail($id: ID!, $tail: Int) {
  run(id: $id) {
    finalOutput { content truncated }
    logs(stream: OUTPUT, tailBytes: $tail)
  }
}";

/// The most pages of runs below [`TREE`] reads: 1,000 runs.
pub const MAX_TREE_PAGES: usize = 10;

/// How much of the end of a log [`DETAIL`] reads.
pub const LOG_BYTES: u32 = 16 * 1024;

/// The most of an answer [`detail`] passes on, in characters.
pub const OUTPUT_CHARS: usize = 64 * 1024;

/// The working clock in progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Clock {
    /// Seconds banked by spans that have ended.
    pub banked_secs: u64,
    /// When the span in progress began.
    pub since: Option<u64>,
}

/// Tokens, in and out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    /// In, cached ones included.
    pub prompt_tokens: u64,
    /// Out.
    pub completion_tokens: u64,
}

/// One run, as [`TREE`] reads it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRun {
    /// Its id.
    pub id: String,
    /// The run that spawned it.
    pub parent_id: Option<String>,
    /// Its title, once it has one.
    pub title: Option<String>,
    /// The graph it runs.
    #[serde(default)]
    pub blueprint_name: String,
    /// Where it stands.
    pub status: RunStatus,
    /// What went wrong, when it failed.
    pub error: Option<String>,
    /// The stage it is in.
    pub current_stage: Option<StageName>,
    /// Why it is parked, when it is.
    pub wait_reason: Option<WaitReason>,
    /// When it started, in unix seconds.
    pub started_at: Option<u64>,
    /// When it last changed, in unix seconds.
    pub updated_at: Option<u64>,
    /// The seconds it worked.
    #[serde(default)]
    pub working_secs: u64,
    /// The working span in progress.
    pub active: Option<Clock>,
    /// Its tokens.
    pub usage: Option<Usage>,
    /// What it cost.
    pub cost: Option<Cost>,
    /// What its whole subtree added up to: read for the task's run alone.
    #[serde(default)]
    pub tree_status: Option<TreeStatus>,
}

/// A run's subtree summed, as [`TREE`] reads it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeStatus {
    /// Its tokens.
    pub rollup: Usage,
    /// What it cost.
    pub cost: Cost,
    /// The seconds its runs worked between them.
    pub working_secs: u64,
    /// How many of its runs are working now.
    pub working_now: u32,
}

/// A page of runs below.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AgentPage {
    /// Where the next page starts; `None` on the last.
    pub cursor: Option<String>,
    /// The runs.
    pub results: Vec<AgentRun>,
}

/// `{ run, below }` from [`TREE`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TreeData {
    /// The run, or `None` when there is no such run.
    pub run: Option<AgentRun>,
    /// A page of the runs below it.
    pub below: AgentPage,
}

/// A run's whole tree as [`fetch`] read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fetched {
    /// The run itself.
    pub root: Option<AgentRun>,
    /// Every run below it that was read, oldest first.
    pub below: Vec<AgentRun>,
    /// Whether every page was read.
    pub whole: bool,
    /// When it was read, in unix seconds.
    pub read_at: u64,
}

/// Read `run` and every run below it, page by page.
pub async fn fetch(client: &Client, run: &str, timeout: Duration) -> Result<Fetched, GqlError> {
    let mut fetched = Fetched {
        root: None,
        below: Vec::new(),
        whole: false,
        read_at: unix_now(),
    };
    let mut after: Option<String> = None;
    for _ in 0..MAX_TREE_PAGES {
        let variables = json!({ "id": run, "below": below(run), "after": after });
        let page: TreeData = decode(client.request(TREE, variables, timeout).await?)?;
        fetched.root = page.run;
        fetched.below.extend(page.below.results);
        after = page.below.cursor;
        if after.is_none() {
            fetched.whole = true;
            break;
        }
    }
    Ok(fetched)
}

/// Now, in unix seconds.
fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// The answer as [`DETAIL`] reads it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Answer {
    /// The answer itself.
    pub content: String,
    /// Whether Leviath cut it to fit.
    #[serde(default)]
    pub truncated: bool,
}

/// A run, as [`DETAIL`] reads it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Detailed {
    /// Its answer, once it handed one in.
    pub final_output: Option<Answer>,
    /// The end of its current stage's log.
    #[serde(default)]
    pub logs: String,
}

/// `{ run }` from [`DETAIL`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct DetailData {
    /// The run, or `None` when there is no such run.
    pub run: Option<Detailed>,
}

/// What `run` handed in, cut to [`OUTPUT_CHARS`], and the last
/// [`LOG_BYTES`] of its current stage's log.
pub async fn detail(
    client: &Client,
    run: &str,
    timeout: Duration,
) -> Result<AgentDetail, BackendError> {
    let variables = json!({ "id": run, "tail": LOG_BYTES });
    let data: DetailData = client
        .request(DETAIL, variables, timeout)
        .await
        .and_then(decode)
        .map_err(backend_error)?;
    let found = data
        .run
        .ok_or_else(|| BackendError::NotFound(format!("no Leviath run {run}")))?;
    let (output, output_cut) = match found.final_output {
        Some(answer) => {
            let shown = cap(&answer.content, OUTPUT_CHARS);
            let cut = answer.truncated || shown != answer.content;
            (Some(shown), cut)
        }
        None => (None, false),
    };
    Ok(AgentDetail {
        output,
        output_cut,
        log: found.logs,
    })
}

/// An agent's state for a run in `status`, parked as `wait` says.
pub fn agent_state(status: RunStatus, wait: Option<&WaitReason>) -> AgentState {
    match status {
        RunStatus::Starting => AgentState::Starting,
        RunStatus::Running | RunStatus::Unknown => AgentState::Running,
        RunStatus::WaitingInput if wait.is_some_and(|wait| wait.needs_a_person) => {
            AgentState::NeedsYou
        }
        RunStatus::WaitingInput | RunStatus::Paused => AgentState::Waiting,
        RunStatus::Complete | RunStatus::CompleteInteractive => AgentState::Done,
        RunStatus::Error => AgentState::Failed,
        RunStatus::Cancelled => AgentState::Stopped,
    }
}

/// What a run in `state` says beside its status: what it waits for, or
/// what went wrong.
fn note(state: AgentState, wait: Option<&WaitReason>, error: Option<&str>) -> Option<String> {
    let note = match state {
        AgentState::NeedsYou | AgentState::Waiting => wait.and_then(|wait| wait.remedy.clone()),
        AgentState::Failed => error.map(without_sent_tags),
        _ => None,
    };
    note.map(|note| cap(&note, 200))
}

/// What to call a run: the work item it runs, for a fan-out worker, else
/// its title, else its graph's name, else its id.
fn label(item: Option<&str>, title: Option<&str>, blueprint: &str, run: &str) -> String {
    let found = named(item).or(named(title)).or(named(Some(blueprint)));
    found.unwrap_or(run).to_string()
}

/// `name`, trimmed, unless that leaves nothing.
fn named(name: Option<&str>) -> Option<&str> {
    name.map(str::trim).filter(|name| !name.is_empty())
}

/// The tree of one run, as frames, re-reads and [`TREE`] built it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentBook {
    /// The run at its root: the task's run.
    root: String,
    /// Every run in it, by id.
    nodes: BTreeMap<String, AgentNode>,
    /// The runs in the order they joined.
    order: Vec<String>,
    /// Runs below still going that the last re-read counted but did not
    /// list, past the page it reads.
    unlisted: u32,
    /// The work item each fan-out worker runs, by run.
    items: BTreeMap<String, String>,
    /// The runs whose spec was read, so whose work item is known or known
    /// to be none.
    placed: BTreeSet<String>,
    /// Whether it changed since it was last taken.
    dirty: bool,
}

impl AgentBook {
    /// A book for the tree under `root`, holding only it.
    pub fn new(root: &str) -> Self {
        let mut book = Self {
            root: root.to_string(),
            nodes: BTreeMap::new(),
            order: Vec::new(),
            unlisted: 0,
            items: BTreeMap::new(),
            placed: BTreeSet::new(),
            dirty: false,
        };
        book.join(AgentNode::new(root, None, root));
        book
    }

    /// Whether `run` is in the tree.
    pub fn contains(&self, run: &str) -> bool {
        self.nodes.contains_key(run)
    }

    /// What `run` is called in the tree (its title, its work item, or its
    /// graph's name), when the tree holds it.
    pub fn label(&self, run: &str) -> Option<&str> {
        self.nodes.get(run).map(|node| node.label.as_str())
    }

    /// Add `node`, which is not in the tree yet.
    fn join(&mut self, node: AgentNode) {
        self.order.push(node.run.clone());
        self.nodes.insert(node.run.clone(), node);
        self.dirty = true;
    }

    /// Change the node of `run`, if the tree holds it, noting whether that
    /// changed anything.
    fn edit(&mut self, run: &str, change: impl FnOnce(&mut AgentNode)) {
        let Some(node) = self.nodes.get_mut(run) else {
            return;
        };
        let before = node.clone();
        change(node);
        self.dirty |= *node != before;
    }

    /// `run` spawned below `parent`, at `at`, running `blueprint`; `spec`,
    /// when the frame read it, says what it runs.
    pub fn spawned(
        &mut self,
        run: &str,
        parent: &str,
        blueprint: &str,
        at: Option<u64>,
        spec: Option<&Specced>,
    ) {
        if !self.contains(run) {
            let node = AgentNode::new(run, Some(parent), &label(None, None, blueprint, run));
            self.join(AgentNode {
                started_at: at,
                ..node
            });
        }
        if let Some(spec) = spec.filter(|spec| spec.spec.is_some()) {
            self.place(run, spec.work_item());
        }
        self.edit(run, |node| {
            node.parent = Some(parent.to_string());
            if !node.state.is_terminal() {
                node.state = AgentState::Starting;
            }
        });
    }

    /// `run` is now in `status`, in `stage`, parked as `wait` says.
    pub fn status(
        &mut self,
        run: &str,
        status: RunStatus,
        stage: &str,
        wait: Option<&WaitReason>,
        title: Option<&str>,
    ) {
        let state = agent_state(status, wait);
        let named = self.items.contains_key(run);
        let title = title.filter(|title| !title.trim().is_empty() && !named);
        self.edit(run, |node| {
            node.state = state;
            node.note = note(state, wait, None);
            if let Some(title) = title {
                node.label = title.trim().to_string();
            }
            moved_to(node, Some(stage));
        });
    }

    /// `run` entered stage `to`.
    pub fn stage(&mut self, run: &str, to: &str) {
        self.edit(run, |node| moved_to(node, Some(to)));
    }

    /// `run` called `tool`.
    pub fn tool(&mut self, run: &str, tool: &str) {
        self.edit(run, |node| node.tool = Some(tool.to_string()));
    }

    /// `run`'s journal says it called `tool` last, as read after frames were
    /// lost: taken unless it ended meanwhile or a frame named a tool since.
    pub fn last_tool(&mut self, run: &str, tool: &str) {
        self.edit(run, |node| {
            if node.tool.is_none() && !node.state.is_terminal() {
                node.tool = Some(tool.to_string());
            }
        });
    }

    /// The runs still going whose tool is not known, the task's included,
    /// in the order they joined.
    pub fn toolless(&self) -> Vec<String> {
        let unknown = |node: &&AgentNode| !node.state.is_terminal() && node.tool.is_none();
        let nodes = self.order.iter().filter_map(|run| self.nodes.get(run));
        nodes.filter(unknown).map(|node| node.run.clone()).collect()
    }

    /// `run`'s spec was read: it runs `item`, or, with `None`, no work item.
    /// A worker's row is named by its item from then on.
    pub fn place(&mut self, run: &str, item: Option<&str>) {
        self.placed.insert(run.to_string());
        let Some(item) = named(item) else {
            return;
        };
        self.items.insert(run.to_string(), item.to_string());
        self.edit(run, |node| node.label = item.to_string());
    }

    /// The runs below the task's whose spec is not read yet, in the order
    /// they joined.
    pub fn unplaced(&self) -> Vec<String> {
        let unread = |run: &&String| **run != self.root && !self.placed.contains(*run);
        self.order.iter().filter(unread).cloned().collect()
    }

    /// `run` ended in `status`, at `at`.
    pub fn completed(
        &mut self,
        run: &str,
        status: RunStatus,
        error: Option<&str>,
        at: Option<u64>,
    ) {
        let state = Some(agent_state(status, None))
            .filter(|state| state.is_terminal())
            .unwrap_or(AgentState::Done);
        self.edit(run, |node| ended(node, state, error, at));
    }

    /// The task's run as it was just read.
    pub fn root_read(&mut self, run: &RunState) {
        let root = self.root.clone();
        let stage = run.current_stage.as_ref().map(|stage| stage.name.as_str());
        self.status(
            &root,
            run.status,
            stage.unwrap_or(""),
            run.wait_reason.as_ref(),
            run.title.as_deref(),
        );
        if run.status.is_terminal() {
            let state = agent_state(run.status, None);
            self.edit(&root, |node| ended(node, state, run.error.as_deref(), None));
        }
    }

    /// The runs below the task's still going, as a re-read listed them:
    /// those it lists are going, and when it lists every one, those it
    /// leaves out have ended.
    pub fn listed(&mut self, below: &Below) {
        let going: BTreeSet<&str> = below.results.iter().map(|run| run.id.as_str()).collect();
        let whole = usize::try_from(below.total).unwrap_or(usize::MAX) <= going.len();
        let root = self.root.clone();
        for run in &going {
            match self.contains(run) {
                true => self.edit(run, |node| {
                    if node.state.is_terminal() {
                        node.state = AgentState::Running;
                    }
                }),
                false => {
                    let node = AgentNode {
                        state: AgentState::Running,
                        ..AgentNode::new(run, Some(&root), run)
                    };
                    self.join(node);
                }
            }
        }
        let others: Vec<String> = self
            .order
            .iter()
            .filter(|run| **run != root && !going.contains(run.as_str()))
            .cloned()
            .collect();
        let mut left = 0u32;
        for run in others {
            let going_on = self
                .nodes
                .get(&run)
                .is_some_and(|node| !node.state.is_terminal());
            match (going_on, whole) {
                (true, true) => self.edit(&run, |node| ended(node, AgentState::Done, None, None)),
                (true, false) => left = left.saturating_add(1),
                (false, _) => {}
            }
        }
        let listed = u32::try_from(going.len()).unwrap_or(u32::MAX);
        self.unlisted = below.total.saturating_sub(listed).saturating_sub(left);
    }

    /// The run and the runs below it as [`fetch`] read them.
    pub fn fetched(&mut self, fetched: &Fetched) {
        let root = self.root.clone();
        let runs = fetched.root.iter().chain(&fetched.below);
        for run in runs {
            let parent = match run.id == root {
                true => None,
                false => Some(run.parent_id.clone().unwrap_or_else(|| root.clone())),
            };
            if !self.contains(&run.id) {
                self.join(AgentNode::new(&run.id, parent.as_deref(), &run.id));
            }
            let item = self.items.get(&run.id).cloned();
            self.edit(&run.id, |node| {
                read_into(node, run, parent, item.as_deref());
                if let Some(status) = &run.tree_status {
                    node.subtree = Some(subtree(status, fetched.read_at));
                }
            });
        }
        if fetched.whole {
            self.unlisted = 0;
        }
    }

    /// How many runs below the task's are still going.
    pub fn running_below(&self) -> u32 {
        let below = self.nodes.values().filter(|node| node.run != self.root);
        let going = below.filter(|node| !node.state.is_terminal()).count();
        u32::try_from(going)
            .unwrap_or(u32::MAX)
            .saturating_add(self.unlisted)
    }

    /// Whether it changed since it was last taken.
    pub fn dirty(&self) -> bool {
        self.dirty
    }

    /// The tree, in the order its runs joined, marking it taken.
    pub fn take(&mut self) -> AgentTree {
        self.dirty = false;
        let nodes = self.order.iter().filter_map(|run| self.nodes.get(run));
        AgentTree {
            nodes: nodes.cloned().collect(),
        }
    }
}

/// `node` is in `stage` now: a new stage forgets the last stage's tool.
fn moved_to(node: &mut AgentNode, stage: Option<&str>) {
    let stage = stage.filter(|stage| !stage.is_empty()).map(str::to_string);
    if stage.is_some() && stage != node.stage {
        node.stage = stage;
        node.tool = None;
    }
}

/// `node` ended in `state` at `at`.
fn ended(node: &mut AgentNode, state: AgentState, error: Option<&str>, at: Option<u64>) {
    node.state = state;
    node.tool = None;
    node.note = note(state, None, error);
    node.working_since = None;
    if node.ended_at.is_none() {
        node.ended_at = at;
    }
}

/// Take what [`TREE`] read of `run` into `node`, a worker on `item` when it
/// is one.
fn read_into(node: &mut AgentNode, run: &AgentRun, parent: Option<String>, item: Option<&str>) {
    let wait = run.wait_reason.as_ref();
    let state = agent_state(run.status, wait);
    node.parent = parent;
    node.label = label(item, run.title.as_deref(), &run.blueprint_name, &run.id);
    node.state = state;
    node.note = note(state, wait, run.error.as_deref());
    let stage = run.current_stage.as_ref().map(|stage| stage.name.as_str());
    moved_to(node, stage);
    node.started_at = run.started_at.or(node.started_at);
    node.ended_at = match state.is_terminal() {
        true => run.updated_at.or(node.ended_at),
        false => None,
    };
    if state.is_terminal() {
        node.tool = None;
    }
    let clock = run.active.filter(|_| !state.is_terminal());
    node.working_secs = clock.map_or(run.working_secs, |clock| clock.banked_secs);
    node.working_since = clock.and_then(|clock| clock.since);
    node.tokens = run.usage.map_or(node.tokens, |usage| {
        usage.prompt_tokens.saturating_add(usage.completion_tokens)
    });
    let cost = run.cost.as_ref();
    let usd = |usd: Option<&String>| usd.map(String::as_str).and_then(cost_micros);
    node.cost_micros = cost.and_then(|cost| usd(cost.cost_usd.as_ref()));
    let priced = cost.and_then(|cost| usd(cost.cost_priced_usd.as_ref()));
    node.priced_micros = priced.unwrap_or(0);
    // Leviath's rule: no whole cost means some call's cost is unknown. A call
    // still in flight is not unknown, so `costIsExact` is not read.
    node.unpriced = cost.is_some_and(Cost::is_unknown);
}

/// What [`TREE`] read of a run's subtree, as read at `read_at`.
fn subtree(status: &TreeStatus, read_at: u64) -> SubtreeTotals {
    let cost = &status.cost;
    let usd = |usd: Option<&String>| usd.map(String::as_str).and_then(cost_micros);
    SubtreeTotals {
        working_secs: status.working_secs,
        working_now: status.working_now,
        read_at,
        tokens: status
            .rollup
            .prompt_tokens
            .saturating_add(status.rollup.completion_tokens),
        cost_micros: usd(cost.cost_usd.as_ref()),
        priced_micros: usd(cost.cost_priced_usd.as_ref()).unwrap_or(0),
        unpriced: cost.is_unknown(),
    }
}

#[cfg(test)]
#[path = "agents_tests.rs"]
mod tests;
