//! A panel's `dispatch` sink, once the driver has asked about it under the
//! autonomy setting: one of the project's agents started on the items it
//! names, as a task in the open conversation, whose card shows there like
//! any other task's.
//!
//! The items go as a dispatch's do ([`crate::items`]): their files attached
//! and what they say in the task's `items` context; a `target` names the
//! item the agent's output fills, for an agent that makes that kind.

use std::sync::Arc;

use polywright_backend::SpecialistDefinition;
use polywright_backend::tools::DispatchArgs;
use polywright_core::pipe_items::key_text;
use polywright_core::{ConversationId, TaskId};

use super::PanelDispatch;
use crate::context;
use crate::designing::Ready;
use crate::service::Service;
use crate::tasks::Launch;

/// Why a panel can't start an agent with no conversation open.
pub(crate) const NO_CONVERSATION: &str =
    "Open a conversation before using a panel that starts the project's agents.";

/// The input that names the panel a dispatch came from.
pub(crate) const PANEL: &str = "panel";

/// The task a panel's dispatch asks of its agent. The panel it came from
/// goes in the `panel` input, not here.
fn task_text(dispatch: &PanelDispatch) -> String {
    let asked = [&dispatch.prompt, &dispatch.request.prompt];
    let mut parts: Vec<String> = asked.into_iter().flatten().cloned().collect();
    let keys: Vec<String> = dispatch.request.items.iter().map(key_text).collect();
    parts.push(match keys.as_slice() {
        [] => "The panel names no items: make new ones.".to_owned(),
        keys => format!(
            "Work on these items, which the items input describes: {}.",
            keys.join(", ")
        ),
    });
    parts.join("\n\n")
}

impl Service {
    /// Start `dispatch`, from the panel `panel`, as a task in the open
    /// conversation: its id and title, or why it can't start.
    pub(crate) fn dispatch_items(
        self: &Arc<Self>,
        panel: &str,
        dispatch: PanelDispatch,
    ) -> Result<(TaskId, String), String> {
        if let Some(problem) = self.run_problem() {
            return Err(problem);
        }
        let conversation = self.state().current.clone();
        let conversation = conversation.ok_or_else(|| NO_CONVERSATION.to_owned())?;
        let definition = self.item_agent(&dispatch.agent, &conversation)?;
        let title = dispatch.title.clone().unwrap_or_else(|| {
            let count = dispatch.request.items.len();
            let plural = if count == 1 { "" } else { "s" };
            format!("{} on {count} item{plural}", dispatch.agent)
        });
        let args = DispatchArgs {
            specialist: dispatch.agent.clone(),
            title: title.clone(),
            task: task_text(&dispatch),
            constraints: Vec::new(),
            acceptance: Vec::new(),
            live_view: false,
            items: dispatch.request.items.iter().map(key_text).collect(),
            target: dispatch.request.target.as_ref().map(key_text),
            new_panels: Vec::new(),
            focus: None,
            ambiguous: false,
            animation: dispatch.request.animation.clone(),
            slot: None,
        };
        if let Some(problem) = self.items_problem(&args) {
            return Err(problem);
        }
        let project = context::project_block(self.manifest().as_ref(), &self.project.name);
        self.launch_task(Launch {
            args,
            definition,
            conversation,
            caller: None,
            scout: None,
            context: vec![
                ("project".to_owned(), project),
                (PANEL.to_owned(), self.pipe_title(panel)),
            ],
            allow: Vec::new(),
            filing: false,
            resolving: None,
        })
        .map(|task| (task, title))
    }

    /// The agent `agent` as a task runs it: a built-in one, or the
    /// project's own, routed to a model that handles what it works with, as
    /// the Project Agent's dispatch routes it.
    fn item_agent(
        &self,
        agent: &str,
        conversation: &ConversationId,
    ) -> Result<SpecialistDefinition, String> {
        if let Some(definition) = self.catalog.specialist(agent) {
            return Ok(definition.clone());
        }
        let Some(specialist) = self.project_specialist(agent) else {
            // One the project is setting up says so; otherwise it says
            // which agents there are.
            let problem = self
                .not_ready(agent)
                .or_else(|| self.dispatch_problem(agent));
            return Err(problem.unwrap_or_default());
        };
        match self.ready(&specialist)? {
            Ready::Run(definition) => Ok(*definition),
            Ready::Hold(waiting) => {
                self.ask_for_stage(conversation, &specialist, *waiting);
                Err(format!(
                    "No model you set up handles what \"{agent}\" works with yet. Connect one \
                     from the request in the conversation, then try again."
                ))
            }
        }
    }
}
