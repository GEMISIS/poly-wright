//! Each task's agents, as its Agents tree shows them: the tree the worker
//! last sent, what each opened row read (its answer and the end of its
//! log), and the agents the user asked to stop.

use std::collections::{BTreeMap, BTreeSet};

use polywright_core::TaskId;
use polywright_core::agents::{AgentDetail, AgentTree};
use polywright_core::report::answer::{self, Read, Shown};

pub(crate) mod said;

use said::Cut;

/// One agent of one task: the task, and the agent's run.
pub(crate) type AgentKey = (TaskId, String);

/// How many of the last lines of a log a row keeps.
pub(crate) const TAIL_LINES: usize = 200;

/// The last `lines` lines of `log`.
pub(crate) fn last_lines(log: &str, lines: usize) -> String {
    let all: Vec<&str> = log.trim_end().lines().collect();
    let from = all.len().saturating_sub(lines);
    all.get(from..).unwrap_or_default().join("\n")
}

/// An agent's detail as it arrived, read once for its row to draw: its
/// answer in words and the end of its log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReadDetail {
    /// The detail as the backend sent it; its answer is what Details
    /// shows, as written.
    pub(crate) detail: AgentDetail,
    /// Its answer read ([`answer::read`]), when it handed one in.
    pub(crate) read: Option<Read>,
    /// The prose its answer says, whole and cut ([`said::prose`]).
    pub(crate) prose: Option<Cut<String>>,
    /// The fields its answer holds, whole and cut ([`said::fields`]).
    pub(crate) fields: Option<Cut<Shown>>,
    /// The last [`TAIL_LINES`] lines of its log.
    pub(crate) tail: String,
}

impl ReadDetail {
    /// `detail`, read: everything its row draws, worked out once.
    pub(crate) fn new(detail: AgentDetail) -> Self {
        let read = detail
            .output
            .as_deref()
            .filter(|output| !output.trim().is_empty())
            .map(answer::read);
        let prose = read.as_ref().and_then(|read| said::prose(&read.answer));
        let fields = read.as_ref().and_then(|read| said::fields(&read.answer));
        let tail = last_lines(&detail.log, TAIL_LINES);
        Self {
            detail,
            read,
            prose,
            fields,
            tail,
        }
    }
}

/// What an opened row has read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DetailState {
    /// Asked for the first time; nothing read yet.
    Loading,
    /// Read.
    Loaded(Box<ReadDetail>),
    /// It could not be read, for this reason.
    Failed(String),
}

/// An opened row's detail, and whether a read of it is on its way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Detail {
    /// What it has read so far.
    pub(crate) state: DetailState,
    /// Whether a read was asked for and has not been answered: a live tail
    /// asks again only once it has.
    pub(crate) asking: bool,
}

/// What the shell knows about every task's agents.
#[derive(Debug, Default)]
pub(crate) struct TaskAgents {
    /// Each task's tree, as last sent.
    pub(crate) trees: BTreeMap<TaskId, AgentTree>,
    /// What each opened row read.
    pub(crate) details: BTreeMap<AgentKey, Detail>,
    /// The agents the user asked to stop, until their tree shows them ended
    /// or the stop is refused.
    pub(crate) stopping: BTreeSet<AgentKey>,
}

impl TaskAgents {
    /// `task`'s tree, while it holds any agent.
    pub(crate) fn tree(&self, task: &TaskId) -> Option<&AgentTree> {
        self.trees.get(task).filter(|tree| !tree.is_empty())
    }

    /// What the row of `run`, one of `task`'s agents, has read.
    pub(crate) fn detail(&self, task: &TaskId, run: &str) -> Option<&Detail> {
        self.details.get(&(task.clone(), run.to_string()))
    }

    /// Whether the user asked to stop `run`, one of `task`'s agents.
    pub(crate) fn is_stopping(&self, task: &TaskId, run: &str) -> bool {
        self.stopping.contains(&(task.clone(), run.to_string()))
    }

    /// `task`'s tree arrived: an agent asked to stop is no longer stopping
    /// once it has ended, or left the tree.
    pub(crate) fn tree_arrived(&mut self, task: TaskId, tree: AgentTree) {
        self.stopping.retain(|(of, run)| {
            *of != task || tree.get(run).is_some_and(|node| !node.state.is_terminal())
        });
        self.trees.insert(task, tree);
    }

    /// A read of `run`'s row was asked for. Only the first shows as
    /// loading, so a live tail does not flicker.
    pub(crate) fn asked(&mut self, task: &TaskId, run: &str) {
        let key = (task.clone(), run.to_string());
        let detail = self.details.entry(key).or_insert(Detail {
            state: DetailState::Loading,
            asking: true,
        });
        detail.asking = true;
    }

