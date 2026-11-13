//! A setup read back after a restart starts no step on its own.
//!
//! Reopening a project whose setup had not finished follows the runs it
//! already had, and takes the ends of those that finished while PolyWright
//! was away ([`crate::resume`]): their results, their landed files, each
//! step's state. Opening a project is no gesture, though, so a step that
//! had not started is not started by it: the job deriver, the panel
//! designer (its first run, and the round the gap review sends back) and
//! the live view client's coder are each a run the user pays for.
//!
//! So a setup read back unfinished is *armed* ([`Pause::Armed`]), and
//! each start asks first, where it would happen, whether it is withheld:
//!
//! | Start | Withheld in |
//! |---|---|
//! | the job deriver | [`Service::advance_setup`] |
//! | the panel designer | [`Service::start_designer`] |
//! | the gap review's round | [`Service::review_gaps`] |
//! | the live view client's coder | the scaffolder's end ([`Service::hold_live_view`]) |
//!
//! The first start withheld says setting up is paused
//! ([`Event::CreationPaused`], once), and it stays paused until the user
//! continues it ([`Command::ContinueSetup`]: Continue setting up, on the
//! setup card or in the workspace, or `/continue` in `polywright chat`).
//! From there it carries
//! on step to step as it always did. Nothing is worked out ahead from the
//! record: what leads up to a start still runs (an ended task's result is
//! taken, the scaffold lands, the interview ends, a review with nothing to
//! send back is said), and a setup that comes to no start, only following
//! the runs it had, is never paused and ends by itself.
//!
//! Once it is said, setting up cannot end before the user continues: every
//! way forward goes through a start that is withheld. A held live view is
//! one of them, so it keeps setting up from being said to be over
//! ([`Service::finish_creation`]): finished, the record would not be
//! carried on, and its coder would never start.
//!
//! The pause is not saved. A second close while paused reads back armed,
//! and pauses again at the same step. A setup that begins in this session
//! is not read back, and nothing of it is withheld
//! ([`Service::begin_record`]).
//!
//! The pause carries why ([`SetupPause`]). Besides a setup read back
//! ([`SetupPause::ReadBack`]), one pauses in the session it began: one
//! whose starting setup didn't make it into the project, before its jobs
//! ([`SetupPause::StartingSetup`], [`crate::scaffold_wait`]). Only the
//! user can say how its commands are worked out (from the project as it
//! is, or after landing a kept copy), so it pauses where they can see
//! it, and continuing works the jobs out from the project as it is. The
//! same setup read back pauses as read back, which is true then too.
//!
//! An agent the user tries again while paused, or a design they OK, is
//! their own gesture and runs; what would start after it waits. A start
//! withheld is not lost by it: the panels of a setup through its jobs,
//! continued while such an agent is still being made, start at its end
//! ([`Service::panels_from_jobs`]).
//!
//! [`Event::CreationPaused`]: polywright_core::worker::Event::CreationPaused
//! [`Command::ContinueSetup`]: polywright_core::worker::Command::ContinueSetup

use std::sync::{Arc, PoisonError};

use polywright_core::Event;
use polywright_core::creation::CreationRecord;
use polywright_core::worker::{CreationStep, SetupPause, StepState};

use crate::service::Service;
use crate::setup_flow::AWAITING_AGENTS;

/// Whether setting up withholds the steps that have not started.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Pause {
    /// It does not: setting up began in this session, the user continued
    /// it, or it is over.
    #[default]
    Off,
    /// It was read back unfinished as the project opened: a step that
    /// would start is withheld. None has been yet.
    Armed,
    /// A step was withheld, and the user was told setting up is paused.
    Said,
    /// The user just continued it, and what comes next is starting:
    /// nothing is withheld, and a setup whose starting setup isn't in the
    /// project works its jobs out from the project as it is, whichever
    /// thread comes to them first: [`Service::pause_here`] does not pause
    /// it again.
    Continuing,
}

impl Service {
    /// Setting up was read back unfinished: from here, a step of it that
    /// had not started is withheld until the user continues.
    pub(crate) fn arm_pause(&self) {
        *self.pause.lock().unwrap_or_else(PoisonError::into_inner) = Pause::Armed;
    }

    /// Nothing of setting up is withheld any more: it is over, or one
    /// begins that was not read back.
    pub(crate) fn unpause(&self) {
        *self.pause.lock().unwrap_or_else(PoisonError::into_inner) = Pause::Off;
    }

    /// Whether a step of setting up that is about to start is withheld:
    /// setting up was read back, and the user has not continued it. The
    /// first one withheld says setting up is paused.
    pub(crate) fn withhold(&self) -> bool {
        self.withhold_noting(&|| {})
    }

