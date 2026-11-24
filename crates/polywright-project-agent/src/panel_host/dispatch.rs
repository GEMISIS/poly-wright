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
//! agent, items and slot is going, or starting, starts nothing
//! ([`Going`]): two presses at once start one task.
//!
//! A button with a fixed context (an `item` param, or a component bound
//! to one item, [`InvokeAsk::only`]) is about that one item. With a
//! `slot`, it remakes that part only: the [`crate::feed::SCOPE`] input
//! says so in words, the run is fed that item alone, may change only it,
//! and its output lands on that part. Without a `slot`, the item is the
//! context to work from, not a fence: the request says what changes (a
//! script fix asked from a level), and the run is fed and lands as any
//! dispatch on items does. What a button started is kept with its key, so
//! its state shows on the button ([`super::actions`]).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use panel_spec::ActionKey;
use polywright_backend::SpecialistDefinition;
use polywright_backend::tools::DispatchArgs;
use polywright_core::worker::InvokeAsk;
use polywright_core::{ConversationId, TaskId};
use serde_json::json;

use crate::context;
use crate::designing::Ready;
use crate::service::Service;
use crate::spec_first::Refused;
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
    /// A task on the same agent, items and slot was going (or starting)
    /// already: its title.
    Going(String),
    /// What it makes needs pieces that are still empty, so their makers
    /// run first and its own task follows, as one plan
    /// ([`crate::chains::press`]): what the panel is told.
    Planned(String),
    /// Such a plan was asked about already, and waits for the answer.
    Asked,
}

/// What starting a press's dispatch came to.
enum Pressed {
    /// Its task started: its id and title.
    Started(TaskId, String),
    /// It became a plan with its pieces' makers in front.
    Planned(crate::chains::press::Planned),
}

/// A press's claim on its key: starting, or the task it started.
type Claim = Option<(TaskId, String)>;

/// The tasks agent buttons started (or are starting), by their work's key
/// (agent, items and slot), for the busy guard: a key claimed is never
/// started twice at once, and different keys go independently.
#[derive(Debug, Default)]
pub(crate) struct Going(Mutex<BTreeMap<ActionKey, Claim>>);

impl Going {
    /// Claim `key` for a press, unless it is starting or its task is going
    /// (by `live`): then the title of what is going.
    pub(crate) fn claim(
        &self,
        key: &ActionKey,
        live: &dyn Fn(&TaskId) -> bool,
    ) -> Result<(), String> {
        let mut going = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        going.retain(|_, claim| claim.as_ref().is_none_or(|(task, _)| live(task)));
        match going.get(key) {
            Some(Some((_, title))) => Err(title.clone()),
            Some(None) => Err(key.agent_id().unwrap_or_default().to_owned()),
            None => {
                going.insert(key.clone(), None);
                Ok(())
            }
        }
    }

    /// Note that `task`, titled `title`, was started for `key`.
    pub(crate) fn started(&self, key: &ActionKey, task: TaskId, title: String) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key.clone(), Some((task, title)));
    }

    /// The press whose task is `from` goes on as `to`: a plan task
    /// ([`crate::spec_first`]) followed by the task it stood in for.
    pub(crate) fn follow_on(&self, from: &TaskId, to: &TaskId) {
        let mut going = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        for (task, _) in going.values_mut().flatten() {
            if task == from {
                *task = to.clone();
            }
        }
    }

    /// Let `key` go: its press started nothing.
    pub(crate) fn release(&self, key: &ActionKey) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(key);
    }
}