    /// A read of `run`'s row was answered.
    pub(crate) fn detail_arrived(
        &mut self,
        task: TaskId,
        run: String,
        detail: Result<AgentDetail, String>,
    ) {
        let state = match detail {
            Ok(detail) => DetailState::Loaded(Box::new(ReadDetail::new(detail))),
            Err(problem) => DetailState::Failed(problem),
        };
        let asking = false;
        self.details.insert((task, run), Detail { state, asking });
    }

    /// The user asked to stop `run`, one of `task`'s agents.
    pub(crate) fn stop_sent(&mut self, task: &TaskId, run: &str) {
        self.stopping.insert((task.clone(), run.to_string()));
    }

    /// A command about `task` was refused: a stop it waited on is settled.
    pub(crate) fn refused(&mut self, task: &TaskId) {
        self.stopping.retain(|(of, _)| of != task);
    }

    /// The worker stopped: nothing it was asked for will come, so a row
    /// that read nothing yet says `problem`.
    pub(crate) fn worker_stopped(&mut self, problem: &str) {
        self.stopping.clear();
        for detail in self.details.values_mut() {
            detail.asking = false;
            if detail.state == DetailState::Loading {
                detail.state = DetailState::Failed(problem.to_string());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use polywright_core::agents::{AgentNode, AgentState};

    use super::*;

    fn task() -> TaskId {
        TaskId("t1".to_string())
    }

    fn tree(states: &[(&str, AgentState)]) -> AgentTree {
        let nodes = states.iter().map(|(run, state)| AgentNode {
            state: *state,
            ..AgentNode::new(run, Some("root"), run)
        });
        AgentTree {
            nodes: nodes.collect(),
        }
    }

    #[test]
    fn a_tree_is_kept_and_an_empty_one_is_no_tree() {
        let mut agents = TaskAgents::default();
        assert_eq!(agents.tree(&task()), None);
        agents.tree_arrived(task(), AgentTree::default());
        assert_eq!(agents.tree(&task()), None);
        let running = tree(&[("w1", AgentState::Running)]);
        agents.tree_arrived(task(), running.clone());
        assert_eq!(agents.tree(&task()), Some(&running));
    }

    #[test]
    fn a_stop_waits_until_its_agent_ends_leaves_or_is_refused() {
        let mut agents = TaskAgents::default();
        let other = TaskId("t2".to_string());
        agents.stop_sent(&task(), "w1");
        agents.stop_sent(&task(), "w2");
        agents.stop_sent(&task(), "w3");
        agents.stop_sent(&other, "w1");
        let states = [("w1", AgentState::Running), ("w2", AgentState::Stopped)];
        agents.tree_arrived(task(), tree(&states));
        assert!(agents.is_stopping(&task(), "w1"), "still going");
        assert!(!agents.is_stopping(&task(), "w2"), "it ended");
        assert!(!agents.is_stopping(&task(), "w3"), "it left the tree");
        assert!(agents.is_stopping(&other, "w1"), "another task's");
        agents.refused(&task());
        assert!(!agents.is_stopping(&task(), "w1"));
        assert!(agents.is_stopping(&other, "w1"));
        agents.worker_stopped("gone");
        assert!(agents.stopping.is_empty());
    }

    #[test]
    fn only_the_first_read_shows_as_loading() {
        let mut agents = TaskAgents::default();
        assert_eq!(agents.detail(&task(), "w1"), None);
        agents.asked(&task(), "w1");
        let loading = Detail {
            state: DetailState::Loading,
            asking: true,
        };
        assert_eq!(agents.detail(&task(), "w1"), Some(&loading));
        let read = AgentDetail {
            log: "one\n".to_string(),
            ..AgentDetail::default()
        };
        agents.detail_arrived(task(), "w1".to_string(), Ok(read.clone()));
        agents.asked(&task(), "w1");
        let tailing = Detail {
            state: DetailState::Loaded(Box::new(ReadDetail::new(read))),
            asking: true,
        };
        assert_eq!(agents.detail(&task(), "w1"), Some(&tailing));
        agents.detail_arrived(task(), "w1".to_string(), Err("lost".to_string()));
        let failed = Detail {
            state: DetailState::Failed("lost".to_string()),
            asking: false,
        };
        assert_eq!(agents.detail(&task(), "w1"), Some(&failed));
    }

    #[test]
    fn a_stopped_worker_settles_every_read_on_its_way() {
        let mut agents = TaskAgents::default();
        agents.asked(&task(), "w1");
        agents.detail_arrived(task(), "w2".to_string(), Ok(AgentDetail::default()));
        agents.asked(&task(), "w2");
        agents.worker_stopped("gone");
        let w1 = agents.detail(&task(), "w1").cloned();
        assert_eq!(
            w1,
            Some(Detail {
                state: DetailState::Failed("gone".to_string()),
                asking: false,
            })
        );
        let w2 = agents.detail(&task(), "w2").cloned();
        assert_eq!(
            w2,
            Some(Detail {
                state: DetailState::Loaded(Box::new(ReadDetail::new(AgentDetail::default()))),
                asking: false,
            })
        );
    }
}
