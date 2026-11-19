//! Planning a project beside the Project Agent's conversation.
//!
//! A project opens on its workspace, and the Project Creator's interview
//! runs in the chat in a conversation of its own. While it has not ended
//! the project is being planned ([`Planning`], said as
//! [`Event::Planning`]), and the chat can show either of two
//! conversations ([`Side`], [`Service::show_conversation`]): the
//! interview, or the Project Agent's. Showing one never stops the other:
//! a conversation's turn, its queue and its transcript go by its id, never
//! by which is shown, so what the interview says while the Project Agent's
//! conversation is shown is all there when the user comes back to it
//! ([`Event::ConversationOpened`] carries the whole history).
//!
//! The interview ends on a plan, asked as one question. What the plan
//! would make beyond the project's configuration goes out with it as
//! [`PlanParts`], and again each time its conversation is shown while the
//! question waits. The user can accept it without some of them
//! ([`Service::accept_plan`]): they are taken out of the proposal, and the
//! question is then answered with its first option, as it would be whole.
//! A plan asked before PolyWright restarted waits again once its interview
//! is read back ([`restore`]).

use std::sync::Arc;

use polywright_core::conversation::{Answer, ConversationKind, Question};
use polywright_core::plan::{LeftOut, PlanAgent, PlanParts, Side};
use polywright_core::worker::{Event, NoticeLevel, Subject};
use polywright_core::{ConversationId, QuestionId};

use crate::conversation::{Conversation, Purpose};
use crate::creator::Proposal;
use crate::service::{Service, State};
use crate::turn::conversation;
use crate::waiting::news_home;

mod restore;

pub(crate) use restore::waiting_plan;

/// Why the planning conversation can't be shown when no interview is
/// under way.
pub(crate) const NO_INTERVIEW: &str =
    "This project isn't being planned right now, so there is no planning conversation to show.";

/// Why parts can't be left out of a plan that no longer waits.
pub(crate) const NOT_WAITING: &str = "That plan is no longer waiting for your answer, so \
    nothing was set up. Ask the Project Creator to propose it again.";

/// A project being planned: its interview has not ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Planning {
    /// The Project Creator's interview.
    pub(crate) interview: ConversationId,
    /// The Project Agent's conversation shown beside it: the one open
    /// before planning started, or the one last shown since.
    pub(crate) beside: Option<ConversationId>,
}

/// The parts of `proposal`, asked as `question`, the user can leave out.
pub(crate) fn plan_parts(question: &Question, proposal: &Proposal) -> PlanParts {
    let args = &proposal.args;
    let starting_files = proposal.scaffolds();
    PlanParts {
        question: question.id.clone(),
        agents: args
            .agents
            .iter()
            .map(|agent| PlanAgent {
                id: agent.id.clone(),
                name: agent.name.clone(),
                purpose: agent.purpose.clone(),
            })
            .collect(),
        starting_files,
        live_view: starting_files && !args.live_view.trim().is_empty(),
    }
}

/// Take what the user `left` out of `proposal`. Its workflow keeps the
/// steps an agent left out was to do, so it still reads whole, and the
/// proposal remembers which agents those are: everything that reads the
/// accepted work is told they are not wanted
/// ([`crate::starting`]), where it would otherwise look for an agent that
/// was never set up.
pub(crate) fn leave_out(proposal: &mut Proposal, left: &LeftOut) {
    let args = &mut proposal.args;
    let (kept, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut args.agents)
        .into_iter()
        .partition(|agent| !left.agents.contains(&agent.id));
    args.agents = kept;
    proposal
        .left_out
        .extend(gone.into_iter().map(|agent| agent.id));
    if left.starting_files {
        args.starting_setup.clear();
    }
    // A live view is added to the starting files: without them, none.
    if left.starting_files || left.live_view {
        args.live_view.clear();
    }
}

impl Conversation {
    /// The parts of the plan this conversation still waits on, if its
    /// plan's question is unanswered.
    pub(crate) fn plan(&self) -> Option<PlanParts> {
        self.outstanding
            .iter()
            .filter_map(|call| call.asked.as_deref())
            .find_map(|asked| match &asked.purpose {
                Purpose::Create(proposal) => Some(plan_parts(&asked.question, proposal)),
                _ => None,
            })
    }

    /// The proposal waiting on `question`, if that is a plan still
    /// unanswered.
    pub(crate) fn plan_mut(&mut self, question: &QuestionId) -> Option<&mut Proposal> {
        self.outstanding
            .iter_mut()
            .filter_map(|call| call.asked.as_deref_mut())
            .filter(|asked| asked.question.id == *question)
            .find_map(|asked| match &mut asked.purpose {
                Purpose::Create(proposal) => Some(proposal),
                _ => None,
            })
    }
}

impl Service {
    /// AcceptPlan: take what the user `left` out of the plan asked as
    /// `question`, then answer it with its first option, exactly as
    /// [`Service::answer_question`] does. With nothing left out it is that
    /// answer; a conversation or question that is not there is refused as
    /// that answer is. A question that is there but is no plan still
    /// waiting (it was answered, or it was asked before PolyWright
    /// restarted and could not be read back: [`restore`]) is refused,
    /// since what was left out could not be honoured.
    pub(crate) fn accept_plan(
        self: &Arc<Self>,
        id: &ConversationId,
        question: &QuestionId,
        left: &LeftOut,
    ) {
        if !left.is_nothing() {
            let mut state = self.state();
            let asked = state
                .conversations
                .get_mut(id)
                .filter(|conversation| conversation.question(question).is_some());
            if let Some(conversation) = asked {
                let Some(proposal) = conversation.plan_mut(question) else {
                    let subject = Subject::Question(question.clone());
                    return self.refuse_with(
                        NoticeLevel::Warning,
                        subject,
                        NOT_WAITING.to_string(),
                    );
                };
                leave_out(proposal, left);
            }
        }
        self.answer_question(id, question, &Answer::Option(0));
    }

