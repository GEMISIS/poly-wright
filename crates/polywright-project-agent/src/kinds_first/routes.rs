//! The routes under way, kept in a ledger ([`crate::ledger`]), and the
//! panel requests the Project Agent dispatched, noted as they were made.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use polywright_backend::tools::{DispatchArgs, ProposedKind};
use polywright_core::{ConversationId, QuestionId, TaskId};
use serde::{Deserialize, Serialize};

use super::ROUTES_FILE;
use crate::ledger::Ledger;

/// Where a route stands.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "step")]
pub(crate) enum Step {
    /// The model designer's task designs the missing kinds: its task, once
    /// it started.
    Designing {
        /// Its task, once it started.
        task: Option<TaskId>,
    },
    /// The user is asked to add `kinds`.
    Asked {
        /// The question.
        question: QuestionId,
        /// The kinds it adds, as the model designer handed them back.
        kinds: Vec<ProposedKind>,
    },
    /// The user said to add `kinds`: they are being saved, and the panel
    /// designer started again.
    Accepted {
        /// The kinds.
        kinds: Vec<ProposedKind>,
    },
    /// The panel designer runs again with the kinds added: its task, once
    /// it started.
    Resumed {
        /// Its task, once it started.
        task: Option<TaskId>,
    },
}

impl Step {
    /// The task the step waits on, once it started.
    fn task(&self) -> Option<&TaskId> {
        match self {
            Self::Designing { task } | Self::Resumed { task } => task.as_ref(),
            _ => None,
        }
    }

    /// Whether the step waits on `task`: a task's step whose task is
    /// `task`, or not known yet.
    fn waits_on(&self, task: &TaskId) -> bool {
        match self {
            Self::Designing { task: waited } | Self::Resumed { task: waited } => {
                waited.as_ref().is_none_or(|waited| waited == task)
            }
            _ => false,
        }
    }

    /// Whether a restart found the step cut short: the user's answer was
    /// being carried out, or a step's task was starting.
    pub(crate) fn interrupted(&self) -> bool {
        matches!(self, Self::Accepted { .. }) || (self.task().is_none() && self.waits())
    }

    /// Whether it is a task's step.
    fn waits(&self) -> bool {
        matches!(self, Self::Designing { .. } | Self::Resumed { .. })
    }
}

/// A panel request carried on through the model designer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Route {
    /// The panel task that found the kinds missing.
    pub(crate) first: TaskId,
    /// The conversation the request was made in.
    pub(crate) conversation: ConversationId,
    /// The panel request, as the Project Agent dispatched it.
    pub(crate) args: DispatchArgs,
    /// The user's words when it was dispatched: the request.
    pub(crate) request: String,
    /// What they said before it, which an earlier task took up: context
    /// only, after the request ([`crate::context::Requests`]).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) earlier: String,
    /// The kinds the panel designer found missing.
    pub(crate) missing: Vec<String>,
    /// What was tried so far, a sentence each, for the report.
    pub(crate) tried: Vec<String>,
    /// Where it stands.
    pub(crate) step: Step,
}

/// A panel request the Project Agent dispatched, as it was made.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Dispatched {
    /// The conversation it was made in.
    pub(crate) conversation: ConversationId,
    /// Its dispatch.
    pub(crate) args: DispatchArgs,
    /// The user's words then.
    pub(crate) request: crate::context::Requests,
}

/// What the ledger keeps.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Kept {
    /// The routes under way, by the panel task that started each.
    #[serde(default)]
    routes: BTreeMap<String, Route>,
    /// By conversation, how many messages the user had sent there when a
    /// route last ended in it: a new route starts there only once they
    /// have sent another.
    #[serde(default)]
    ended: BTreeMap<String, usize>,
}

/// The routes under way: kept in [`ROUTES_FILE`] so they outlive a
/// restart.
#[derive(Debug)]
pub(crate) struct Routes {
    /// The ledger.
    ledger: Ledger<Kept>,
    /// The panel requests dispatched in this session, by task, until each
    /// ends.
    dispatched: Mutex<BTreeMap<String, Dispatched>>,
}

impl Routes {
    /// The routes of the project at `root`.
    pub(crate) fn new(root: &Path) -> Self {
        Self {
            ledger: Ledger::new(root, ROUTES_FILE, "the panel requests waiting on kinds"),
            dispatched: Mutex::default(),
        }
    }