    /// Whether the panel designer, which waits to start, is withheld
    /// ([`Service::withhold`]). Its step said it waited for the agents
    /// until now: they are over, so it no longer says so.
    pub(crate) fn withhold_designer(&self) -> bool {
        // Said only of a step that waits ([`Service::await_agents`]).
        let awaited = |record: &CreationRecord| {
            let panels = record.step(CreationStep::Panels);
            panels.and_then(|known| known.detail.as_deref()) == Some(AWAITING_AGENTS)
        };
        self.withhold_noting(&|| {
            if self.with_record(awaited) == Some(true) {
                self.progress(CreationStep::Panels, StepState::Pending, None);
            }
        })
    }

    /// Hold the live view client's coder, whose turn came (the scaffold
    /// landed) while it is withheld ([`Service::withhold`]): its step
    /// waits, which the record keeps ([`CreationRecord::live_view_held`]),
    /// and continuing starts it. Whether it is held.
    pub(crate) fn hold_live_view(&self) -> bool {
        let wanted = self.with_record(|record| record.live_view.is_some());
        let waits = || self.progress(CreationStep::LiveView, StepState::Pending, None);
        wanted == Some(true) && self.withhold_noting(&waits)
    }

    /// Pause setting up where it is, read back or not: its starting setup
    /// isn't in the project, and only the user can say how its commands
    /// are worked out ([`crate::scaffold_wait`]), so the setup card offers
    /// Continue setting up. Said once: why, as read back when it was,
    /// else for its starting setup.
    ///
    /// Answers whether setting up is paused there, decided under the
    /// pause's one lock: while it reads [`Pause::Continuing`] (the user
    /// just continued) nothing changes, nothing is said, and it is not.
    pub(crate) fn pause_here(&self) -> bool {
        let mut pause = self.pause.lock().unwrap_or_else(PoisonError::into_inner);
        let why = match *pause {
            Pause::Continuing => return false,
            Pause::Said => return true,
            Pause::Armed => SetupPause::ReadBack,
            Pause::Off => SetupPause::StartingSetup,
        };
        *pause = Pause::Said;
        let project = &self.project.name;
        tracing::info!(%project, ?why, "setting up is paused before the project's commands");
        self.emit(Event::CreationPaused(why));
        true
    }

    /// Whether a step is withheld. When it is, `note` records what of it
    /// waits, and the first time it is said that setting up is paused. The
    /// pause's lock is kept throughout, so a continue at the same moment
    /// either comes first, and nothing is withheld, or sees what was noted
    /// and starts it.
    fn withhold_noting(&self, note: &dyn Fn()) -> bool {
        let mut pause = self.pause.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(*pause, Pause::Off | Pause::Continuing) {
            return false;
        }
        note();
        if std::mem::replace(&mut *pause, Pause::Said) == Pause::Armed {
            let project = &self.project.name;
            tracing::info!(%project, "setting up is paused at a step that had not started");
            self.emit(Event::CreationPaused(SetupPause::ReadBack));
        }
        true
    }

    /// ContinueSetup: the user carries a paused setup on. What was
    /// withheld starts now, as it would have: the panel designer when it
    /// waits, the live view client's coder when it is held, then whatever
    /// the record says comes next. Nothing when it is not paused, or it
    /// was continued already. Paused for a starting setup that isn't in
    /// the project ([`crate::scaffold_wait`]), the jobs are worked out from
    /// the project as it is: the user asked. While the scaffolder still
    /// runs (the interview has not ended) nothing can start yet: its end
    /// carries setting up on, with nothing withheld.
    ///
    /// Until what comes next has started the pause reads
    /// [`Pause::Continuing`], not off: an advance on another thread in
    /// between (an agent's design ending, say) then works the jobs out
    /// itself, where it would otherwise pause again before them.
    pub(crate) fn continue_setup(self: &Arc<Self>) {
        let record = {
            let mut pause = self.pause.lock().unwrap_or_else(PoisonError::into_inner);
            let withheld = *pause != Pause::Off;
            if withheld {
                *pause = Pause::Continuing;
            }
            // Read under the pause's lock ([`Service::withhold_noting`]).
            withheld.then(|| self.creation_record())
        };
        if record.is_some() {
            self.continue_from(record.flatten());
            let mut pause = self.pause.lock().unwrap_or_else(PoisonError::into_inner);
            if *pause == Pause::Continuing {
                *pause = Pause::Off;
            }
        }
    }

    /// Start what a continued setup, `record`, withheld, then what comes
    /// next.
    fn continue_from(self: &Arc<Self>, record: Option<CreationRecord>) {
        let found = record.and_then(|record| Some((record.agent.clone()?, record)));
        let Some((agent, record)) = found else {
            return;
        };
        let project = &self.project.name;
        tracing::info!(%project, "setting up continues");
        self.start_designer(&agent);
        if record.live_view_held() {
            self.start_live_view(&agent);
        }
        if record.jobs_first {
            return self.advance_setup();
        }
        // Its panels over, only a held live view kept it from ending.
        let panels_over = |record: &CreationRecord| record.settled(CreationStep::Panels);
        if self.with_record(panels_over) == Some(true) {
            self.finish_creation(agent);
        }
    }
}
