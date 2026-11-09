//! The agents' pages the user opened: each agent as the worker last read
//! it, whether a fresh read or a change is on its way, the change being
//! made, and why the last request about it was refused.
//!
//! A change starts as a draft of the agent ([`AgentPages::edit`]), which
//! the page's controls change in place ([`edit`]). Saving sends it whole;
//! the draft stays until the worker says it was saved, so a change the
//! design check refused can be fixed and sent again.

pub(crate) mod edit;
pub(crate) mod raw;

use std::collections::BTreeMap;

use polywright_core::agent_page::{AgentPage, AgentPageCommand, AgentPageEvent};
use polywright_core::saved_agents::NameTaken;
use polywright_core::specialist::ProjectSpecialist;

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
    /// The agent as the user is changing it, until it is saved or the
    /// changes are thrown away.
    pub(crate) draft: Option<ProjectSpecialist>,
    /// Whether a change was sent and has no answer yet.
    pub(crate) saving: bool,
    /// Whether saving it into Leviath, or removing it from there, was
    /// asked and has no answer yet.
    pub(crate) leviath_busy: bool,
    /// The name it was to be saved into Leviath as, which Leviath already
    /// has: the page asks what to do, until it is answered.
    pub(crate) taken: Option<NameTaken>,
    /// Whether the installed agent it shows was removed from Leviath.
    pub(crate) removed: bool,
}

impl PageState {
    /// Whether the draft differs from the agent as it is.
    pub(crate) fn changed(&self) -> bool {
        match (&self.draft, &self.page) {
            (Some(draft), Some(page)) => *draft != page.specialist,
            _ => false,
        }
    }
}

impl AgentPages {
    /// The page of the agent `id`, once anything was asked about it.
    pub(crate) fn get(&self, id: &str) -> Option<&PageState> {
        self.pages.get(id)
    }

    /// Start changing the agent `id`: a draft of it as it is. Nothing
    /// happens before it has arrived, or while a draft is open.
    pub(crate) fn edit(&mut self, id: &str) {
        let Some(state) = self.pages.get_mut(id) else {
            return;
        };
        if let (None, Some(page)) = (&state.draft, &state.page) {
            state.draft = Some(page.specialist.clone());
        }
    }

    /// The draft of the agent `id`, while it is being changed.
    pub(crate) fn draft_mut(&mut self, id: &str) -> Option<&mut ProjectSpecialist> {
        self.pages.get_mut(id)?.draft.as_mut()
    }

    /// Throw the draft of the agent `id` away, and what was refused of it.
    pub(crate) fn discard(&mut self, id: &str) {
        if let Some(state) = self.pages.get_mut(id) {
            state.draft = None;
            state.problems.clear();
        }
    }

    /// Let the name the agent `id` was to be saved as stay with what holds
    /// it: the question is answered, and nothing is sent.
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
            AgentPageEvent::Saved(page) => {
                let state = self.pages.entry(page.specialist.id.clone()).or_default();
                state.saving = false;
                state.problems.clear();
                state.draft = None;
                state.page = Some(*page);
            }
            AgentPageEvent::Refused { agent, problems } => {
                let state = self.pages.entry(agent).or_default();
                state.loading = false;
                state.saving = false;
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
            AgentPageCommand::Save { .. } | AgentPageCommand::Restore { .. } => {
                state.saving = true;
            }
            AgentPageCommand::Install { .. } | AgentPageCommand::Uninstall { .. } => {
                state.leviath_busy = true;
                state.taken = None;
            }
        }
    }

    /// Forget everything waiting on the worker, which has stopped.
    pub(crate) fn worker_stopped(&mut self, message: &str) {
        let waiting = self
            .pages
            .values_mut()
            .filter(|state| state.loading || state.saving || state.leviath_busy);
        for state in waiting {
            state.loading = false;
            state.saving = false;
            state.leviath_busy = false;
            state.problems = vec![message.to_string()];
        }
    }
}

#[cfg(test)]
mod tests;
