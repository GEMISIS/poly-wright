//! The workflow the user accepted, as the record keeps it
//! ([`CreationRecord::accepted`]), and how an agent left out of it stands.

use polywright_backend::tools::ProposeProjectArgs;
use polywright_core::creation::AcceptedWork;

use crate::setup_agents::kept_brief;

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
    /// ([`LEFT_OUT`]).
    Absent(&'static str),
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
