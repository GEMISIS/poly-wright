//! The workflow the user accepted, with each agent as it stands when it is
//! read.
//!
//! The panel designer of a project being set up starts once every agent the
//! proposal named is made or failed ([`CreationRecord::agents_settled`]).
//! The words written when the proposal was accepted say each agent is still
//! being set up, so a designer given them planned buttons for an agent whose
//! setup had failed, which the button check rejects and the gap review
//! reports (issue #215). The record keeps the steps and the agents' order
//! ([`CreationRecord::accepted`]), each agent's brief and outcome
//! ([`CreationRecord::agents`]), and the input is built from them and the
//! project's saved agents each time it is read ([`workflow_now`]).

use polywright_backend::tools::{ProposeProjectArgs, ProposedAgent, WorkflowStep};
use polywright_core::creation::{AcceptedWork, AgentOutcome, CreationRecord};
use std::collections::BTreeMap;

use serde::Deserialize;

use crate::setup_agents::{DECLINED, kept_brief};

/// What the workflow input says of an agent whose setup failed, and of a
/// step it was to do: it does not exist, so no panel starts it.
pub(crate) const SETUP_FAILED: &str = "not available: its setup failed";

/// What it says of an agent whose design the user declined.
pub(crate) const DECLINED_NOTE: &str = "not wanted: its design was declined";

/// What it says of an agent that was made, and that the project no longer
/// has.
pub(crate) const GONE: &str = "not available: it is no longer in the project";

/// What it says of an agent the user left out of the plan as they accepted
/// it, and of a step it was to do: the step is still part of how the work
/// flows, and no agent does it.
pub(crate) const LEFT_OUT: &str = "not wanted: left out of the plan";

/// How an agent the accepted proposal names stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing {
    /// It is saved in the project.
    Made,
    /// It is still being designed, or waits for the user's OK.
    SettingUp,
    /// It is not in the project, for the reason this says in words
    /// ([`SETUP_FAILED`], [`DECLINED_NOTE`], [`LEFT_OUT`] or [`GONE`]).
    Absent(&'static str),
}

impl Standing {
    /// The standing of an agent that came out as `outcome`, `saved` saying
    /// whether the project has it now; one setting up has not started yet
    /// is still being set up.
    fn of(outcome: &AgentOutcome, saved: bool) -> Self {
        match outcome {
            AgentOutcome::Made if saved => Self::Made,
            AgentOutcome::Made => Self::Absent(GONE),
            AgentOutcome::Failed(why) if why == DECLINED => Self::Absent(DECLINED_NOTE),
            AgentOutcome::Failed(_) => Self::Absent(SETUP_FAILED),
            AgentOutcome::Designing | AgentOutcome::AwaitingApproval => Self::SettingUp,
        }
    }
}

/// The work `args` sets out, for the record to keep: its steps, and its
/// agents by id, each one's brief being kept in the record's agents
/// ([`crate::Service::agents_starting`]); and the agents the user took out
/// of it, `left_out`, which its steps still name.
pub(crate) fn accepted_work(args: &ProposeProjectArgs, left_out: &[String]) -> AcceptedWork {
    AcceptedWork {
        steps: args.workflow.iter().map(kept_brief).collect(),
        agents: args.agents.iter().map(|agent| agent.id.clone()).collect(),
        left_out: left_out.to_vec(),
    }
}

/// How the agents the user left out of a plan (`left_out`, by id) stand:
/// not wanted ([`LEFT_OUT`]), unless the project has one all the same (as
/// `saved` says), made since on the user's own request. `None` for any
/// other agent.
pub(crate) fn left_out_standing<'a>(
    left_out: &'a [String],
    saved: &'a dyn Fn(&str) -> bool,
) -> impl Fn(&str) -> Option<Standing> + 'a {
    move |id| {
        let left = left_out.iter().any(|left| left == id);
        left.then(|| match saved(id) {
            true => Standing::Made,
            false => Standing::Absent(LEFT_OUT),
        })
    }
}

/// The workflow `record` keeps, each agent as its outcome and `saved` (by
/// its id, whether the project has it) say now; `None` when the work names
/// no step and no agent. A step by an agent the user left out of the plan
/// says it is not wanted ([`LEFT_OUT`]).
///
/// A record written before 2026-11-11 keeps no accepted work, only the
/// words the proposal was accepted with ([`CreationRecord::workflow`]),
/// which are read as they are. The agents' briefs are in the record from
/// the moment they start ([`crate::Service::start_agents`]); a reader
/// before that gets those words too, which are right then, since every
/// agent is still being set up (none reads the input then: the job
/// deriver, the agent creator and the panel designer all start after).
/// So does one whose work can't be read back, which is logged.
pub(crate) fn workflow_now(
    record: &CreationRecord,
    saved: &dyn Fn(&str) -> bool,
) -> Option<String> {
    let read = record
        .accepted
        .as_ref()
        .and_then(|work| Some((work, read_work(record, work)?)));
    let Some((work, (steps, agents))) = read else {
        return record.workflow.clone();
    };
    let left_out = left_out_standing(&work.left_out, saved);
    let standing: BTreeMap<&str, Standing> = agents
        .iter()
        .map(|(agent, outcome)| (agent.id.as_str(), Standing::of(outcome, saved(&agent.id))))
        .collect();
    let agents: Vec<ProposedAgent> = agents.iter().map(|(agent, _)| agent.clone()).collect();
    // A step by an agent the user left out says so: nothing is set up for
    // it, so it is in no other list.
    let standing = |id: &str| {
        let known = standing.get(id).copied().or_else(|| left_out(id));
        known.unwrap_or(Standing::SettingUp)
    };
    super::work_words(&steps, &agents, &standing)
}

/// The steps an accepted proposal names, and its agents' briefs, each with
/// how it came out, as read back from the record.
type ReadWork<'a> = (Vec<WorkflowStep>, Vec<(ProposedAgent, &'a AgentOutcome)>);

/// The steps `work` names and its agents' briefs with how each came out,
/// read back from `record`; `None` when an agent has not started yet, or a
/// step or a brief can't be read back, which is logged.
fn read_work<'a>(record: &'a CreationRecord, work: &AcceptedWork) -> Option<ReadWork<'a>> {
    let kept: Option<Vec<_>> = work.agents.iter().map(|id| record.agents.get(id)).collect();
    let steps = work.steps.iter().map(WorkflowStep::deserialize);
    let briefs = kept?.into_iter().map(|agent| {
        ProposedAgent::deserialize(&agent.proposal).map(|brief| (brief, &agent.outcome))
    });
    let read = steps
        .collect::<Result<Vec<_>, _>>()
        .and_then(|steps| Ok((steps, briefs.collect::<Result<Vec<_>, _>>()?)));
    read.map_err(|error| tracing::warn!(%error, "the accepted workflow could not be read back"))
        .ok()
}
