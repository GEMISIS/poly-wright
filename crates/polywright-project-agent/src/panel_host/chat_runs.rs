//! A job the user asked for in the conversation: the Project Agent's
//! `run_job` starts a `command` item as a run of a panel whose Run button
//! runs it, so its output, its `run` item and its button's state show
//! there exactly as from a press ([`super::runs`]).
//!
//! - **Only the user's ask.** It starts only in a turn the user began with
//!   words they wrote, a message or an answer
//!   ([`crate::conversation::Conversation::asked_by_user`]); a turn begun by
//!   PolyWright's words (news of a task, a repair's report, a panel's
//!   request to fix it) starts nothing, nor does a reopen or a refresh,
//!   which run no turn.
//! - **The same approvals.** It goes through the same checks and the same
//!   policy as a press. One-way categories always ask; Balanced and Guide
//!   me ask before every run asked for here, even when the user chose
//!   "Always allow" for the panel's button: that was said of a press, and
//!   is never taken to cover the Project Agent's reading of a message.
//!   The approval shows in the conversation that asked
//!   ([`polywright_core::worker::RunAsk::asked_in`]) as well as on the
//!   panel, and an answer in either place closes both.
//! - **Its panel.** The first panel, by id, whose Run button runs the
//!   command, among the panels whose buttons count now
//!   ([`Service::button_panels`]): the panels' files as they read at the
//!   ask, less any the panel host lists as failed (it did not parse, or
//!   its check found problems). The `commands` context makes the same
//!   reading. No panel host has to be started for it: with none started
//!   (`polywright chat` starts none) every panel that reads counts, and
//!   the ask starts nothing but the run. A command no such panel shows is
//!   refused: a run belongs to a panel, and none is made for it. A run
//!   waiting for approval whose panel the host stops listing is let go as
//!   stopped ([`Service::let_go_of_panels`]).
//! - **Its end.** The conversation gets one notice when the run ends, in
//!   the words its button says ([`outcome_words`]): done, failed with why,
//!   or stopped (denied, or stopped by the user), held until the turn
//!   running there has ended, so it never comes before the reply that
//!   started it. It starts no turn; the Project Agent reads how it ended in
//!   its `runs` context ([`crate::command_runs`]). A run that could not
//!   begin at all is told by the tool's answer alone.

use std::sync::Arc;

use polywright_backend::tools::RunJobArgs;
use polywright_core::ConversationId;
use polywright_core::command::{CommandSpec, RunStatus, outcome_words};
use polywright_core::conversation::{MessageContent, NoticeTone, Role};

use super::lock;
use super::runs::Started;
use crate::service::Service;
use crate::turn::conversation;

/// What the Project Agent is told when the turn did not begin with the
/// user's own words.
pub(crate) const NOT_ASKED: &str = "A job starts only when the user's own message asks for it. \
    Nothing was started: tell the user which button runs it, and on which panel.";

impl Service {
    /// run_job: start the job `args` names for the user's ask in the
    /// conversation `id`, as its panel's run; what happened, in a line.
    pub(crate) fn run_job(
        self: &Arc<Self>,
        id: &ConversationId,
        args: &RunJobArgs,
    ) -> Result<String, String> {
        let asked = self
            .state()
            .conversations
            .get(id)
            .is_some_and(|conversation| conversation.asked_by_user);
        if !asked {
            return Err(NOT_ASKED.to_owned());
        }
        let key = args.command.trim();
        let spec = self
            .command_spec(key)
            .map_err(|why| format!("{why} The `commands` context lists the jobs there are."))?;
        let Some(panel) = self.panel_running(key) else {
            return Err(format!(
                "No panel has a Run button for {key} (“{}”), so nothing was started. Put \
                 its button on a panel with set_panel first (an `action` area with the \
                 command's id) if the user wants it.",
                spec.label()
            ));
        };
        let shown = self.panel_named(&panel);
        match self.start_run(&panel, key, None, Some(id)) {
            Started::Began(title) => Ok(format!(
                "Started “{title}”. Its output shows on {shown}; the conversation is told how \
                 it ends."
            )),
            Started::Asked(title) => Ok(format!(
                "“{title}” waits for the user's approval, shown in the conversation and on \
                 {shown}. It runs once they allow it; the conversation is told how it ends."
            )),
            Started::Busy {
                title,
                panel,
                waiting,
            } => {
                let on = self.panel_named(&panel);
                Ok(match waiting {
                    true => format!(
                        "“{title}” is already waiting for the user's approval on {on}, so \
                         nothing more was started."
                    ),
                    false => format!(
                        "“{title}” is already running on {on}, so nothing more was started. \
                         The `runs` context says how it ended once it has."
                    ),
                })
            }
            Started::Refused(why) => Err(format!(
                "Nothing was started and nothing was recorded: {why}"
            )),
            Started::Failed(why) => Err(format!(
                "“{}” could not be started: {}. That is recorded as its last run, on {shown}.",
                spec.label(),
                why.trim_end_matches('.')
            )),
        }
    }

