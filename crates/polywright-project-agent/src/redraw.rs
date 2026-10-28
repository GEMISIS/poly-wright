//! Redrawing the states an animation's run left out.
//!
//! A run that said it succeeded can still hand back no frame of a planned
//! state: its worker drew another state's frames in its place, or left the
//! state out. What it did draw lands, and the index lists only those states
//! (an editor shows a state the kind declares and the index lacks as an
//! empty one). Each state left out is then drawn again by the same agent,
//! on the same item and part, through the per-state dispatch
//! ([`AnimationAsk::state`]), at the same budget, once. So is a state that
//! came back short of frames (two of its four): the index lists the frames
//! it has, and its redraw draws only those it lacks, keeping the rest
//! ([`AnimationAsk::missing`]):
//!
//! ```mermaid
//! flowchart LR
//!   task["task: idle, walk drawn; attack none"] -->|lands idle, walk| item["hero/knight sprite"]
//!   task -->|queues| attack["redraw attack (once)"]
//!   attack -->|frames| item
//!   attack -->|none again| held["attack stays missing: held, with why"]
//! ```
//!
//! A redraw is marked on its job ([`Redraw`]) and is never redrawn: a state
//! it hands back no frame of stays missing, one it leaves short stays
//! short, and its task says so. States
//! left out together are redrawn one after another, never side by side, as
//! each rewrites the part's sheet and index.
//!
//! A redraw of a slice's media piece plays that piece's part in setting up
//! ([`Service::launch_part`]), so setting up waits for it and its summary
//! says how it ended; a state that stays missing is held there with why
//! ([`held_key`]).

use std::sync::Arc;

use polywright_core::item::ItemKey;
use polywright_core::kind::animation::job::{AnimationAsk, AnimationJob, Redraw};
use polywright_core::task::{ItemPlan, TaskRecord, TaskStatus};
use polywright_core::{ConversationId, TaskId};

use crate::designing::Ready;
use crate::service::Service;
use crate::slice::setup_args;
use crate::tasks::Launch;

/// How a redraw's task begins, before what the first task was asked.
pub(crate) const REDRAW_LEAD: &str = "Redraw a state the last run left out:";

/// Why a state is held when its one redraw handed back no frame either.
pub(crate) const NOT_AGAIN: &str = "no frame came back, even on its one redraw";

/// Why a state is held when its redraw was stopped.
pub(crate) const STOPPED: &str = "its redraw was stopped";

/// The planned states of an animation that got no frame, and the item its
/// frames were kept on (the target, when none were).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Undrawn {
    /// The item.
    pub(crate) item: Option<ItemKey>,
    /// The states, in the order planned.
    pub(crate) states: Vec<String>,
    /// The planned states that got fewer frames than planned, each with
    /// how many it has (`2 of 4 frames`), in the order planned: each is
    /// redrawn for the frames it lacks, keeping those it has.
    pub(crate) short: Vec<(String, String)>,
}

impl Undrawn {
    /// Every state owed frames: those with none, then those short of some.
    fn owed(&self) -> Vec<String> {
        let short = self.short.iter().map(|(state, _)| state.clone());
        self.states.iter().cloned().chain(short).collect()
    }
}

/// Why a state is held when its one redraw left it short of frames still:
/// how many it has (`has`).
pub(crate) fn still_short(has: &str) -> String {
    format!("it has {has}; the rest didn't come back, even on its one redraw")
}

/// Why a redraw (`job`) of `target`'s part failed: it handed back no frame
/// either, so its state stays missing.
pub(crate) fn stays_missing(job: &AnimationJob, target: Option<&ItemKey>) -> String {
    let states: Vec<&str> = job.states.iter().map(|plan| plan.name.as_str()).collect();
    let whose = target.map_or_else(|| job.kind.to_string(), ToString::to_string);
    format!(
        "No frame of {} came back on its one redraw either, so it stays missing from {whose}'s \
         {}; the states drawn before keep what they have.",
        states.join(", "),
        job.slot,
    )
}

/// The key a state of the slice's piece `part` that stays missing is held
/// under in the creation record's `slice_done`, with why.
pub(crate) fn held_key(part: &str, state: &str) -> String {
    format!("{part}/{state}")
}

/// The task of what a redraw (`plan`) was asked: what its first task was
/// asked, under the lead that says which state to draw again.
fn redraw_task(plan: &ItemPlan, item: &ItemKey, slot: &str, state: &str) -> String {
    let asked = plan.prompt.trim();
    // A redraw after a redraw is asked what the first task was.
    let asked = match asked.strip_prefix(REDRAW_LEAD) {
        Some(rest) => rest.split_once("\n\n").map_or("", |(_, first)| first),
        None => asked,
    };
    format!(
        "{REDRAW_LEAD} draw the {state} state of {item}'s {slot} again; its other states \
         stay as they are.\n\n{asked}"
    )
    .trim_end()
    .to_string()
}

