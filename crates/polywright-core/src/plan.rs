//! The parts of a project's plan the user can leave out before it is set
//! up, and which of a project's two conversations the chat shows while it
//! is planned.
//!
//! The Project Creator ends its interview on a plan: one question, a
//! one-way door. What the plan would make beyond the project's own
//! configuration comes with it as [`PlanParts`]: each agent it would have
//! designed, its starting files, its live view. The user can untick any of
//! them, and accepting says which were [`LeftOut`]; the rest is set up as
//! proposed. The kinds of things the project keeps are not a part: every
//! other part is made from them.
//!
//! Planning runs in a conversation of its own, beside the Project Agent's,
//! so the user can still talk to the Project Agent while a question of the
//! interview waits. [`Side`] names the two.

use serde::{Deserialize, Serialize};

use crate::QuestionId;

/// One agent a plan would have designed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanAgent {
    /// Its id in the plan.
    pub id: String,
    /// Its name.
    pub name: String,
    /// What it does, in a sentence.
    pub purpose: String,
}

/// What a plan would make beyond the project's configuration and kinds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanParts {
    /// The question the plan is asked as.
    pub question: QuestionId,
    /// The agents it would have designed.
    pub agents: Vec<PlanAgent>,
    /// Whether it would create starting files (the scaffold).
    pub starting_files: bool,
    /// Whether it would add a live view of the running project.
    pub live_view: bool,
}

/// The parts of a plan the user unticked.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftOut {
    /// The agents not to design, by id.
    pub agents: Vec<String>,
    /// Whether to create no starting files.
    pub starting_files: bool,
    /// Whether to add no live view.
    pub live_view: bool,
}

impl LeftOut {
    /// Whether nothing was left out: the plan as proposed.
    pub fn is_nothing(&self) -> bool {
        self.agents.is_empty() && !self.starting_files && !self.live_view
    }
}

/// Which of a project's two conversations the chat shows while the
/// project is planned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    /// The Project Agent's.
    Project,
    /// The Project Creator's interview.
    Planning,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_left_whole_leaves_nothing_out() {
        assert!(LeftOut::default().is_nothing());
        for left in [
            LeftOut {
                agents: vec!["artist".to_string()],
                ..LeftOut::default()
            },
            LeftOut {
                starting_files: true,
                ..LeftOut::default()
            },
            LeftOut {
                live_view: true,
                ..LeftOut::default()
            },
        ] {
            assert!(!left.is_nothing(), "{left:?}");
        }
    }
}
