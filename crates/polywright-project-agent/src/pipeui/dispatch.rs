//! A panel's `dispatch` sink, once the driver has asked about it under the
//! autonomy setting: one of the project's agents started on the items it
//! names, as a task in the open conversation, whose card shows there like
//! any other task's.
//!
//! The items reach the agent as text for now: their records, as panels
//! read them, in its [`ITEMS_INPUT`] input, and their keys in its task.
//! Sending their parts' files to a Leviath agent as attachments is the
//! seam's other side, for when tasks take attachments.

use std::sync::Arc;

use polywright_backend::SpecialistDefinition;
use polywright_backend::tools::DispatchArgs;
use polywright_core::TaskId;
use polywright_core::capability::CapabilityStatus;
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::pipe_items::{ItemView, key_text};

use super::PanelDispatch;
use super::items::part_status;
use crate::context;
use crate::service::Service;
use crate::specialists::as_definition;
use crate::tasks::Launch;

/// The input an agent started from a panel reads its items in.
pub(crate) const ITEMS_INPUT: &str = "items";

/// Why a panel can't start an agent with no conversation open.
pub(crate) const NO_CONVERSATION: &str =
    "Open a conversation before using a panel that starts the project's agents.";

/// The task a panel's dispatch asks of its agent, from the panel titled
/// `panel`.
fn task_text(panel: &str, dispatch: &PanelDispatch) -> String {
    let asked = [&dispatch.prompt, &dispatch.request.prompt];
    let mut parts: Vec<String> = asked.into_iter().flatten().cloned().collect();
    let keys: Vec<String> = dispatch.request.items.iter().map(key_text).collect();
    parts.push(match keys.as_slice() {
        [] => "The panel names no items: make new ones.".to_owned(),
        keys => format!(
            "Work on these items, which the {ITEMS_INPUT} input describes: {}.",
            keys.join(", ")
        ),
    });
    parts.push(format!("(Asked from the panel \u{201c}{panel}\u{201d}.)"));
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
        let records = self.dispatched_items(&dispatch.request.items)?;
        let definition = self.item_agent(&dispatch.agent)?;
        let title = dispatch.title.clone().unwrap_or_else(|| {
            let count = records.len();
            format!(
                "{} on {count} item{}",
                dispatch.agent,
                if count == 1 { "" } else { "s" }
            )
        });
        let root = &self.project.root;
        let views: Vec<ItemView> = records
            .iter()
            .map(|record| ItemView::of(record, &|part| part_status(root, part)))
            .collect();
        let items = serde_json::to_string_pretty(&views).unwrap_or_default();
        let project = context::project_block(self.manifest().as_ref(), &self.project.name);
        let args = DispatchArgs {
            specialist: dispatch.agent.clone(),
            title: title.clone(),
            task: task_text(&self.pipe_title(panel), &dispatch),
            constraints: Vec::new(),
            acceptance: Vec::new(),
            live_view: false,
            new_panels: Vec::new(),
        };
        self.launch_task(Launch {
            args,
            definition,
            conversation,
            caller: None,
            scout: None,
            context: vec![
                ("project".to_owned(), project),
                (ITEMS_INPUT.to_owned(), items),
            ],
            allow: Vec::new(),
            filing: false,
            resolving: None,
        })
        .map(|task| (task, title))
    }

    /// The records of `keys`, each of which must be there.
    fn dispatched_items(&self, keys: &[ItemKey]) -> Result<Vec<ItemRecord>, String> {
        keys.iter()
            .map(|key| {
                let found = self
                    .pipeui
                    .items
                    .load_item(key)
                    .map_err(|e| e.to_string())?;
                found.ok_or_else(|| format!("There is no item {}.", key_text(key)))
            })
            .collect()
    }

    /// The agent `agent` as a task runs it: a built-in one, or the
    /// project's own, routed to a model that handles what it works with.
    fn item_agent(&self, agent: &str) -> Result<SpecialistDefinition, String> {
        if let Some(definition) = self.catalog.specialist(agent) {
            return Ok(definition.clone());
        }
        let Some(specialist) = self.project_specialist(agent) else {
            // It says which agents there are.
            return Err(self.dispatch_problem(agent).unwrap_or_default());
        };
        if specialist.needs.is_empty() {
            return Ok(as_definition(&specialist, None));
        }
        match self.capability_status(&specialist.needs)? {
            CapabilityStatus::Available { route } => Ok(as_definition(&specialist, Some(&route))),
            _ => Err(format!(
                "No model you set up handles what \"{agent}\" works with yet. Ask the Project \
                 Agent to connect one, then try again."
            )),
        }
    }
}
