//! A task's agents, as a tree: the runs it is made of (a conflict
//! resolver and its workers, one per file, say), the sub-agents each of
//! them spawned, theirs, and so on down.
//!
//! The backend keeps the tree of each run it follows and sends it whole,
//! at most four times a second while it changes
//! ([`crate::worker::Event::TaskAgents`]). A node is small: what the agent
//! is, where it stands, and what it has spent. What it wrote and the end of
//! its logs are read only for a row the user opens ([`AgentDetail`]).
//!
//! ```text
//! Panels for magic-game-demo         Running
//! ▾ Planner            done   1m 12s
//! ▾ Builder            running
//!    ▸ build            running  check · read_files
//!    ▾ docs             done
//!        └ reviewer     done
//! ```

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// Where an agent stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentState {
    /// Spawned, not yet moving.
    #[default]
    Starting,
    /// Working.
    Running,
    /// Parked on something that resolves on its own, such as its own
    /// sub-agents.
    Waiting,
    /// Parked on a person: an approval or a question.
    NeedsYou,
    /// Finished.
    Done,
    /// Stopped with an error.
    Failed,
    /// Stopped from outside.
    Stopped,
}

impl AgentState {
    /// Whether it can no longer change.
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Stopped)
    }

    /// It in a word or two, for a status chip.
    pub fn word(self) -> &'static str {
        match self {
            Self::Starting => "Starting",
            Self::Running => "Running",
            Self::Waiting => "Waiting",
            Self::NeedsYou => "Needs you",
            Self::Done => "Done",
            Self::Failed => "Failed",
            Self::Stopped => "Stopped",
        }
    }
}

/// One agent: one run, in the backend's words.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentNode {
    /// The backend's id for its run.
    pub run: String,
    /// The run that spawned it; `None` for one of the task's own runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// What to call it: its run's title, its graph's name, or what it was
    /// asked to build, such as a panel's id.
    pub label: String,
    /// Where it stands.
    pub state: AgentState,
    /// The stage it is in, as its graph names it, such as `check`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    /// The tool it called last, as the tool is named, such as `read_files`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    /// What it waits for, or what went wrong, in a sentence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// When it started, in unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<u64>,
    /// When it ended, in unix seconds, once it has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<u64>,
    /// The seconds it has actually worked, parked time left out, up to
    /// `working_since`.
    #[serde(default)]
    pub working_secs: u64,
    /// When the span it is working through now began, in unix seconds;
    /// `None` while its clock is stopped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_since: Option<u64>,
    /// The tokens it used, in and out.
    #[serde(default)]
    pub tokens: u64,
    /// What it cost, in millionths of a US dollar; `None` when the backend
    /// could not price it, or has not said yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_micros: Option<u64>,
    /// What the calls the backend priced cost, in millionths of a US
    /// dollar, kept while `cost_micros` is `None` because some were not.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub priced_micros: u64,
    /// Whether some call went unpriced, so what it cost is not known.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unpriced: bool,
    /// What it and every agent below it added up to, as the backend summed
    /// them over its whole subtree: read for one of a task's own runs, so
    /// the task's totals do not stop at the agents the tree holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtree: Option<SubtreeTotals>,
}

/// What a run's whole subtree added up to, as the backend summed it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubtreeTotals {
    /// The seconds its runs had worked between them when it was read.
    pub working_secs: u64,
    /// How many of them were working then: each adds a second a second.
    pub working_now: u32,
    /// When it was read, in unix seconds.
    pub read_at: u64,
    /// The tokens they used, in and out.
    pub tokens: u64,
    /// What they cost, in millionths of a US dollar; `None` once one made a
    /// call nobody priced.
    pub cost_micros: Option<u64>,
    /// What the priced calls cost, in millionths of a US dollar.
    pub priced_micros: u64,
    /// Whether some call went unpriced.
    pub unpriced: bool,
}

impl SubtreeTotals {
    /// The seconds its runs have worked between them by `now`.
    pub fn working(&self, now: u64) -> u64 {
        let live = now.saturating_sub(self.read_at);
        let live = live.saturating_mul(u64::from(self.working_now));
        self.working_secs.saturating_add(live)
    }

    /// What they spent.
    pub fn spend(&self) -> Spend {
        Spend {
            priced_micros: self.cost_micros.unwrap_or(self.priced_micros),
            unpriced: self.unpriced,
            read: true,
        }
    }
}

/// Whether `n` is zero, for leaving it out of what is written.
pub(crate) fn is_zero(n: &u64) -> bool {
    *n == 0
}

