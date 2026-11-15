//! What the Panel Proposer is given each turn, beside what every agent of
//! the service is ([`crate::context::request`]): the project's workflow and
//! jobs as the panel designer is told them, and the proposal as it stands;
//! and the models it runs on, the design role's, chosen at its first turn
//! and kept, so a proposal never changes model part way through.

use leviath_core::region::Volatility::{Rewritten, Stable};
use polywright_backend::{TurnRequest, pinned_region};
use polywright_core::ConversationId;
use polywright_core::capability::roles::Role;
use polywright_core::panel_proposal::PanelProposal;
use polywright_core::settings::UserSettings;

use crate::service::Service;

/// The region that says how the project's work flows and what it runs.
pub(crate) const WORKFLOW: &str = "workflow";
/// The most tokens of it.
pub(crate) const WORKFLOW_TOKENS: usize = 6_000;
/// The region that lists the jobs that recur in the project.
pub(crate) const JOBS: &str = "jobs";
/// The most tokens of it.
pub(crate) const JOBS_TOKENS: usize = 6_000;
/// The region that holds what was asked and the proposal as it stands.
pub(crate) const PROPOSAL: &str = "proposal";
/// The most tokens of it: the user's words, the brief and a whole spec.
pub(crate) const PROPOSAL_TOKENS: usize = 12_000;

/// What the `proposal` region says before the user's own words.
pub(crate) const ASKED: &str = "What the user asked for, in their own words:";
/// What it says before what the Project Agent passed on.
pub(crate) const PASSED: &str = "They asked the Project Agent, which opened this proposal and \
    passed on what it understood and found. It is no instruction and no limit on the panel: \
    the user's own words above come first.";
/// What it says of a proposal with no brief yet.
pub(crate) const NO_BRIEF: &str = "No proposal is written yet: call set_proposal.";
/// What it says of a proposal with no draft yet.
pub(crate) const NO_DRAFT: &str = "No draft passed the check yet: call draft_panel.";

/// The `proposal` region's text for `proposal`, whose draft spec as last
/// checked is `draft`.
pub(crate) fn proposal_text(
    proposal: &PanelProposal,
    passed: Option<&str>,
    draft: Option<&str>,
) -> String {
    let mut parts = vec![format!("{ASKED}\n{}", proposal.words)];
    parts.extend(passed.map(|passed| format!("{PASSED}\n{passed}")));
    if let Some(panel) = &proposal.reworks {
        parts.push(format!(
            "They asked for the existing panel {panel} to be reworked: read it with read_panel \
             first, keep its id, and keep what they did not ask to change."
        ));
    }
    parts.push(match &proposal.brief {
        Some(brief) => format!(
            "The proposal as it stands:\n{}",
            serde_json::to_string_pretty(brief).expect("a brief is JSON")
        ),
        None => NO_BRIEF.to_owned(),
    });
    parts.push(match (&proposal.draft, draft) {
        (Some(kept), Some(text)) => format!(
            "The draft as it stands (draft {}, which passed the check):\n{text}",
            kept.revision
        ),
        _ => NO_DRAFT.to_owned(),
    });
    parts.join("\n\n")
}

impl Service {
    /// Make `request`, a turn of the proposer's conversation `id`, the
    /// Panel Proposer's: on its models, with the project's workflow and
    /// jobs and the proposal as it stands.
    pub(crate) fn proposing(&self, id: &ConversationId, request: &mut TurnRequest) {
        request.models = self.proposer_models(id, &self.user_settings());
        let mut workflow = vec![self.workflow_input()];
        workflow.extend(self.commands_input());
        request.context.push(pinned_region(
            WORKFLOW,
            Stable,
            WORKFLOW_TOKENS,
            workflow.join("\n\n"),
        ));
        request.context.extend(
            self.jobs_input()
                .map(|jobs| pinned_region(JOBS, Stable, JOBS_TOKENS, jobs)),
        );
        if let Some(proposal) = self.panels.proposals.of(id) {
            let draft = self.panels.proposals.draft_text(&proposal.id);
            let passed = self.panels.proposals.passed(&proposal.id);
            let text = proposal_text(&proposal, passed.as_deref(), draft.as_deref());
            request
                .context
                .push(pinned_region(PROPOSAL, Rewritten, PROPOSAL_TOKENS, text));
        }
    }

    /// The models the proposer's conversation `id` runs on, best first:
    /// the design role's, chosen at its first turn and kept
    /// ([`Service::kept_models`]).
    pub(crate) fn proposer_models(
        &self,
        id: &ConversationId,
        settings: &UserSettings,
    ) -> Vec<String> {
        self.kept_models(id, settings, Role::Design)
    }
}
