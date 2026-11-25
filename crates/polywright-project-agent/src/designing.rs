//! What is left of designing an agent: where a new agent's news goes, and
//! the small checks of models a stage names.
//!
//! An agent saved in the old format, with a whole graph of its own, no
//! longer runs and is no longer edited ([`crate::agent_convert`]): its
//! dispatch-time design passes are gone with it.

use std::sync::Arc;

use polywright_core::conversation::{MessageContent, NoticeTone, Role};

use crate::service::Service;
use crate::tasks::{After, Caller};

impl Service {
    /// Say that the design `caller` asked for failed, for `why`: an agent
    /// the project starts with is named by its notice.
    pub(crate) fn design_failed(self: &Arc<Self>, caller: &Caller, why: String) {
        let text = match &caller.after {
            After::Starting(_) => why,
            _ => format!("The new agent couldn't be set up: {why}"),
        };
        self.answer_design(caller, text, true);
    }

    /// Post `text` where the design's news goes; nowhere when no
    /// conversation is open yet, as for a proposal kept from before a
    /// close answered before one opens.
    pub(crate) fn design_notice(&self, caller: &Caller, text: String, tone: NoticeTone) {
        let mut state = self.state();
        let id = self.design_home(&state, caller);
        let notice = MessageContent::Notice { text, tone };
        let Some(conversation) = state.conversations.get_mut(&id) else {
            return;
        };
        self.post(&id, conversation, Role::System, notice);
    }

    /// Whether a run of the agent `id` spends money on what it makes. The
    /// media editor always does, and its dispatch asks so itself
    /// ([`Service::dispatch_edit`]). A hooked-up agent does when its output
    /// lands on a file piece: a block makes that file with a model
    /// ([`crate::run`]).
    pub(crate) fn spends(&self, id: &str) -> bool {
        self.maker(id)
            .is_some_and(|hooked| !hooked.produces.is_empty())
    }
}

#[cfg(test)]
mod tests;