impl AgentNode {
    /// A node for `run`, spawned by `parent`, called `label`, starting.
    pub fn new(run: &str, parent: Option<&str>, label: &str) -> Self {
        Self {
            run: run.to_string(),
            parent: parent.map(str::to_string),
            label: label.to_string(),
            ..Self::default()
        }
    }

    /// The seconds since it started, up to `now` (unix seconds) or to when
    /// it ended; `None` before the backend says when it started.
    pub fn elapsed(&self, now: u64) -> Option<u64> {
        let end = match (self.state.is_terminal(), self.ended_at) {
            (true, Some(ended)) => ended,
            _ => now,
        };
        self.started_at.map(|start| end.saturating_sub(start))
    }

    /// The seconds it has worked by `now` (unix seconds).
    pub fn working(&self, now: u64) -> u64 {
        let live = self
            .working_since
            .map_or(0, |since| now.saturating_sub(since));
        self.working_secs.saturating_add(live)
    }

    /// What it spent, as far as the backend has said.
    pub fn spend(&self) -> Spend {
        Spend {
            priced_micros: self.cost_micros.unwrap_or(self.priced_micros),
            unpriced: self.unpriced,
            read: self.cost_micros.is_some() || self.unpriced || self.priced_micros > 0,
        }
    }
}

/// What some agents cost between them, by the backend's rule: unknown, never
/// free, once any of them made a call nobody priced, the priced part still
/// summed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Spend {
    /// What the priced calls cost, in millionths of a US dollar.
    pub priced_micros: u64,
    /// Whether some call went unpriced, so the whole is at least
    /// `priced_micros` and not known past that.
    pub unpriced: bool,
    /// Whether the backend has said what any of them cost.
    pub read: bool,
}

impl Spend {
    /// The whole cost, in millionths of a US dollar; `None` when some call
    /// went unpriced, or nothing was read.
    pub fn micros(&self) -> Option<u64> {
        (self.read && !self.unpriced).then_some(self.priced_micros)
    }

    /// This and `other` together.
    pub fn and(self, other: Spend) -> Spend {
        Spend {
            priced_micros: self.priced_micros.saturating_add(other.priced_micros),
            unpriced: self.unpriced || other.unpriced,
            read: self.read || other.read,
        }
    }
}

/// What a subtree adds up to: an agent and every agent below it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rollup {
    /// How many agents it holds, the one at its top included.
    pub agents: u32,
    /// How many of them are still going.
    pub running: u32,
    /// The seconds they have worked between them.
    pub working_secs: u64,
    /// The tokens they used between them.
    pub tokens: u64,
    /// What they cost between them.
    pub cost: Spend,
}

/// A task's agents: every run it is made of and every run below them.
///
/// Flat, each node naming its parent, in the order the backend lists them
/// (oldest first). A node whose parent is not in the tree is a root.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentTree {
    /// The agents.
    #[serde(default)]
    pub nodes: Vec<AgentNode>,
}

impl AgentTree {
    /// Whether it holds no agent.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// The agent running as `run`.
    pub fn get(&self, run: &str) -> Option<&AgentNode> {
        self.nodes.iter().find(|node| node.run == run)
    }

    /// Whether `node` is a root: no parent, or one the tree does not hold.
    fn is_root(&self, node: &AgentNode) -> bool {
        node.parent
            .as_deref()
            .is_none_or(|parent| self.get(parent).is_none())
    }

    /// The task's own runs, in order.
    pub fn roots(&self) -> Vec<&AgentNode> {
        self.nodes
            .iter()
            .filter(|node| self.is_root(node))
            .collect()
    }

    /// The agents `run` spawned, in order.
    pub fn children(&self, run: &str) -> Vec<&AgentNode> {
        self.nodes
            .iter()
            .filter(|node| node.parent.as_deref() == Some(run) && node.run != run)
            .collect()
    }

    /// `run` and every agent below it, top first, each once.
    pub fn subtree(&self, run: &str) -> Vec<&AgentNode> {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        let mut stack: Vec<&AgentNode> = self.get(run).into_iter().collect();
        while let Some(node) = stack.pop() {
            if !seen.insert(node.run.as_str()) {
                continue;
            }
            out.push(node);
            stack.extend(self.children(&node.run).into_iter().rev());
        }
        out
    }

