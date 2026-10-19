//! How much the window shows at once, which first-run setup asks about with
//! a picture of a desk and a question about watching agents work.
//!
//! Each visible effect is a pure function of the two answers, so the whole
//! table is tested without drawing anything:
//!
//! | effect | Focused | Balanced | Everything |
//! |---|---|---|---|
//! | the Project Agent drawer opens on a project's first visit | no | yes | yes |
//! | badge counts beyond what needs the user (Decisions) | no | yes | yes |
//! | the actions/min sparkline in the status bar | no | unless "Just the results" | unless "Just the results" |
//! | who is working, spelled out beside the agent pill | with "Everything, including reasoning" | with "Everything, including reasoning" | yes |
//! | a running turn's reasoning starts open | with "Everything, including reasoning" | with "Everything, including reasoning" | with "Everything, including reasoning" |
//!
//! Balanced with "Progress as it happens" is the window as it was before
//! the question was asked, and the default.

use serde::{Deserialize, Serialize};

/// How much the window shows at once: the desk the user picked.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) enum DetailLevel {
    /// A clean desk: only what the user is working on.
    Focused,
    /// One big screen: the essentials, nicely arranged.
    #[default]
    Balanced,
    /// A command center: every signal at once.
    Everything,
}

/// What the user wants to see while agents work.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) enum AgentView {
    /// Just the results, once work finishes.
    Results,
    /// Progress as it happens.
    #[default]
    Progress,
    /// Everything, including the agent's reasoning.
    Everything,
}

/// Both answers, and what they mean for each part of the window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Detail {
    /// How much the window shows at once.
    pub(crate) level: DetailLevel,
    /// What to see while agents work.
    pub(crate) agents: AgentView,
}

impl Detail {
    /// Whether the Project Agent drawer starts open the first time a
    /// project is opened. After that the window remembers.
    pub(crate) fn drawer_open_by_default(self) -> bool {
        self.level != DetailLevel::Focused
    }

    /// Whether the nav shows counts that do not need the user, such as how
    /// many decisions are recorded. Changes waiting for review always show.
    pub(crate) fn every_badge(self) -> bool {
        self.level != DetailLevel::Focused
    }

    /// Whether the status bar shows the pace of agent actions, as a
    /// sparkline and "N actions/min".
    pub(crate) fn activity_pace(self) -> bool {
        self.level != DetailLevel::Focused && self.agents != AgentView::Results
    }

    /// Whether the toolbar spells out who is working beside the agent
    /// pill, rather than only in its tooltip.
    pub(crate) fn inline_breakdown(self) -> bool {
        self.level == DetailLevel::Everything || self.agents == AgentView::Everything
    }

    /// Whether a running turn's reasoning starts open.
    pub(crate) fn reasoning_open(self) -> bool {
        self.agents == AgentView::Everything
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detail(level: DetailLevel, agents: AgentView) -> Detail {
        Detail { level, agents }
    }

    #[test]
    fn the_default_is_the_window_as_it_was() {
        let default = Detail::default();
        assert_eq!(default, detail(DetailLevel::Balanced, AgentView::Progress));
        assert!(default.drawer_open_by_default());
        assert!(default.every_badge());
        assert!(default.activity_pace());
        assert!(!default.inline_breakdown());
        assert!(!default.reasoning_open());
    }

    #[test]
    fn focused_keeps_the_window_quiet() {
        let focused = detail(DetailLevel::Focused, AgentView::Progress);
        assert!(!focused.drawer_open_by_default());
        assert!(!focused.every_badge());
        assert!(!focused.activity_pace());
        assert!(!focused.inline_breakdown());
        assert!(!focused.reasoning_open());
    }

    #[test]
    fn everything_shows_every_signal() {
        let everything = detail(DetailLevel::Everything, AgentView::Progress);
        assert!(everything.drawer_open_by_default());
        assert!(everything.every_badge());
        assert!(everything.activity_pace());
        assert!(everything.inline_breakdown());
        assert!(!everything.reasoning_open());
    }

    #[test]
    fn watching_agents_decides_the_pace_and_the_reasoning() {
        let results = detail(DetailLevel::Everything, AgentView::Results);
        assert!(!results.activity_pace());
        let reasoning = detail(DetailLevel::Focused, AgentView::Everything);
        assert!(reasoning.reasoning_open());
        assert!(reasoning.inline_breakdown());
        assert!(!reasoning.activity_pace());
    }
}
