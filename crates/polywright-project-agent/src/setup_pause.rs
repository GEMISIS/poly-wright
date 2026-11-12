//! A setup read back after a restart starts no step on its own.
//!
//! Reopening a project whose setup had not finished follows the runs it
//! already had, and takes the ends of those that finished while PolyWright
//! was away ([`crate::resume`]): their results, their landed files, each
//! step's state. Opening a project is no gesture, though, so a step that
//! had not started is not started by it: the job deriver, the panel
//! designer (its first run, and the round the gap review sends back) and
//! the live view client's coder are each a run the user pays for. Setting
//! up is paused instead ([`Event::CreationResumed`] with `paused`) until
//! the user continues it ([`Command::ContinueSetup`]: the setup card's
//! Continue setting up, or `/continue` in `polywright chat`). From there
//! it carries on step to step as it always did.
//!
//! Paused, each start is withheld where it would happen, so what leads up
//! to it still runs: an ended task's result is taken, the scaffold lands,
//! the interview ends, a review with nothing to send back is said.
//!
//! | Start | Withheld in |
//! |---|---|
//! | the job deriver | [`Service::advance_setup`] |
//! | the panel designer | [`Service::start_designer`] |
//! | the gap review's round | [`Service::review_gaps`] |
//! | the live view client's coder | the scaffolder's end ([`Service::hold_live_view`]) |
//!
//! The pause is not saved: it is worked out from the record as it is read
//! back ([`starts_left`]), so a second close while paused reads back
//! paused again. A held live view keeps setting up from being said to be
//! over ([`Service::finish_creation`]) for the same reason: finished, the
//! record would not be carried on, and its coder would never start.
//!
//! A setup with nothing left to start, only runs it already had, is not
//! paused. An agent the user tries again while paused, or a design they
//! OK, is their own gesture and runs; what would start after it waits.
//!
//! [`Event::CreationResumed`]: polywright_core::worker::Event::CreationResumed
//! [`Command::ContinueSetup`]: polywright_core::worker::Command::ContinueSetup

use std::sync::{Arc, PoisonError};

use polywright_core::creation::{CreationRecord, JOBS_TASK, PANELS_TASK};
use polywright_core::worker::{CreationStep, StepState};

use crate::service::Service;

/// Whether the setup `record` tells of may still start a step: one of its
/// runs has not started. It errs toward yes (a gap review may find nothing
/// to send back, a scaffold may not land), and nothing is ever withheld
/// from a setup that was not read back paused.
pub(crate) fn starts_left(record: &CreationRecord) -> bool {
    if record.finished {
        return false;
    }
    let pending = |step: CreationStep| !record.settled(step);
    let unstarted = |step: CreationStep, part: &str| pending(step) && record.task(part).is_none();
    // Its coder starts once the scaffold lands.
    let scaffolding = pending(CreationStep::Scaffold) || record.live_view_held();
    let live_view = record.live_view.is_some() && scaffolding;
    let planned = record.jobs_first || record.panels_request.is_some();
    let panels = planned && unstarted(CreationStep::Panels, PANELS_TASK);
    let jobs = record.jobs_first && unstarted(CreationStep::Jobs, JOBS_TASK);
    // The review sends the jobs no panel covers back to the designer, once.
    let review = record.jobs_first && pending(CreationStep::GapReview) && record.gap_rounds == 0;
    [live_view, panels, jobs, review].contains(&true)
}

impl Service {
    /// Pause setting up, read back as `record`, when it has a step left to
    /// start. Whether it is paused.
    pub(crate) fn pause_setup(&self, record: &CreationRecord) -> bool {
        let paused = starts_left(record);
        *self.pause.lock().unwrap_or_else(PoisonError::into_inner) = paused;
        paused
    }

    /// Whether setting up is paused: it was read back with a step left to
    /// start, and the user has not continued it.
    pub(crate) fn setup_paused(&self) -> bool {
        *self.pause.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Setting up is over, so nothing of it is paused.
    pub(crate) fn pause_over(&self) {
        *self.pause.lock().unwrap_or_else(PoisonError::into_inner) = false;
    }

    /// Hold the live view client's coder, whose turn came (the scaffold
    /// landed) while setting up is paused: its step waits, which the
    /// record keeps ([`CreationRecord::live_view_held`]), and continuing
    /// starts it. Whether it is held. The pause's lock is kept while the
    /// step is recorded, so a continue at the same moment either comes
    /// first, and nothing is held, or sees the held step and starts it.
    pub(crate) fn hold_live_view(&self) -> bool {
        let paused = self.pause.lock().unwrap_or_else(PoisonError::into_inner);
        let wanted = self.with_record(|record| record.live_view.is_some());
        if !*paused || wanted != Some(true) {
            return false;
        }
        self.progress(CreationStep::LiveView, StepState::Pending, None);
        true
    }

    /// ContinueSetup: the user carries a paused setup on. What was withheld
    /// starts now, as it would have: the panel designer when it waits, the
    /// live view client's coder when it is held, then whatever the record
    /// says comes next. Nothing when setting up is not paused. While the
    /// scaffolder still runs (the interview has not ended) nothing can
    /// start yet: the pause is lifted, and its end carries setting up on.
    pub(crate) fn continue_setup(self: &Arc<Self>) {
        let record = {
            let mut paused = self.pause.lock().unwrap_or_else(PoisonError::into_inner);
            // Read under the pause's lock ([`Service::hold_live_view`]).
            std::mem::take(&mut *paused).then(|| self.creation_record())
        };
        let found = record
            .flatten()
            .and_then(|record| Some((record.agent.clone()?, record)));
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