    /// What `run` and every agent below it add up to, by `now` (unix
    /// seconds). The time, tokens and cost are the backend's own sums over
    /// the whole subtree where it gave them (a task's own runs: its
    /// header), free of the paged tree's cap; elsewhere, and for the count
    /// of agents, they add up the agents the tree holds.
    pub fn rollup(&self, run: &str, now: u64) -> Rollup {
        let mut rollup = Rollup::default();
        for node in self.subtree(run) {
            rollup.agents = rollup.agents.saturating_add(1);
            rollup.running += u32::from(!node.state.is_terminal());
            rollup.working_secs = rollup.working_secs.saturating_add(node.working(now));
            rollup.tokens = rollup.tokens.saturating_add(node.tokens);
            rollup.cost = rollup.cost.and(node.spend());
        }
        if let Some(totals) = self.get(run).and_then(|node| node.subtree) {
            rollup.working_secs = totals.working(now);
            rollup.tokens = totals.tokens;
            rollup.cost = totals.spend();
        }
        rollup
    }

    /// How many agents below the task's own runs are still going: its
    /// sub-agents.
    pub fn sub_agents_running(&self) -> u32 {
        let below = self.nodes.iter().filter(|node| !self.is_root(node));
        let running = below.filter(|node| !node.state.is_terminal()).count();
        u32::try_from(running).unwrap_or(u32::MAX)
    }

    /// Put `tree`, one run's tree as the backend sent it, in place of what
    /// this tree held of that run: every node it names, and everything
    /// below its roots. A run seen before keeps its place; a new one goes
    /// last.
    pub fn graft(&mut self, tree: AgentTree) {
        let mut gone: BTreeSet<String> = tree.nodes.iter().map(|node| node.run.clone()).collect();
        for root in tree.roots() {
            let below = self.subtree(&root.run).into_iter();
            gone.extend(below.map(|node| node.run.clone()));
        }
        let at = tree
            .roots()
            .first()
            .and_then(|root| self.nodes.iter().position(|node| node.run == root.run));
        self.nodes.retain(|node| !gone.contains(&node.run));
        let at = at.map_or(self.nodes.len(), |at| at.min(self.nodes.len()));
        self.nodes.splice(at..at, tree.nodes);
    }

    /// Call the agent running as `run` `label`, if the tree holds it.
    pub fn relabel(&mut self, run: &str, label: &str) {
        let found = self.nodes.iter_mut().find(|node| node.run == run);
        found
            .into_iter()
            .for_each(|node| node.label = label.to_string());
    }
}