/// The task an agent button asks of its agent. The panel it came from goes
/// in the `panel` input, the region in `selection`.
pub(crate) fn task_text(ask: &InvokeAsk) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !ask.prompt.trim().is_empty() {
        parts.push(ask.prompt.trim().to_owned());
    }
    parts.push(match (scope_input(ask), ask.items.as_slice()) {
        (Some(scope), _) => scope,
        (None, []) => "The panel names no items: work from the request, making new items only when it asks for them.".to_owned(),
        (None, [item]) if ask.only => format!(
            "Work from {item}, which the items input describes: it is what the request is \
             about. Change what the request asks for."
        ),
        (None, keys) => format!(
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
    if !ask.copy.is_empty() {
        parts.push(format!(
            "Copied for this request, which the copied input describes: {}. It is what to \
             place where the request says, never what to change.",
            ask.copy.join(", ")
        ));
    }
    parts.join("\n\n")
}

/// The [`crate::feed::SCOPE`] input for an `ask` with a fixed context and
/// a `slot`: the one part of the one item it may change, in words. A fixed
/// item with no slot is context, not a fence: it has none.
pub(crate) fn scope_input(ask: &InvokeAsk) -> Option<String> {
    let (true, [item], Some(slot)) = (ask.only, ask.items.as_slice(), &ask.slot) else {
        return None;
    };
    Some(format!(
        "Work on {item}, which the items input describes: make its {slot} part again. \
         Change only {item}'s {slot}; nothing else."
    ))
}

/// The most characters of a typed request a task's title shows.
pub(crate) const TITLE_CHARS: usize = 60;

/// The task's title for `ask`: what the user typed in the button's request
/// box when they typed something (its first line, cut to [`TITLE_CHARS`]),
/// so the task is named in their words; else its agent on the one fixed
/// item, or on how many.
pub(crate) fn task_title(ask: &InvokeAsk) -> String {
    let typed = ask.typed.as_deref().unwrap_or_default();
    if let Some(line) = typed.lines().map(str::trim).find(|line| !line.is_empty()) {
        return match line.char_indices().nth(TITLE_CHARS) {
            Some((at, _)) => format!("{}…", line.get(..at).unwrap_or(line).trim_end()),
            None => line.to_owned(),
        };
    }
    match (ask.only, ask.items.as_slice()) {
        (true, [item]) => format!("{} on {item}", ask.agent),
        (_, items) => {
            let count = items.len();
            let plural = if count == 1 { "" } else { "s" };
            format!("{} on {count} item{plural}", ask.agent)
        }
    }
}

/// The dispatch's count and whether it draws only what is missing, for
/// `ask` on a part that holds `held` files: only a button that remakes one
/// part says which of its pictures to draw (its `pieces` param, one more
/// for an `add`); any other asks for neither.
pub(crate) fn pieces_asked(ask: &InvokeAsk, held: Option<usize>) -> (Option<u32>, bool) {
    held.map_or((None, false), |held| ask.pieces.asked(held))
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
    ) -> Result<Dispatched, Refused> {
        let key = ask.key();
        if self.chains().asking(&key) {
            return Ok(Dispatched::Asked);
        }
        let going = &self.panels.going;
        if let Err(title) = self.claim_press(&key) {
            return Ok(Dispatched::Going(title));
        }
        let pressed = self
            .dispatch_items(panel, title, ask)
            .inspect_err(|_| going.release(&key))?;
        match pressed {
            Pressed::Started(task, started) => {
                going.started(&key, task.clone(), started.clone());
                self.call_started(panel, key, &task, &started);
                Ok(Dispatched::Started(task, started))
            }
            Pressed::Planned(planned) => {
                // Asked about first, the button is free until the answer.
                if !planned.started {
                    going.release(&key);
                }
                Ok(Dispatched::Planned(planned.said))
            }
        }
    }

    /// Claim the button `key` for a press, unless its work is starting or
    /// going: then the title of what is. A task a press started holds its
    /// button while it is going, and while it is a plan of the item's
    /// values whose end isn't handled yet, which goes on into the task it
    /// stood in for ([`crate::spec_first`]).
    pub(crate) fn claim_press(&self, key: &ActionKey) -> Result<(), String> {
        let live = |task: &TaskId| {
            let state = self.state();
            let record = state.tasks.get(task).map(|live| &live.record);
            let going = record.is_some_and(|record| !record.status.is_terminal());
            going | self.spec_plans().holds(task)
        };
        self.panels.going.claim(key, &live)
    }

    /// How many files the item `item` keeps in its `slot`: none when it
    /// isn't there.
    fn held(&self, item: &str, slot: &str) -> usize {
        let record = polywright_core::item::ItemKey::parse(item)
            .ok()
            .and_then(|key| self.item(&key).ok().flatten());
        record.map_or(0, |record| {
            record.parts.iter().filter(|part| part.slot == slot).count()
        })
    }

    /// Start `ask`, from the panel `panel` (titled `title`), as a task in
    /// the open conversation: its id and title, or why it can't start. A
    /// dispatch made from pieces that are still empty becomes a plan with
    /// their makers in front ([`crate::chains::press`]).
    fn dispatch_items(
        self: &Arc<Self>,
        panel: &str,
        title: &str,
        ask: &InvokeAsk,
    ) -> Result<Pressed, Refused> {
        if let Some(problem) = self.run_problem() {
            return Err(problem.into());
        }
        let conversation = self.state().current.clone();
        let conversation = conversation.ok_or_else(|| NO_CONVERSATION.to_owned())?;
        let definition = self.item_agent(&ask.agent, &conversation)?;
        let task_title = task_title(ask);
        let scope = scope_input(ask);
        let held = match (&scope, &ask.slot) {
            (Some(_), Some(slot)) => Some(self.held(&ask.items[0], slot)),
            _ => None,
        };
        let (count, missing) = pieces_asked(ask, held);
        let args = DispatchArgs {
            copy: ask.copy.clone(),
            repairing: None,
            specialist: ask.agent.clone(),
            title: task_title.clone(),
            task: task_text(ask),
            constraints: Vec::new(),
            acceptance: Vec::new(),
            live_view: false,
            items: ask.items.clone(),
            target: scope
                .as_ref()
                .and(ask.slot.as_ref())
                .and(ask.items.first().cloned()),
            new_panels: Vec::new(),
            focus: None,
            ambiguous: false,
            animation: None,
            slot: scope.as_ref().and(ask.slot.clone()),
            count,
            missing,
            file: None,
            inputs: Default::default(),
        };
        if let Some(problem) = self.items_problem(&args) {
            return Err(problem.into());
        }
        let project = context::project_block(self.manifest().as_ref(), &self.project.name);
        let mut inputs = vec![
            ("project".to_owned(), project),
            (PANEL.to_owned(), title.to_owned()),
        ];
        inputs.extend(selection_input(ask).map(|selection| (SELECTION.to_owned(), selection)));
        inputs.extend(scope.map(|scope| (crate::feed::SCOPE.to_owned(), scope)));
        let missing = self.missing_for(&args, &[]);
        if !missing.is_empty() {
            let press = crate::chains::Press {
                panel: panel.to_owned(),
                key: ask.key(),
                context: inputs,
            };
            let planned = self.press_plan(press, args, &conversation, &missing)?;
            return Ok(Pressed::Planned(planned));
        }
        self.launch_refusing(Launch {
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
        .inspect(|task| {
            tracing::info!(
                %panel,
                agent = %ask.agent,
                task = %task.0,
                template = %ask.template,
                prompt = %ask.prompt,
                "a panel started an agent with its rendered prompt"
            );
        })
        .map(|task| Pressed::Started(task, task_title))
    }

    /// The agent `agent` as a task runs it: a built-in one, or the
    /// project's own, routed to a model that handles what it works with, as
    /// the Project Agent's dispatch routes it.
    pub(crate) fn item_agent(
        &self,
        agent: &str,
        conversation: &ConversationId,
    ) -> Result<SpecialistDefinition, String> {
        if let Some(definition) = self.catalog.specialist(agent) {
            // One whose models are picked for each file (the media editor)
            // runs only from a request that names the file.
            if definition.models_per_task() {
                return Err(crate::media_edit::NOT_ITS_GRAPH.to_owned());
            }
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
        assert!(text.contains("work from the request"), "{text}");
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
        // What it copies is named as what to place, never what to change.
        let copying = InvokeAsk {
            copy: vec!["enemy/slime".to_owned()],
            ..ask(&[], None)
        };
        assert!(task_text(&copying).ends_with(
            "Copied for this request, which the copied input describes: enemy/slime. It \
                 is what to place where the request says, never what to change."
        ));
    }

    #[test]
    fn a_typed_request_names_its_task_in_the_user_s_words() {
        // The magic-demo Gameplay panel could only offer fixed prompts; a
        // request box sends what the user typed, and the task says it.
        let typed = |text: &str| InvokeAsk {
            typed: Some(text.to_owned()),
            ..ask(&["mage/fiona"], None)
        };
        assert_eq!(
            task_title(&typed("\n  Add a double jump  \nwith a short cooldown")),
            "Add a double jump"
        );
        let long = "Make the slime patrol between the two ledges and turn when it reaches one";
        let title = task_title(&typed(long));
        assert_eq!(title.chars().count(), TITLE_CHARS + 1, "{title}");
        assert!(title.ends_with('…') && long.starts_with(title.trim_end_matches('…')));
        // Nothing typed (an optional box, or none): named as any button's.
        assert_eq!(task_title(&typed("  \n ")), "painter on 1 item");
        assert_eq!(task_title(&ask(&[], None)), "painter on 0 items");
    }

    #[test]
    fn a_fixed_context_says_its_one_item_and_part() {
        let mut fixed = ask(&["sprite/frog"], None);
        fixed.only = true;
        assert_eq!(task_title(&fixed), "painter on sprite/frog");
        // With no slot, the item is context: no fence, and the request
        // says what changes (live run 6's script fix asked from a level).
        assert_eq!(scope_input(&fixed), None);
        let text = task_text(&fixed);
        assert!(
            text.ends_with(
                "Work from sprite/frog, which the items input describes: it is what the \
                 request is about. Change what the request asks for."
            ),
            "{text}"
        );
        fixed.slot = Some("sheet".to_owned());
        let words = scope_input(&fixed).unwrap();
        assert!(words.contains("Change only sprite/frog's sheet"), "{words}");
        assert!(task_text(&fixed).contains(&words));
        // Not fixed, or on two items: no scope, and counted.
        let loose = ask(&["sprite/frog"], None);
        assert_eq!(scope_input(&loose), None);
        assert_eq!(task_title(&loose), "painter on 1 item");
        let mut two = ask(&["sprite/frog", "sprite/beetle"], None);
        two.only = true;
        two.slot = Some("sheet".to_owned());
        assert_eq!(scope_input(&two), None);
        assert_eq!(task_title(&two), "painter on 2 items");
    }

    #[test]
    fn a_key_is_claimed_once_until_its_task_ends() {
        let going = Going::default();
        let frog = ActionKey::agent("painter", vec!["sprite/frog".into()], Some("sheet".into()));
        let beetle = ActionKey::agent(
            "painter",
            vec!["sprite/beetle".into()],
            Some("sheet".into()),
        );
        assert_eq!(going.claim(&frog, &|_| true), Ok(()));
        // A second press while the first is starting starts nothing.
        assert_eq!(going.claim(&frog, &|_| true), Err("painter".to_owned()));
        // Another context goes on its own.
        assert_eq!(going.claim(&beetle, &|_| true), Ok(()));
        going.release(&beetle);
        going.started(
            &frog,
            TaskId("t1".to_owned()),
            "painter on sprite/frog".to_owned(),
        );
        assert_eq!(
            going.claim(&frog, &|_| true),
            Err("painter on sprite/frog".to_owned())
        );
        // Once its task ended, the key is free again.
        assert_eq!(going.claim(&frog, &|_| false), Ok(()));
        assert_eq!(going.claim(&beetle, &|_| true), Ok(()));
    }
}
