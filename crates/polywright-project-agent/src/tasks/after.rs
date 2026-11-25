//! What a caller's [`After`] says of its task: whether a call waits for
//! it, and whether PolyWright checks its answer before anything is told.

use std::sync::Arc;

use polywright_core::task::TaskRecord;

use super::{After, Caller};
use crate::panel_build::{Asker, PanelBuild};
use crate::service::Service;

impl Caller {
    /// Whether the call waits for the task's result: the scaffolder's, the
    /// agent creator's until its design is saved or proposed (never for
    /// the user's answer to a proposal, which comes later as a message),
    /// and the panel builder's when the Project Agent asked for the panel.
    /// The Project Agent's dispatch was told the task started, and the
    /// conversation went on without it, and the proposal's call that sets a
    /// new project's agents up was answered when setting up began. A panel
    /// a person asked for has no call at all.
    pub(crate) fn waits(&self) -> bool {
        match &self.after {
            After::Report | After::Starting(_) | After::Setup(_) => false,
            After::PanelBuild(build) => build.asker == Asker::Call,
            After::Scaffold(_) | After::Design => true,
        }
    }
}

impl After {
    /// The answer PolyWright checks itself, and may send back, before the
    /// task's caller hears anything: the agent maker's hookup or the panel
    /// builder's arrangement. `None` for a task whose result is its own
    /// report.
    pub(crate) fn checked(&self) -> Option<Checked<'_>> {
        match self {
            Self::PanelBuild(build) => Some(Checked::Panel(build)),
            Self::Design | Self::Starting(_) => Some(Checked::Hookup),
            Self::Report | Self::Scaffold(_) | Self::Setup(_) => None,
        }
    }
}

/// An answer PolyWright checks before its caller hears of it.
pub(crate) enum Checked<'a> {
    /// The agent maker's hookup ([`crate::agent_design`]).
    Hookup,
    /// The panel builder's arrangement, for this ask.
    Panel(&'a PanelBuild),
}

impl Service {
    /// The task `record` whose answer PolyWright checks ended: check it,
    /// and keep it, send it back or say what was wrong. `stopped` says
    /// PolyWright stopped its run.
    pub(crate) fn answer_checked(
        self: &Arc<Self>,
        caller: &Caller,
        checked: Checked<'_>,
        (record, stopped): (&TaskRecord, bool),
    ) {
        match checked {
            Checked::Panel(build) => self.panel_built(caller, build, (record, stopped)),
            Checked::Hookup => self.hookup_made(caller, (record, stopped)),
        }
    }
}
