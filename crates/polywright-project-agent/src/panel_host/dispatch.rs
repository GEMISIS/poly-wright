//! A panel's agent button (`ctl.invoke`): one of the project's agents
//! started on the items the component is bound to, as a task in the open
//! conversation, whose card shows there like any other task's. It starts
//! only from the user's press, never from a panel loading or refreshing.
//!
//! The items go as a dispatch's do ([`crate::items`]): their files attached
//! and what they say in the task's `items` context. A region selected on
//! the component (a rectangle on a picture, a range of cells or text) goes
//! in the `selection` input with the halo around it the pack asks for, so
//! the agent works on that part. A second press while a task on the same
//! agent and items is going starts nothing ([`Going`]).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use polywright_backend::SpecialistDefinition;
use polywright_backend::tools::DispatchArgs;
use polywright_core::worker::InvokeAsk;
use polywright_core::{ConversationId, TaskId};
use serde_json::json;

use crate::context;
use crate::designing::Ready;
use crate::service::Service;
use crate::tasks::Launch;

/// Why a panel can't start an agent with no conversation open.
pub(crate) const NO_CONVERSATION: &str =
    "Open a conversation before using a panel that starts the project's agents.";

/// The input that names the panel a dispatch came from.
pub(crate) const PANEL: &str = "panel";

/// The input that holds the region the agent should work on.
pub(crate) const SELECTION: &str = "selection";

/// What an agent button's press came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Dispatched {
    /// It started a task: its id and title.
    Started(TaskId, String),
    /// A task on the same agent and items was going already: its id and
    /// title.
    Going(TaskId, String),
}

/// What a press is started on: its agent and items.
type Key = (String, Vec<String>);

/// The tasks agent buttons started, by agent and items, for the busy guard.
#[derive(Debug, Default)]
pub(crate) struct Going(Mutex<BTreeMap<Key, (TaskId, String)>>);

impl Going {
    /// The task started on what `ask` asks for that `live` says is still
    /// going: its id and title.
    pub(crate) fn of(
        &self,
        ask: &InvokeAsk,
        live: impl Fn(&TaskId) -> bool,
    ) -> Option<(TaskId, String)> {
        let mut going = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        going.retain(|_, (task, _)| live(task));
        going.get(&key(ask)).cloned()
    }

    /// Note that `task`, titled `title`, was started on what `ask` asks.
    pub(crate) fn started(&self, ask: &InvokeAsk, task: TaskId, title: String) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key(ask), (task, title));
    }
}

/// What `ask` is started on.
fn key(ask: &InvokeAsk) -> Key {
    (ask.agent.clone(), ask.items.clone())
}

/// The task an agent button asks of its agent. The panel it came from goes
/// in the `panel` input, the region in `selection`.
pub(crate) fn task_text(ask: &InvokeAsk) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !ask.prompt.trim().is_empty() {
        parts.push(ask.prompt.trim().to_owned());
    }
    parts.push(match ask.items.as_slice() {
        [] => "The panel names no items: make new ones.".to_owned(),
        keys => format!(
            "Work on these items, which the items input describes: {}.",
            keys.join(", ")
        ),
    });
    if ask.region.is_some() {
        parts.push(
            "Change only the part the selection input names; what is around it is there to read."
                .to_owned(),
        );
    }
    parts.join("\n\n")
}

/// The `selection` input for `ask`: its region and halo, when it has a
/// region.
pub(crate) fn selection_input(ask: &InvokeAsk) -> Option<String> {
    let region = ask.region.as_ref()?;
    let value = json!({"region": region, "halo": ask.halo});
    Some(value.to_string())
}

impl Service {
    /// Start what `ask` asks, from the panel `panel` (titled `title`),
    /// unless a task on the same agent and items is going.
    pub(crate) fn invoke_once(
        self: &Arc<Self>,
        panel: &str,
        title: &str,
        ask: &InvokeAsk,
    ) -> Result<Dispatched, String> {
        let live = |task: &TaskId| {
            let state = self.state();
            let record = state.tasks.get(task).map(|live| &live.record);
            record.is_some_and(|record| !record.status.is_terminal())
        };
        if let Some((task, title)) = self.panels.going.of(ask, live) {
            return Ok(Dispatched::Going(task, title));
        }
        let (task, started) = self.dispatch_items(panel, title, ask)?;
        self.panels
            .going
            .started(ask, task.clone(), started.clone());
        Ok(Dispatched::Started(task, started))
    }

