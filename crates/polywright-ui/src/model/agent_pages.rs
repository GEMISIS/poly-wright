//! The agents' pages the user opened: each agent as the worker last read
//! it, whether a fresh read is on its way, and why the last request about
//! it was refused.

use std::collections::BTreeMap;

use polywright_core::agent_page::{AgentPage, AgentPageCommand, AgentPageEvent};

/// What the shell knows about agents' pages, by agent id.
#[derive(Debug, Default)]
pub(crate) struct AgentPages {
    /// Each page the user opened.
    pages: BTreeMap<String, PageState>,
}

/// One agent's page.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct PageState {
    /// The agent as the worker last read it; `None` before it first has.
    pub(crate) page: Option<AgentPage>,
    /// Whether it was asked for and has not arrived.
    pub(crate) loading: bool,
    /// Why the last request about it was refused, until the user asks
    /// again.
    pub(crate) problems: Vec<String>,
}

impl AgentPages {
    /// The page of the agent `id`, once anything was asked about it.
    pub(crate) fn get(&self, id: &str) -> Option<&PageState> {
        self.pages.get(id)
    }

    /// Apply what the worker said about a page.
    pub(crate) fn apply(&mut self, event: AgentPageEvent) {
        match event {
            AgentPageEvent::Loaded(page) => {
                let state = self.pages.entry(page.specialist.id.clone()).or_default();
                state.loading = false;
                state.problems.clear();
                state.page = Some(*page);
            }
            AgentPageEvent::Refused { agent, problems } => {
                let state = self.pages.entry(agent).or_default();
                state.loading = false;
                state.problems = problems;
            }
        }
    }

    /// Show what `command` waits for at once, and drop the refusal it
    /// tries again after.
    pub(crate) fn sent(&mut self, command: &AgentPageCommand) {
        let state = self.pages.entry(command.agent().to_string()).or_default();
        state.problems.clear();
        match command {
            AgentPageCommand::Load(_) => state.loading = true,
        }
    }

    /// Forget everything waiting on the worker, which has stopped.
    pub(crate) fn worker_stopped(&mut self, message: &str) {
        for state in self.pages.values_mut().filter(|state| state.loading) {
            state.loading = false;
            state.problems = vec![message.to_string()];
        }
    }
}

#[cfg(test)]
mod tests;