    /// The project is being planned in the interview `interview`, started
    /// from the chat: say so, and remember the Project Agent's conversation
    /// that was open, to show beside it.
    pub(crate) fn planning_started(
        &self,
        interview: &ConversationId,
        beside: Option<ConversationId>,
    ) {
        let mut state = self.state();
        // A second interview takes the first one's place.
        let before = state.planning.take().and_then(|planning| planning.beside);
        state.planning = Some(Planning {
            interview: interview.clone(),
            beside: beside.or(before),
        });
        self.emit(Event::Planning(true));
    }

    /// The interview ended: the project is planned no longer.
    pub(crate) fn planning_ended(&self, state: &mut State) {
        if state.planning.take().is_some() {
            self.emit(Event::Planning(false));
        }
    }

    /// Say whether the project is being planned, as the conversation `id`
    /// opens: an interview opened in a project that has its state (one
    /// read back after PolyWright restarted) is planning it.
    pub(crate) fn say_planning(&self, state: &mut State, id: &ConversationId) {
        let interview = matches!(state.conversations[id].kind, ConversationKind::Creator(_));
        if state.planning.is_none() && interview && self.store.exists() {
            state.planning = Some(Planning {
                interview: id.clone(),
                beside: None,
            });
        }
        self.emit(Event::Planning(state.planning.is_some()));
    }

    /// ShowConversation: make the Project Agent's conversation, or the
    /// interview, the open one, and show it with its whole history (and
    /// the interview's plan, when its question still waits). It starts no
    /// turn, and stops none: the conversation left keeps running. The
    /// interview's side is refused when no interview is under way.
    pub(crate) fn show_conversation(&self, side: Side) {
        let mut state = self.state();
        // The Project Agent's conversation on show is the one to come
        // back to.
        let shown = news_home(&state);
        let planning = state.planning.clone();
        let beside = shown.or_else(|| {
            planning
                .as_ref()
                .and_then(|planning| planning.beside.clone())
        });
        let (id, beside) = match side {
            Side::Planning => {
                let Some(planning) = planning else {
                    let open = state.current.clone();
                    let subject =
                        Subject::Conversation(open.unwrap_or_else(ConversationId::generate));
                    return self.refuse(subject, NO_INTERVIEW.to_string());
                };
                (planning.interview, beside)
            }
            Side::Project => {
                let id = match beside {
                    Some(id) => id,
                    None => self.latest_project_conversation(&mut state),
                };
                (id.clone(), Some(id))
            }
        };
        if let Some(planning) = state.planning.as_mut() {
            planning.beside = beside;
        }
        state.current = Some(id.clone());
        self.opened(&state, &id);
    }

    /// The latest saved conversation with the Project Agent, read back if
    /// it is not in memory, else a fresh one.
    fn latest_project_conversation(&self, state: &mut State) -> ConversationId {
        let saved = self.store.list_conversations().unwrap_or_default();
        for id in saved.into_iter().rev() {
            if !state.conversations.contains_key(&id) {
                let records = self.store.load_transcript(&id).unwrap_or_default();
                let read = Conversation::reopened(records);
                state.conversations.insert(id.clone(), read);
            }
            if state.conversations[&id].kind == ConversationKind::ProjectAgent {
                return id;
            }
        }
        let id = ConversationId::generate();
        let fresh = self.fresh(&id, ConversationKind::ProjectAgent);
        state.conversations.insert(id.clone(), fresh);
        id
    }

    /// The Project Agent's conversation shown beside the interview
    /// `interview`, taken out of `state` for the interview's end to carry
    /// on in, when there is one and nothing is under way in it: no turn
    /// runs, no call waits for the user or a task, and nothing is queued.
    /// A busy one is left as it is, since the notice, the user's carried
    /// words and the workspace generation would land in the middle of its
    /// turn, or answer a question it was not asked: `None`, and the
    /// interview ends on a fresh conversation. The caller puts the one it
    /// takes back.
    pub(crate) fn take_beside(
        &self,
        state: &mut State,
        interview: &ConversationId,
    ) -> Option<(ConversationId, Conversation)> {
        let planning = state.planning.as_ref()?;
        let beside = planning
            .beside
            .clone()
            .filter(|_| planning.interview == *interview)?;
        let known = conversation(state, &beside);
        let idle =
            known.running.is_none() && known.outstanding.is_empty() && known.queue.is_empty();
        let taken = idle
            .then(|| state.conversations.remove(&beside))
            .flatten()?;
        Some((beside, taken))
    }

    /// Whether the interview `id` is the one the project is being planned
    /// in, shown or not.
    pub(crate) fn plans_in(&self, id: &ConversationId) -> bool {
        let state = self.state();
        state
            .planning
            .as_ref()
            .is_some_and(|planning| planning.interview == *id)
    }
}
