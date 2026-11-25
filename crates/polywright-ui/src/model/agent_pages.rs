//! The agents' pages the user opened: each agent as the worker last read
//! it, whether a fresh read or a request about it (saving it for every
//! project, using it here, removing it) is on its way, a name it was to be
//! saved under that something else holds, and why the last request about
//! it was refused.

use std::collections::BTreeMap;

use polywright_core::agent_page::{AgentPage, AgentPageCommand, AgentPageEvent};
use polywright_core::saved_agents::NameTaken;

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
    /// Whether saving it for every project, using it here or removing it
    /// was asked and has no answer yet.
    pub(crate) leviath_busy: bool,
    /// The name it was to be saved under, which something else holds: the
    /// page asks what to do, until it is answered.
    pub(crate) taken: Option<NameTaken>,
    /// Whether the agent for every project it shows was removed.
    pub(crate) removed: bool,
}

impl AgentPages {
    /// The page of the agent `id`, once anything was asked about it.
    pub(crate) fn get(&self, id: &str) -> Option<&PageState> {
        self.pages.get(id)
    }

    /// Let the name the agent `id` was to be saved under stay with what
    /// holds it: the question is answered, and nothing is sent.
    pub(crate) fn keep_taken(&mut self, id: &str) {
        if let Some(state) = self.pages.get_mut(id) {
            state.taken = None;
        }
    }

    /// Apply what the worker said about a page.
    pub(crate) fn apply(&mut self, event: AgentPageEvent) {
        match event {
            AgentPageEvent::Loaded(page) => {
                let state = self.pages.entry(page.specialist.id.clone()).or_default();
                state.loading = false;
                state.leviath_busy = false;
                state.taken = None;
                state.removed = false;
                state.problems.clear();
                state.page = Some(*page);
            }
            AgentPageEvent::Refused { agent, problems } => {
                let state = self.pages.entry(agent).or_default();
                state.loading = false;
                state.leviath_busy = false;
                state.problems = problems;
            }
            AgentPageEvent::NameTaken { agent, taken } => {
                let state = self.pages.entry(agent).or_default();
                state.leviath_busy = false;
                state.taken = Some(taken);
            }
            AgentPageEvent::Removed { agent } => {
                let state = self.pages.entry(agent).or_default();
                state.leviath_busy = false;
                state.page = None;
                state.removed = true;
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
            AgentPageCommand::Save { .. }
            | AgentPageCommand::Use { .. }
            | AgentPageCommand::Uninstall { .. } => {
                state.taken = None;
                state.leviath_busy = true;
            }
        }
    }

    /// Forget everything waiting on the worker, which has stopped.
    pub(crate) fn worker_stopped(&mut self, message: &str) {
        let waiting = self
            .pages
            .values_mut()
            .filter(|state| state.loading || state.leviath_busy);
        for state in waiting {
            state.loading = false;
            state.leviath_busy = false;
            state.problems = vec![message.to_string()];
        }
    }
}

#[cfg(test)]
mod tests;
