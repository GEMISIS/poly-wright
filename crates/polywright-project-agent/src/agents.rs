//! A task's agents, for the Agents tree in its details: its runs, their
//! sub-agents and theirs.
//!
//! The backend sends each run's tree whole while it changes
//! ([`TaskEvent::Agents`](polywright_backend::TaskEvent::Agents)). A task
//! can be more than one run (one started again when its models were gone),
//! so each run's tree is grafted into the task's, which keeps the runs that
//! ended. The whole tree goes to the UI as [`Event::TaskAgents`]. What an agent handed
//! in and its log are read only for a row the user opens, and Stop on a row
//! cancels that one run: the task goes on.

use std::sync::Arc;

use polywright_core::TaskId;
use polywright_core::agents::AgentTree;
use polywright_core::worker::{Event, NoticeLevel, Subject};

use crate::service::Service;

/// What the user is told when an agent could not be stopped, before why.
pub(crate) const NOT_STOPPED: &str = "Couldn't stop that agent: ";

impl Service {
    /// The backend sent the tree of one of `task`'s runs: graft it into the
    /// task's tree, and show it.
    pub(crate) fn agents_moved(&self, task: &TaskId, tree: AgentTree) {
        let merged = {
            let mut state = self.state();
            let merged = state.agents.entry(task.clone()).or_default();
            merged.graft(tree);
            merged.clone()
        };
        self.emit(Event::TaskAgents {
            task: task.clone(),
            tree: merged,
        });
    }

    /// LoadAgentDetail: read what `run`, one of `task`'s agents, handed in
    /// and the end of its log, on a blocking task.
    pub(crate) fn load_agent_detail(self: &Arc<Self>, task: TaskId, run: String) {
        self.spawn(Box::new(move |service| {
            let read = service.backend.agent_detail(run.clone());
            let detail = service.runtime.block_on(read);
            let detail = detail.map_err(|error| error.to_string());
            service.emit(Event::AgentDetail { task, run, detail });
        }));
    }

    /// StopAgent: cancel `run`, one of `task`'s agents, and only it, on a
    /// blocking task. Its tree shows it stopped once the backend says so;
    /// a cancel that fails is refused on the task.
    pub(crate) fn stop_agent(self: &Arc<Self>, task: TaskId, run: String) {
        self.spawn(Box::new(move |service| {
            let cancelled = service.backend.cancel_run(run);
            if let Err(error) = service.runtime.block_on(cancelled) {
                let problem = format!("{NOT_STOPPED}{error}");
                service.refuse_with(NoticeLevel::Warning, Subject::Task(task), problem);
            }
        }));
    }
}