/// What one agent wrote, and the end of its logs, read for its row when the
/// user opens it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentDetail {
    /// Its answer, once it handed one in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    /// Whether the answer was cut to fit, by the backend or on the way.
    #[serde(default)]
    pub output_cut: bool,
    /// The end of its current stage's log.
    #[serde(default)]
    pub log: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A node for `run` below `parent`, in `state`.
    fn node(run: &str, parent: Option<&str>, state: AgentState) -> AgentNode {
        AgentNode {
            state,
            ..AgentNode::new(run, parent, run)
        }
    }

    /// Planner (done) and Builder, whose `build` has `check` below it,
    /// which has `deep` below it: four levels.
    fn tree() -> AgentTree {
        let mut planner = node("p", None, AgentState::Done);
        planner.started_at = Some(100);
        planner.ended_at = Some(172);
        planner.working_secs = 60;
        planner.tokens = 1_000;
        planner.cost_micros = Some(20_000);
        let mut builder = node("b", None, AgentState::Waiting);
        builder.working_secs = 5;
        builder.tokens = 10;
        let mut build = node("w1", Some("b"), AgentState::Running);
        build.working_secs = 10;
        build.working_since = Some(190);
        build.tokens = 300;
        build.cost_micros = Some(5_000);
        let mut docs = node("w2", Some("b"), AgentState::Done);
        docs.tokens = 40;
        let check = node("c1", Some("w1"), AgentState::NeedsYou);
        let mut deep = node("d1", Some("c1"), AgentState::Starting);
        deep.cost_micros = Some(1);
        AgentTree {
            nodes: vec![planner, builder, build, docs, check, deep],
        }
    }

    fn runs(nodes: &[&AgentNode]) -> Vec<String> {
        nodes.iter().map(|node| node.run.clone()).collect()
    }

    #[test]
    fn states_say_whether_they_are_over_and_read_as_words() {
        let all = [
            (AgentState::Starting, false, "Starting"),
            (AgentState::Running, false, "Running"),
            (AgentState::Waiting, false, "Waiting"),
            (AgentState::NeedsYou, false, "Needs you"),
            (AgentState::Done, true, "Done"),
            (AgentState::Failed, true, "Failed"),
            (AgentState::Stopped, true, "Stopped"),
        ];
        for (state, terminal, word) in all {
            assert_eq!((state.is_terminal(), state.word()), (terminal, word));
        }
        let json = serde_json::to_string(&AgentState::NeedsYou).unwrap();
        assert_eq!(json, r#""needs_you""#);
    }

    #[test]
    fn a_node_s_time_runs_to_now_until_it_ends() {
        let mut node = node("r", None, AgentState::Running);
        assert_eq!(node.elapsed(500), None);
        node.started_at = Some(100);
        node.ended_at = Some(150);
        assert_eq!(node.elapsed(500), Some(400), "still going: to now");
        node.state = AgentState::Done;
        assert_eq!(node.elapsed(500), Some(50));
        node.ended_at = None;
        assert_eq!(node.elapsed(500), Some(400), "no end known: to now");
        assert_eq!(node.elapsed(50), Some(0));
        node.working_secs = 7;
        assert_eq!(node.working(500), 7);
        node.working_since = Some(490);
        assert_eq!(node.working(500), 17);
        assert_eq!(node.working(400), 7);
    }

    #[test]
    fn a_tree_nests_to_any_depth() {
        let tree = tree();
        assert!(!tree.is_empty() && AgentTree::default().is_empty());
        assert_eq!(runs(&tree.roots()), ["p", "b"]);
        assert_eq!(runs(&tree.children("b")), ["w1", "w2"]);
        assert_eq!(runs(&tree.subtree("b")), ["b", "w1", "c1", "d1", "w2"]);
        assert_eq!(runs(&tree.subtree("missing")), Vec::<String>::new());
        assert_eq!(
            tree.get("d1").map(|node| node.parent.clone()),
            Some(Some("c1".into()))
        );
        assert_eq!(tree.sub_agents_running(), 3, "w1, c1 and d1");
    }

    #[test]
    fn an_agent_whose_parent_is_unknown_is_a_root_and_a_loop_ends() {
        let mut tree = AgentTree {
            nodes: vec![
                node("orphan", Some("gone"), AgentState::Running),
                node("a", Some("b"), AgentState::Running),
                node("b", Some("a"), AgentState::Running),
                node("self", Some("self"), AgentState::Running),
            ],
        };
        assert_eq!(runs(&tree.roots()), ["orphan"]);
        assert_eq!(runs(&tree.subtree("a")), ["a", "b"]);
        assert_eq!(runs(&tree.subtree("self")), ["self"]);
        tree.nodes.truncate(1);
        assert_eq!(tree.sub_agents_running(), 0, "a root is the task's own");
    }

    #[test]
    fn a_subtree_rolls_up_its_time_tokens_and_cost() {
        let tree = tree();
        let priced = |micros| Spend {
            priced_micros: micros,
            unpriced: false,
            read: true,
        };
        assert_eq!(
            tree.rollup("b", 200),
            Rollup {
                agents: 5,
                running: 4,
                working_secs: 5 + 20,
                tokens: 350,
                cost: priced(5_001),
            }
        );
        assert_eq!(
            tree.rollup("p", 200),
            Rollup {
                agents: 1,
                running: 0,
                working_secs: 60,
                tokens: 1_000,
                cost: priced(20_000),
            }
        );
        assert_eq!(tree.rollup("p", 200).cost.micros(), Some(20_000));
        let unread = tree.rollup("w2", 200);
        assert_eq!((unread.agents, unread.cost.read), (1, false));
        assert_eq!(unread.cost.micros(), None, "nothing said is not free");
        assert_eq!(tree.rollup("missing", 200), Rollup::default());
    }

    #[test]
    fn a_run_with_the_backend_s_sums_rolls_up_by_them() {
        let mut tree = tree();
        let totals = SubtreeTotals {
            working_secs: 500,
            working_now: 2,
            read_at: 190,
            tokens: 9_000,
            cost_micros: None,
            priced_micros: 70_000,
            unpriced: true,
        };
        let builder = tree.nodes.iter_mut().find(|node| node.run == "b").unwrap();
        builder.subtree = Some(totals);
        // Ten seconds later, two runs working: twenty more seconds.
        assert_eq!(
            tree.rollup("b", 200),
            Rollup {
                agents: 5,
                running: 4,
                working_secs: 520,
                tokens: 9_000,
                cost: Spend {
                    priced_micros: 70_000,
                    unpriced: true,
                    read: true,
                },
            }
        );
        // A subtree below it still adds up what the tree holds.
        assert_eq!(tree.rollup("w1", 200).cost.micros(), Some(5_001));
        let whole = SubtreeTotals {
            cost_micros: Some(80_000),
            unpriced: false,
            ..totals
        };
        assert_eq!(whole.spend().micros(), Some(80_000));
        assert_eq!(whole.working(100), 500, "read later than now: no more");
        let json = serde_json::to_string(&tree).unwrap();
        assert_eq!(serde_json::from_str::<AgentTree>(&json).unwrap(), tree);
    }

    #[test]
    fn one_unpriced_call_makes_a_subtree_s_cost_unknown_but_keeps_the_priced_part() {
        let mut tree = tree();
        let docs = tree.nodes.iter_mut().find(|node| node.run == "w2").unwrap();
        docs.priced_micros = 3_000;
        docs.unpriced = true;
        let builder = tree.rollup("b", 200).cost;
        assert_eq!(
            builder,
            Spend {
                priced_micros: 5_001 + 3_000,
                unpriced: true,
                read: true,
            }
        );
        assert_eq!(builder.micros(), None, "unknown, never free");
        // A subtree the unpriced agent is not in still has a whole cost.
        assert_eq!(tree.rollup("w1", 200).cost.micros(), Some(5_001));
        // Unpriced with nothing priced: unknown, and nothing to add up.
        let mut bare = node("x", None, AgentState::Running);
        bare.unpriced = true;
        assert_eq!(
            bare.spend(),
            Spend {
                priced_micros: 0,
                unpriced: true,
                read: true,
            }
        );
        // A whole cost wins over a priced part, which it includes.
        bare.cost_micros = Some(9);
        bare.priced_micros = 4;
        bare.unpriced = false;
        assert_eq!(bare.spend().micros(), Some(9));
        let json = serde_json::to_string(&tree).unwrap();
        assert_eq!(serde_json::from_str::<AgentTree>(&json).unwrap(), tree);
    }

    #[test]
    fn a_run_s_new_tree_takes_the_place_of_its_old_one() {
        let mut tree = tree();
        // The builder's tree again: w2 is gone from it, c1 finished, and a
        // new worker spawned.
        let fresh = AgentTree {
            nodes: vec![
                node("b", None, AgentState::Running),
                node("w1", Some("b"), AgentState::Running),
                node("c1", Some("w1"), AgentState::Done),
                node("w3", Some("b"), AgentState::Starting),
            ],
        };
        tree.graft(fresh);
        assert_eq!(runs(&tree.roots()), ["p", "b"]);
        assert_eq!(runs(&tree.subtree("b")), ["b", "w1", "c1", "w3"]);
        assert_eq!(
            tree.get("c1").map(|node| node.state),
            Some(AgentState::Done)
        );
        // A run never seen goes last.
        tree.graft(AgentTree {
            nodes: vec![node("z", None, AgentState::Running)],
        });
        assert_eq!(runs(&tree.roots()), ["p", "b", "z"]);
        // An empty tree changes nothing.
        let before = tree.clone();
        tree.graft(AgentTree::default());
        assert_eq!(tree, before);
        // The first run's place is kept.
        tree.graft(AgentTree {
            nodes: vec![node("p", None, AgentState::Failed)],
        });
        assert_eq!(runs(&tree.roots()), ["p", "b", "z"]);
        tree.relabel("p", "Planner");
        tree.relabel("missing", "Nobody");
        assert_eq!(
            tree.get("p").map(|node| node.label.as_str()),
            Some("Planner")
        );
    }

    #[test]
    fn trees_and_details_round_trip_and_read_with_their_defaults() {
        let tree = tree();
        let json = serde_json::to_string(&tree).unwrap();
        assert_eq!(serde_json::from_str::<AgentTree>(&json).unwrap(), tree);
        let bare: AgentNode =
            serde_json::from_str(r#"{"run":"r","label":"r","state":"running"}"#).unwrap();
        assert_eq!(bare, node("r", None, AgentState::Running));
        assert_eq!(
            serde_json::from_str::<AgentTree>("{}").unwrap(),
            AgentTree::default()
        );
        let detail = AgentDetail {
            output: Some("done".into()),
            output_cut: true,
            log: "line\n".into(),
        };
        let json = serde_json::to_string(&detail).unwrap();
        assert_eq!(serde_json::from_str::<AgentDetail>(&json).unwrap(), detail);
        assert_eq!(
            serde_json::from_str::<AgentDetail>("{}").unwrap(),
            AgentDetail::default()
        );
    }
}
