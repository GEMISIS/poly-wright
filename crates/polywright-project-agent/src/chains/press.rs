//! A plan a panel's button starts: its press needed a piece that is still
//! empty, so the agents that make it run first and the press's own task
//! follows, as one plan asked about once.
//!
//! In the chat a dispatch missing a prerequisite is refused, and the
//! Project Agent sends it again with the makers in front
//! ([`crate::prereqs`]). A button has no agent to send it again, so
//! PolyWright puts the makers in front itself ([`Service::press_plan`]):
//! one step for the pieces the press lacks, one before it for the pieces
//! those lack, and so on, up to the steps a plan takes. Each maker is
//! asked for its one piece from what the item says. The user's press is
//! the gesture; where their settings ask before a dispatch that spends,
//! the whole plan is asked about once, in the open conversation, with no
//! tool call behind the question ([`Service::press_answered`]).
//!
//! The button stays claimed while its plan runs, so a second press starts
//! nothing, and shows its own task going once that starts, with the
//! inputs the press gave it. A plan that stops says so in the
//! conversation and frees the button.

use std::sync::Arc;

use polywright_backend::tools::{DispatchArgs, MAX_STEPS};
use polywright_core::conversation::Question;
use polywright_core::decision::DecisionStatus;
use polywright_core::worker::{Event, NoticeLevel};
use polywright_core::{ConversationId, TaskId};

use super::{Chain, ChainPlan, Press, chain_question};
use crate::prereqs::{Made, Missing, made_by, pieces};
use crate::service::Service;
use crate::setup_flow::setup_args;
use crate::spec_first::Refused;
use crate::tasks::Launch;

/// What a press is told while its plan's question waits for an answer.
pub(crate) const ASKED: &str =
    "This button's plan waits for your answer in the conversation: answer it there first.";

/// What a press is refused with when its pieces need more steps than a
/// plan takes.
pub(crate) const TOO_DEEP: &str = "What this makes needs pieces that need other pieces first, \
    more steps deep than one press carries through. Make the earliest pieces first, from \
    their own buttons or by asking the Project Agent, then press this again.";

/// What a press's plan came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Planned {
    /// What the panel is told.
    pub(crate) said: String,
    /// Whether the plan started, so the button stays claimed; asked about
    /// first, it is free until the answer.
    pub(crate) started: bool,
}

/// The dispatch that makes `piece`: its maker, on that item, filling that
/// piece alone, from what the item says.
pub(crate) fn maker_dispatch(piece: &Missing) -> DispatchArgs {
    let what = format!("{}'s {}", piece.item, piece.slot);
    let task = format!("Make {what} from what the item says.");
    let mut args = setup_args(&piece.maker, &format!("Make {what}"), task);
    args.items = vec![piece.item.to_string()];
    args.target = Some(piece.item.to_string());
    args.slot = Some(piece.slot.clone());
    args
}

/// "that is" for one piece, "those are" for several.
fn those(missing: &[Missing]) -> &'static str {
    match missing.len() {
        1 => "that is",
        _ => "those are",
    }
}