    /// The first panel, by id, whose Run button runs the `command` item
    /// `command`, among the panels whose buttons count now
    /// ([`Service::button_panels`]): the panels' files as they read now,
    /// less any the panel host lists as failed. The `commands` context
    /// reads the same ([`Service::commands_input`]), so the two never
    /// disagree; a panel edited a moment ago counts, and with no host
    /// started (`polywright chat` starts none) every panel that reads
    /// counts.
    fn panel_running(&self, command: &str) -> Option<String> {
        let specs = self.button_panels();
        let on = crate::panel_files::run_panels(&specs);
        on.get(command)?.first().map(|spec| spec.panel_id.clone())
    }

    /// The panel `panel` in words: "the Checks panel (checks)".
    pub(crate) fn panel_named(&self, panel: &str) -> String {
        format!("the {} panel ({panel})", self.panel_title(panel))
    }

    /// Tell the conversation that asked for `run`, if one did, how it
    /// ended: `said` ([`outcome_words`]), after its title `title` when it
    /// succeeded. Once: the run is forgotten here. While a turn runs there,
    /// it is held until that turn ends ([`Service::post_held`]).
    pub(super) fn tell_chat(&self, run: u64, title: &str, status: RunStatus, said: &str) {
        let Some(id) = lock(&self.panels.runs.chats).remove(&run) else {
            return;
        };
        let (text, tone) = match status {
            RunStatus::Succeeded => (format!("{title}: {said}"), NoticeTone::Success),
            _ => (said.to_owned(), NoticeTone::Warning),
        };
        // Only a conversation open in this session asked for it, and it
        // stays in memory for the session.
        let mut state = self.state();
        let conversation = conversation(&mut state, &id);
        let notice = MessageContent::Notice { text, tone };
        match conversation.running.is_some() {
            true => conversation.held.push(notice),
            false => self.post(&id, conversation, Role::System, notice),
        }
    }

    /// Post what was held for the conversation `id` while its turn ran
    /// ([`Service::tell_chat`]), now that it has ended.
    pub(crate) fn post_held(
        &self,
        id: &ConversationId,
        conversation: &mut crate::conversation::Conversation,
    ) {
        for notice in std::mem::take(&mut conversation.held) {
            self.post(id, conversation, Role::System, notice);
        }
    }

    /// `run` of `spec` ended before it started: denied, or its approval
    /// went away.
    pub(super) fn never_ran(&self, run: u64, spec: &CommandSpec) {
        let zero = std::time::Duration::ZERO;
        let said = outcome_words(spec, RunStatus::Cancelled, zero, "");
        self.tell_chat(run, &spec.label(), RunStatus::Cancelled, &said);
    }

    /// The panels `gone` are listed no more: a run waiting for approval on
    /// one is let go, as stopped, so it holds its command busy no longer
    /// and nothing waits on an approval no panel shows.
    pub(super) fn let_go_of_panels(&self, gone: &[String]) {
        for (run, panel) in self.panels.runs.waiting_on(gone) {
            self.cancel_run(&panel, run);
        }
    }
}

#[cfg(test)]
mod tests;