    /// Start `ask`, from the panel `panel` (titled `title`), as a task in
    /// the open conversation: its id and title, or why it can't start.
    fn dispatch_items(
        self: &Arc<Self>,
        panel: &str,
        title: &str,
        ask: &InvokeAsk,
    ) -> Result<(TaskId, String), String> {
        if let Some(problem) = self.run_problem() {
            return Err(problem);
        }
        let conversation = self.state().current.clone();
        let conversation = conversation.ok_or_else(|| NO_CONVERSATION.to_owned())?;
        let definition = self.item_agent(&ask.agent, &conversation)?;
        let count = ask.items.len();
        let plural = if count == 1 { "" } else { "s" };
        let task_title = format!("{} on {count} item{plural}", ask.agent);
        let args = DispatchArgs {
            specialist: ask.agent.clone(),
            title: task_title.clone(),
            task: task_text(ask),
            constraints: Vec::new(),
            acceptance: Vec::new(),
            live_view: false,
            items: ask.items.clone(),
            target: None,
            new_panels: Vec::new(),
            focus: None,
            ambiguous: false,
            animation: None,
            slot: None,
            count: None,
        };
        if let Some(problem) = self.items_problem(&args) {
            return Err(problem);
        }
        let project = context::project_block(self.manifest().as_ref(), &self.project.name);
        let mut inputs = vec![
            ("project".to_owned(), project),
            (PANEL.to_owned(), title.to_owned()),
        ];
        inputs.extend(selection_input(ask).map(|selection| (SELECTION.to_owned(), selection)));
        self.launch_task(Launch {
            args,
            definition,
            conversation,
            caller: None,
            scout: None,
            context: inputs,
            allow: Vec::new(),
            filing: false,
            resolving: None,
        })
        .map(|task| (task, task_title))
        .inspect(|_| tracing::debug!(%panel, agent = %ask.agent, "a panel started an agent"))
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

#[cfg(test)]
mod tests {
    use panel_spec::slice::Region;

    use super::*;

    fn ask(items: &[&str], region: Option<Region>) -> InvokeAsk {
        InvokeAsk {
            agent: "painter".to_owned(),
            prompt: "  Make it blue ".to_owned(),
            items: items.iter().map(|key| (*key).to_owned()).collect(),
            region,
            halo: Some(0.1),
            ..InvokeAsk::default()
        }
    }

    #[test]
    fn the_task_says_what_to_work_on_and_where() {
        let whole = ask(&["brand/a"], None);
        assert_eq!(
            task_text(&whole),
            "Make it blue\n\nWork on these items, which the items input describes: brand/a."
        );
        assert_eq!(selection_input(&whole), None);
        let rect = Region::Rect {
            x: 1.0,
            y: 2.0,
            w: 3.0,
            h: 4.0,
        };
        let part = ask(&[], Some(rect));
        let text = task_text(&part);
        assert!(text.contains("make new ones"), "{text}");
        assert!(text.ends_with("there to read."), "{text}");
        let selection: serde_json::Value =
            serde_json::from_str(&selection_input(&part).unwrap()).unwrap();
        assert_eq!(selection["region"]["shape"], "rect");
        assert_eq!(selection["halo"], 0.1);
        let silent = InvokeAsk {
            prompt: " ".to_owned(),
            ..whole
        };
        assert!(task_text(&silent).starts_with("Work on"));
    }

    #[test]
    fn a_press_while_its_task_goes_finds_it() {
        let going = Going::default();
        let asked = ask(&["brand/a"], None);
        assert_eq!(going.of(&asked, |_| true), None);
        going.started(&asked, TaskId("t1".to_owned()), "painter".to_owned());
        assert_eq!(
            going.of(&asked, |_| true),
            Some((TaskId("t1".to_owned()), "painter".to_owned()))
        );
        assert_eq!(going.of(&ask(&["brand/b"], None), |_| true), None);
        assert_eq!(going.of(&asked, |_| false), None, "an ended task is gone");
        assert_eq!(going.of(&asked, |_| true), None);
    }
}
