//! What a caller's [`After`] says of its task: whether a call waits for
//! it, and whether PolyWright checks its answer before anything is told.

use std::sync::Arc;

use polywright_backend::tools::CreateSpecialistArgs;
use polywright_core::task::{TaskRecord, TaskResult};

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
            After::Scaffold(_) | After::Design(_) => true,
        }
    }
}

impl After {
    /// For the agent creator's task, what it was asked to design, and the
    /// id the design must have when one was proposed for it.
    pub(crate) fn design_request(&self) -> Option<(CreateSpecialistArgs, Option<&str>)> {
        match self {
            Self::Design(args) => Some(((**args).clone(), None)),
            Self::Starting(agent) => Some((agent.create_args(), Some(agent.id.as_str()))),
            Self::Report | Self::Scaffold(_) | Self::Setup(_) | Self::PanelBuild(_) => None,
        }
    }

    /// The answer PolyWright checks itself, and may send back, before the
    /// task's caller hears anything: the agent creator's design or the
    /// panel builder's arrangement. `None` for a task whose result is
    /// its own report.
    pub(crate) fn checked(&self) -> Option<Checked<'_>> {
        match self {
            Self::PanelBuild(build) => Some(Checked::Panel(build)),
            other => other
                .design_request()
                .map(|(args, id)| Checked::Design(Box::new(args), id)),
        }
    }
}

/// An answer PolyWright checks before its caller hears of it.
pub(crate) enum Checked<'a> {
    /// The agent creator's design: what was asked, and the id it must
    /// have when one was proposed for it.
    Design(Box<CreateSpecialistArgs>, Option<&'a str>),
    /// The panel builder's arrangement, for this ask.
    Panel(&'a PanelBuild),
}

impl Service {
    /// The task `record` whose answer PolyWright checks ended with
    /// `result`: check it, and keep it, send it back or say what was
    /// wrong.
    pub(crate) fn answer_checked(
        self: &Arc<Self>,
        caller: &Caller,
        checked: Checked<'_>,
        (record, stopped): (&TaskRecord, bool),
        result: &TaskResult,
    ) {
        match checked {
            Checked::Panel(build) => self.panel_built(caller, build, (record, stopped)),
            // The agent maker's hookup, for an agent one block serves.
            Checked::Design(..) if record.specialist == self.catalog.agent_maker.id => {
                self.hookup_made(caller, (record, stopped));
            }
            Checked::Design(args, id) => {
                self.designed(caller, (&args, id), (record, stopped), result);
            }
        }
    }
}
