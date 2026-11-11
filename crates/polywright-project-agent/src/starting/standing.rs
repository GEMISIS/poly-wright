//! The workflow the user accepted, with each agent as it stands when it is
//! read.
//!
//! The panel designer of a project being set up starts once every agent the
//! proposal named is made or failed ([`CreationRecord::agents_settled`]).
//! The words written when the proposal was accepted say each agent is still
//! being set up, so a designer given them planned buttons for an agent whose
//! setup had failed, which the button check rejects and the gap review
//! reports (issue #215). The record keeps what was accepted
//! ([`CreationRecord::accepted`]), and the input is built from it and the
//! agents' outcomes each time it is read ([`workflow_now`]).

use polywright_backend::tools::{ProposeProjectArgs, ProposedAgent, WorkflowStep};
use polywright_core::creation::{AgentOutcome, CreationRecord};
use serde::{Deserialize, Serialize};

/// What the workflow input says of an agent whose setup failed, and of a
/// step it was to do: it will not exist, so no panel starts it.
pub(crate) const NOT_AVAILABLE: &str = "not available: its setup failed";

/// The work an accepted proposal set out, as the record keeps it.
#[derive(Serialize, Deserialize)]
struct AcceptedWork {
    /// Its workflow steps.
    workflow: Vec<WorkflowStep>,
    /// The agents it sets up.
    agents: Vec<ProposedAgent>,
}

/// How an agent the accepted proposal names stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing {
    /// It is saved in the project.
    Made,
    /// Its setup failed: it will not exist unless the user tries again.
    Failed,
    /// It is still being designed, or waits for the user's OK.
    SettingUp,
}

impl Standing {
    /// The standing of an agent that came out as `outcome`; one setting up
    /// has not started yet is still being set up.
    fn of(outcome: Option<&AgentOutcome>) -> Self {
        match outcome {
            Some(AgentOutcome::Made) => Self::Made,
            Some(AgentOutcome::Failed(_)) => Self::Failed,
            _ => Self::SettingUp,
        }
    }
}

/// The work `args` sets out, for the record to keep.
pub(crate) fn accepted_work(args: &ProposeProjectArgs) -> Option<serde_json::Value> {
    let work = AcceptedWork {
        workflow: args.workflow.clone(),
        agents: args.agents.clone(),
    };
    serde_json::to_value(work).ok()
}

/// The workflow `record` keeps, each agent as its outcome says now; `None`
/// when it keeps no accepted work (a record written before 2026-11-11), or
/// what it keeps can't be read back, so the words it was accepted with are
/// used instead, or when the work names no step and no agent.
pub(crate) fn workflow_now(record: &CreationRecord) -> Option<String> {
    let kept = record.accepted.clone()?;
    let work = serde_json::from_value::<AcceptedWork>(kept).ok()?;
    let standing = |id: &str| Standing::of(record.agents.get(id).map(|agent| &agent.outcome));
    super::work_words(&work.workflow, &work.agents, &standing)
}