impl Service {
    /// The plan for a press of `press` whose own dispatch `pressed` lacks
    /// `missing`: the makers of those pieces in front, each level's own
    /// makers before it. Where the user is asked
    /// before a dispatch of any step, the plan is asked about in
    /// `conversation`; otherwise it starts.
    pub(crate) fn press_plan(
        self: &Arc<Self>,
        press: Press,
        pressed: DispatchArgs,
        conversation: &ConversationId,
        missing: &[Missing],
    ) -> Result<Planned, Refused> {
        let mut made: Vec<Made> = Vec::new();
        let mut levels: Vec<Vec<DispatchArgs>> = Vec::new();
        let mut frontier = missing.to_vec();
        while !frontier.is_empty() {
            // The makers' steps and the press's own are a plan's most.
            if levels.len() + 2 > MAX_STEPS {
                return Err(TOO_DEEP.to_owned().into());
            }
            let step: Vec<DispatchArgs> = frontier.iter().map(maker_dispatch).collect();
            made.extend(step.iter().filter_map(made_by));
            let mut next: Vec<Missing> = Vec::new();
            for piece in step.iter().flat_map(|args| self.missing_for(args, &made)) {
                if !next.contains(&piece) {
                    next.push(piece);
                }
            }
            levels.push(step);
            frontier = next;
        }
        // The deepest pieces first. Each maker's dispatch is PolyWright's
        // own, on an item and a piece it just read; a step is held to
        // what any dispatch is when it starts.
        let mut steps: Vec<Vec<DispatchArgs>> = levels.into_iter().rev().collect();
        let title = pressed.title.clone();
        steps.push(vec![pressed]);
        let plan = ChainPlan { steps };
        let from = pieces(missing);
        let first = those(missing);
        if self.asks_before(&plan) {
            let mut question = chain_question(&plan);
            question.prompt = format!(
                "\u{201c}{title}\u{201d} is made from {from}, so {first} made first.\n\n{}",
                question.prompt
            );
            self.chains().ask(&question.id, plan, press);
            self.ask_duplicate(conversation, &question);
            let said = format!(
                "It is made from {from}: answer the question in the conversation to make \
                 that first."
            );
            return Ok(Planned {
                said,
                started: false,
            });
        }
        match self.begin_chain(conversation, None, plan, Some(press)) {
            (_, false) => Ok(Planned {
                said: format!(
                    "It is made from {from}, so {first} made first: it follows by itself \
                     once that has landed."
                ),
                started: true,
            }),
            (said, true) => Err(said.into()),
        }
    }

    /// The user answered `question`, about a press's plan, in `id`: on
    /// yes the button is claimed and the plan starts; either way the
    /// question is no longer kept.
    pub(crate) fn press_answered(
        self: &Arc<Self>,
        id: &ConversationId,
        question: &Question,
        yes: bool,
        choice: &str,
    ) {
        let status = match yes {
            true => DecisionStatus::Accepted,
            false => DecisionStatus::Rejected,
        };
        self.decided(id, question, choice, status);
        let Some((plan, press)) = self.chains().answered(&question.id).filter(|_| yes) else {
            return;
        };
        let key = press.key.clone();
        let going = &self.panels.going;
        if let Err(title) = going.claim(&key, &|task| self.press_live(task)) {
            return self.emit(Event::Notice {
                level: NoticeLevel::Info,
                text: format!("\u{201c}{title}\u{201d} is already working on this."),
            });
        }
        let (said, failed) = self.begin_chain(id, None, plan, Some(press));
        if failed {
            going.release(&key);
            self.warn(said);
        }
    }

    /// Start `args`, a dispatch of the press's plan `chain`, as a press
    /// starts a task: with no call behind it. The press's own dispatch,
    /// the plan's last, gets the inputs the press gave it, and its button
    /// shows it going.
    pub(crate) fn start_pressed(
        self: &Arc<Self>,
        chain: &Chain,
        args: &DispatchArgs,
    ) -> Result<(TaskId, String), String> {
        let last = chain.at + 1 == chain.steps.len();
        let press = chain.press.as_ref().filter(|_| last);
        let context = match press {
            Some(press) => press.context.clone(),
            None => {
                let manifest = self.manifest();
                let project = crate::context::project_block(manifest.as_ref(), &self.project.name);
                vec![("project".to_owned(), project)]
            }
        };
        let definition = self.item_agent(&args.specialist, &chain.conversation)?;
        let task = self.launch_task(Launch {
            args: args.clone(),
            definition,
            conversation: chain.conversation.clone(),
            caller: None,
            scout: None,
            context,
            allow: Vec::new(),
            filing: false,
            resolving: None,
        })?;
        if let Some(press) = press {
            let going = &self.panels.going;
            going.started(&press.key, task.clone(), args.title.clone());
            self.call_started(&press.panel, press.key.clone(), &task, &args.title);
        }
        let words = crate::task_tools::started(&args.title, &task);
        Ok((task, words))
    }
}