impl Service {
    /// The slice's media piece `task` plays in setting up, while setting
    /// up is under way.
    fn media_part(&self, task: &TaskId) -> Option<String> {
        let record = self.creation_record().filter(|record| !record.finished)?;
        let media = format!("{}media_", polywright_core::creation::SLICE_PART);
        record
            .tasks
            .iter()
            .find(|(part, id)| *id == task && part.starts_with(&media))
            .map(|(part, _)| part.clone())
    }

    /// Hold each of `states` of the slice's piece `part`, with `why`.
    fn hold_states(&self, part: Option<&str>, states: &[String], why: &str) {
        let Some(part) = part else {
            return;
        };
        self.change_record(&mut |record| {
            for state in states {
                record
                    .slice_done
                    .insert(held_key(part, state), why.to_string());
            }
        });
    }

    /// `record` ended, its animation leaving `undrawn` out: start the
    /// redraw of the next state left out, once. A first task that
    /// succeeded queues every state it left out; a redraw holds its own
    /// state when it stays missing, and hands on to the next one queued.
    /// A redraw that can't start is said on `record`'s result, and the
    /// states it would have drawn stay missing.
    pub(crate) fn redraw_left_out(
        self: &Arc<Self>,
        record: &mut TaskRecord,
        undrawn: Option<Undrawn>,
    ) {
        let plan = record
            .landing
            .as_ref()
            .and_then(|landing| landing.items.clone());
        let found = plan.and_then(|plan| Some((plan.animation.clone()?, undrawn?, plan)));
        let Some((job, undrawn, plan)) = found else {
            return;
        };
        let part = self.media_part(&record.id);
        let (queue, of) = match &job.redraw {
            None if record.status == TaskStatus::Succeeded => (undrawn.owed(), record.id.clone()),
            None => return,
            Some(redraw) if record.status == TaskStatus::Cancelled => {
                let mut stopped = undrawn.owed();
                stopped.extend(redraw.then.iter().cloned());
                return self.hold_states(part.as_deref(), &stopped, STOPPED);
            }
            Some(redraw) => {
                self.hold_states(part.as_deref(), &undrawn.states, NOT_AGAIN);
                for (state, has) in &undrawn.short {
                    let held = std::slice::from_ref(state);
                    self.hold_states(part.as_deref(), held, &still_short(has));
                }
                (redraw.then.clone(), redraw.of.clone())
            }
        };
        let Some((state, then)) = queue.split_first() else {
            return;
        };
        let item = undrawn.item.or_else(|| plan.target.clone());
        let started = item
            .ok_or_else(|| "it has no item to draw on".to_string())
            .and_then(|item| {
                let redraw = Redraw {
                    of,
                    then: then.to_vec(),
                };
                let at = (&item, state.as_str(), redraw);
                self.start_redraw(record, &plan, &job, at, part.as_deref())
            });
        if let Err(why) = started {
            let states = queue.join(", ");
            let said = format!("The redraw of {states} couldn't start: {why}. It stays missing.");
            self.hold_states(
                part.as_deref(),
                &queue,
                &format!("its redraw couldn't start: {why}"),
            );
            let mut result = record.result.clone().unwrap_or_default();
            result.notes.push(said);
            record.result = Some(result);
            self.save_and_show(record);
        }
    }

    /// Start the redraw of `state` of `item`'s part `job` animates, by the
    /// agent of `plan`, as `redraw` says; as the slice's piece `part` when
    /// `record` plays one. Err says why it couldn't start.
    fn start_redraw(
        self: &Arc<Self>,
        record: &TaskRecord,
        plan: &ItemPlan,
        job: &AnimationJob,
        (item, state, redraw): (&ItemKey, &str, Redraw),
        part: Option<&str>,
    ) -> Result<TaskId, String> {
        let agent = self
            .project_specialist(&plan.agent)
            .ok_or_else(|| format!("there is no agent {:?} any more", plan.agent))?;
        let definition = match self.ready(&agent)? {
            Ready::Run(definition) => *definition,
            Ready::Hold(_) => return Err("it waits for a model that can draw it".to_string()),
        };
        let title = format!("Redraw {item}'s {state}");
        let task = redraw_task(plan, item, &job.slot, state);
        let mut args = setup_args(&agent.id, &title, task);
        args.constraints = record.constraints.clone();
        args.items = plan.from.iter().map(ToString::to_string).collect();
        args.target = Some(item.to_string());
        args.slot = Some(job.slot.clone());
        // Only the frames the state lacks: none at all draws it whole, a
        // state short of frames keeps those it has and gets the rest.
        args.animation = Some(AnimationAsk {
            state: Some(state.to_string()),
            missing: true,
            budget: job.budget,
            redraw: Some(redraw),
            ..AnimationAsk::default()
        });
        if let Some(part) = part {
            return self.launch_part(part, args, definition, Vec::new());
        }
        let conversation: ConversationId = record
            .conversation
            .clone()
            .ok_or_else(|| "its task belongs to no conversation".to_string())?;
        let project = crate::context::project_block(self.manifest().as_ref(), &self.project.name);
        self.launch_task(Launch {
            args,
            definition,
            conversation,
            caller: None,
            scout: None,
            context: vec![("project".to_string(), project)],
            allow: Vec::new(),
            filing: false,
            resolving: None,
        })
    }
}

#[cfg(test)]
mod tests;