    /// Note the panel request `dispatched` that started `task`.
    pub(crate) fn dispatched(&self, task: &TaskId, dispatched: Dispatched) {
        let mut noted = self
            .dispatched
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        noted.insert(task.0.clone(), dispatched);
    }

    /// The panel request that started `task`, taken out: its task ended.
    pub(crate) fn take_dispatched(&self, task: &TaskId) -> Option<Dispatched> {
        let mut noted = self
            .dispatched
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        noted.remove(&task.0)
    }

    /// The conversation the panel task `task` was dispatched from on the
    /// user's request, while it is noted.
    pub(crate) fn dispatched_home(&self, task: &TaskId) -> Option<ConversationId> {
        let noted = self
            .dispatched
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        noted
            .get(&task.0)
            .map(|dispatched| dispatched.conversation.clone())
    }

    /// Keep `route`, over the one it replaces.
    pub(crate) fn put(&self, route: Route) {
        let mut kept = self.ledger.lock();
        kept.routes.insert(route.first.0.clone(), route);
        self.ledger.save(&kept);
    }

    /// Say that the step of the route started by `first` runs as `task`,
    /// when it is still the step that was starting.
    pub(crate) fn started(&self, first: &TaskId, task: &TaskId) {
        let mut kept = self.ledger.lock();
        let Some(route) = kept.routes.get_mut(&first.0) else {
            return;
        };
        if let Step::Designing { task: known @ None } | Step::Resumed { task: known @ None } =
            &mut route.step
        {
            *known = Some(task.clone());
            self.ledger.save(&kept);
        }
    }

    /// Forget `route`: it ended, when the user had sent `said` messages in
    /// its conversation.
    pub(crate) fn end(&self, route: &Route, said: usize) {
        let mut kept = self.ledger.lock();
        kept.routes.remove(&route.first.0);
        kept.ended.insert(route.conversation.0.clone(), said);
        self.ledger.save(&kept);
    }

    /// Whether a route may start in `conversation`, where the user has sent
    /// `said` messages: not until they sent one since a route last ended
    /// there.
    pub(crate) fn may_start(&self, conversation: &ConversationId, said: usize) -> bool {
        let kept = self.ledger.lock();
        kept.ended
            .get(&conversation.0)
            .is_none_or(|ended| said > *ended)
    }

    /// The route whose step waits on `task`: the one `first` started, when
    /// the task says so, else the one whose step runs as it.
    pub(crate) fn waiting_on(&self, first: Option<&TaskId>, task: &TaskId) -> Option<Route> {
        let kept = self.ledger.lock();
        let found = match first {
            Some(first) => kept
                .routes
                .get(&first.0)
                .filter(|route| route.step.waits_on(task)),
            None => kept
                .routes
                .values()
                .find(|route| route.step.task() == Some(task)),
        };
        found.cloned()
    }

    /// Whether `question` asks to add a route's kinds.
    pub(crate) fn asks(&self, question: &QuestionId) -> bool {
        let kept = self.ledger.lock();
        kept.routes
            .values()
            .any(|route| asked_by(route, question).is_some())
    }

    /// The route `question` asks about, answered: it is kept as accepted
    /// until its kinds are saved and the panel designer started again, or
    /// it ends. Answered once.
    pub(crate) fn answered(&self, question: &QuestionId) -> Option<(Route, Vec<ProposedKind>)> {
        let mut kept = self.ledger.lock();
        let (route, kinds) = kept.routes.values_mut().find_map(|route| {
            let kinds = asked_by(route, question)?.to_vec();
            Some((route, kinds))
        })?;
        route.step = Step::Accepted {
            kinds: kinds.clone(),
        };
        let route = route.clone();
        self.ledger.save(&kept);
        Some((route, kinds))
    }

    /// The routes a restart found cut short ([`Step::interrupted`]).
    pub(crate) fn interrupted(&self) -> Vec<Route> {
        let kept = self.ledger.lock();
        let cut = kept
            .routes
            .values()
            .filter(|route| route.step.interrupted());
        cut.cloned().collect()
    }
}

/// The kinds `route` asks the user to add, when `question` asks it.
fn asked_by<'a>(route: &'a Route, question: &QuestionId) -> Option<&'a [ProposedKind]> {
    match &route.step {
        Step::Asked {
            question: asked,
            kinds,
        } if asked == question => Some(kinds),
        _ => None,
    }
}
