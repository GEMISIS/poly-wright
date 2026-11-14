//! When a wait of `polywright chat` is over, and what the session says
//! when its input ends while something is still in hand.
//!
//! Setting the project up comes in two notions, kept apart by name:
//! - *under way* ([`ChatState::setup_under_way`]): begun and not over.
//!   Only then do its agents' proposals and its model requests hold it.
//! - *in hand* ([`ChatState::setup_in_hand`]): under way, or over with a
//!   step of it running again by itself (an agent tried again, the live
//!   view client's coder). A wait goes on while it is, as it does while a
//!   task runs. Once setup is over a proposal holds nothing of it, so it
//!   never ends such a wait: with the live view client's coder running, a
//!   proposal waiting ended every wait as it began, as in run 8.
//!
//! A setup read back and *paused* at a step that had not started
//! ([`ChatState::setup_paused`]) is under way and yet in hand only while a
//! run it already had still goes: nothing new of it starts until the
//! user's `/continue`, so no wait is held on it.

use polywright_core::{CreationStep, TaskStatus};

use super::{AGAIN, ChatState, render, step_name};

/// What the session says of a paused setup as it leaves at the end of the
/// input.
const STILL_PAUSED: &str = "Setting up is still paused: /continue, in `polywright chat` \
     in this project, carries it on.\n";

impl ChatState {
    /// Whether nothing is in hand, or what is cannot go on without the user.
    ///
    /// - A Project Agent turn is held only by its own question. A task
    ///   asking for approval, a model request and a proposed agent do not
    ///   hold it (the service answers their calls at once and tells the
    ///   Project Agent the user's answer later): each prints on a line of
    ///   its own when it arrives, and the wait goes on to the turn's end. A
    ///   task's approval then ends it. In run 8 a proposal left unanswered
    ///   ended every later wait as it began, so piped lines went in mid-turn.
    /// - Setting a project up, while it is under way, is held by its agents'
    ///   proposals and its model requests ([`ChatState::setup_needs_user`]).
    pub(super) fn settled(&self) -> bool {
        let turn = self.turn_running || self.awaiting_turn;
        self.held_on_user()
            || (self.setup_under_way() && !turn && self.setup_needs_user())
            || !(turn || self.tasks_active() || self.setup_in_hand() || self.requests.busy())
    }

    /// Whether a question, or a task's request outside a turn, waits on the
    /// user: either ends any wait at once.
    fn held_on_user(&self) -> bool {
        !self.questions.is_empty() || (!self.inputs.is_empty() && !self.turn_running)
    }

    /// Whether setting up cannot go on without the user. While someone can
    /// answer, any proposal or model request waiting is enough. Once the
    /// input has ended nobody can: setting up is waited for while a step
    /// still runs by itself, and in run 8 the first proposal ended that
    /// wait while three agents were still being designed. A step a model
    /// request holds on the user's answer still reads as running; the
    /// request names it, so it doesn't count as moving.
    fn setup_needs_user(&self) -> bool {
        self.requests.holds_setup() && !(self.input_over && !self.moving().is_empty())
    }

    /// The steps of setting up that can still move by themselves.
    fn moving(&self) -> Vec<CreationStep> {
        self.creation.moving(&self.requests.held_steps())
    }

    /// What the session says, once, when the input ends while setting up
    /// still moves by itself: what it waits for before it leaves. Empty
    /// when nothing moves, or when a question or a task's request waits,
    /// which ends the wait at once: a step whose task waits for an approval
    /// still reads as running, and the session said it waited for it, then
    /// left at once.
    pub fn going_on(&self) -> String {
        let moving: Vec<&str> = self.moving().into_iter().map(step_name).collect();
        if !self.setup_in_hand() || self.held_on_user() || moving.is_empty() {
            return String::new();
        }
        format!(
            "The input has ended: waiting while setting up goes on ({}).\n",
            moving.join(", ")
        )
    }

    /// What still waits on the user when the input ends while setting up
    /// is in hand or paused: the questions and tasks' requests waiting for an answer,
    /// with the command that gives it; what holds setting up while it is
    /// under way; then, in a sentence of its own, what else waits (an inbox
    /// entry, a draft, an agent to try again), which holds nothing up;
    /// last, that setting up is still paused, and how it is continued.
    /// Empty when nothing waits.
    pub fn left_waiting(&self) -> String {
        let (holding, also) = (self.requests.waiting(), self.requests.also_waiting());
        let mut answers: Vec<String> = self
            .inputs
            .iter()
            .map(|input| {
                let task = render::short_id(&input.task.0);
                format!("task {task}'s request (/approve or /deny)")
            })
            .collect();
        if !self.questions.is_empty() {
            answers.push("the Project Agent's question (/answer)".to_string());
        }
        let mut said = Vec::new();
        if !answers.is_empty() {
            said.push(format!("Waiting for your answer: {}.", answers.join(", ")));
        }
        if self.setup_under_way() && !holding.is_empty() {
            said.push(format!("Setting up waits for you: {}.", holding.join(", ")));
        }
        if !also.is_empty() {
            let also = also.join(", ");
            said.push(format!("Also waiting for you, holding nothing up: {also}."));
        }
        let paused = match self.setup_paused() {
            true => STILL_PAUSED,
            false => "",
        };
        let jobs = self.jobs_left();
        match said.is_empty() {
            true => format!("{jobs}{paused}"),
            false => format!("{} {AGAIN}{jobs}{paused}", said.join(" ")),
        }
    }

    /// Whether setting the project up is paused: read back, at a step
    /// that had not started, which only `/continue` starts.
    pub fn setup_paused(&self) -> bool {
        self.creation.paused()
    }

    /// Whether setting the project up is under way: begun and not over.
    pub fn setup_under_way(&self) -> bool {
        self.creation.under_way()
    }

    /// Whether setting the project up is in hand: under way, or over with a
    /// step of it running again by itself.
    pub fn setup_in_hand(&self) -> bool {
        self.creation.in_hand()
    }

    fn tasks_active(&self) -> bool {
        self.tasks.values().any(|task| {
            self.live.contains(&task.id)
                && matches!(
                    task.status,
                    TaskStatus::Queued | TaskStatus::Starting | TaskStatus::Running { .. }
                )
        })
    }
}
