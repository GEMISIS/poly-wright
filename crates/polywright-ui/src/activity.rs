//! What the Activity indicator shows: every piece of work in flight, plus
//! recently finished work, which lingers briefly with its outcome.
//!
//! The worker reports when an activity starts and finishes; the UI owns the
//! clock. Times here are egui's input time, in seconds.

use polywright_audio::Cue;
use polywright_core::progress::Doing;
use polywright_core::{ActivityId, ActivityKind, ActivityOutcome};

use crate::detail::AgentView;
use crate::doing;
use crate::theme::Tone;

/// How long a finished activity stays listed, in seconds.
pub(crate) const LINGER_SECS: f64 = 4.0;

/// One activity, as the shell tracks it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Tracked {
    /// The worker's id for it.
    pub(crate) id: ActivityId,
    /// What it is doing, such as "Scanning todo-web".
    pub(crate) label: String,
    /// What kind of work it is.
    pub(crate) kind: ActivityKind,
    /// Whether the worker can cancel it.
    pub(crate) cancellable: bool,
    /// When it started.
    pub(crate) started_at: f64,
    /// Whether the user asked to cancel it and the worker has not answered yet.
    pub(crate) cancel_requested: bool,
    /// Why the worker refused to cancel it, until the user asks again.
    pub(crate) cancel_refusal: Option<String>,
    /// What it is doing now, as the worker last said it in a sentence.
    pub(crate) detail: Option<String>,
    /// What its agent is doing now, by stage and tool, for
    /// [`crate::doing`] to word.
    pub(crate) doing: Option<Doing>,
    /// How and when it ended, once it has.
    pub(crate) finished: Option<Finished>,
}

/// How and when an activity ended.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Finished {
    /// How it ended.
    pub(crate) outcome: ActivityOutcome,
    /// When it ended.
    pub(crate) at: f64,
}

impl Tracked {
    /// How long it has run, or ran, at `now`.
    pub(crate) fn elapsed(&self, now: f64) -> f64 {
        let end = self.finished.as_ref().map_or(now, |finished| finished.at);
        (end - self.started_at).max(0.0)
    }

    /// What it is doing now, worded for `view`: the worker's own sentence,
    /// else its agent's stage and tool, while it runs.
    pub(crate) fn detail_for(&self, view: AgentView) -> Option<String> {
        match (&self.detail, view) {
            (_, AgentView::Results) => None,
            (Some(said), _) => Some(said.clone()),
            (None, _) => doing::detail_words(view, None, self.doing.as_ref()),
        }
    }

    /// Whether to offer a Cancel button for it.
    pub(crate) fn can_cancel(&self) -> bool {
        self.cancellable && self.finished.is_none() && !self.cancel_requested
    }

    /// Its state in a few words.
    pub(crate) fn state_text(&self) -> String {
        match &self.finished {
            None if self.cancel_requested => "Cancelling".to_string(),
            None => "Running".to_string(),
            Some(Finished {
                outcome: ActivityOutcome::Failed { message },
                ..
            }) => format!("Failed: {message}"),
            Some(finished) => outcome_word(&finished.outcome).to_string(),
        }
    }

    /// How its state should be colored: running or cancelled work is
    /// neutral.
    pub(crate) fn tone(&self) -> Tone {
        match self.finished.as_ref().map(|finished| &finished.outcome) {
            Some(ActivityOutcome::Succeeded) => Tone::Success,
            Some(ActivityOutcome::Failed { .. }) => Tone::Danger,
            Some(ActivityOutcome::Cancelled) | None => Tone::Neutral,
        }
    }
}

/// The cue to queue when an activity of `kind` ends with `outcome`.
///
/// Only an agent's long work is worth a chime, since the user may have
/// looked away: Done when it finishes, Error when it fails. The shell's own
/// background work is routine and stays quiet, as does anything the user
/// cancelled themselves.
pub(crate) fn outcome_cue(kind: ActivityKind, outcome: &ActivityOutcome) -> Option<Cue> {
    match (outcome, kind) {
        (ActivityOutcome::Failed { .. }, ActivityKind::Agent) => Some(Cue::Error),
        (ActivityOutcome::Succeeded, ActivityKind::Agent) => Some(Cue::Done),
        (_, ActivityKind::Background) | (ActivityOutcome::Cancelled, _) => None,
    }
}

/// How an activity ended, in one word: `Done`, `Failed` or `Cancelled`.
pub(crate) fn outcome_word(outcome: &ActivityOutcome) -> &'static str {
    match outcome {
        ActivityOutcome::Succeeded => "Done",
        ActivityOutcome::Failed { .. } => "Failed",
        ActivityOutcome::Cancelled => "Cancelled",
    }
}

/// A short name for `kind`.
pub(crate) fn kind_label(kind: ActivityKind) -> &'static str {
    match kind {
        ActivityKind::Background => "Background",
        ActivityKind::Agent => "Agent",
    }
}

/// `secs` as a short duration, such as `3.2 s` or `2 min 05 s`.
pub(crate) fn format_elapsed(secs: f64) -> String {
    if secs < 60.0 {
        format!("{secs:.1} s")
    } else {
        let whole = secs as u64;
        format!("{} min {:02} s", whole / 60, whole % 60)
    }
}

/// Every activity the indicator lists, oldest first.
#[derive(Debug, Default)]
pub(crate) struct Activities {
    items: Vec<Tracked>,
}

impl Activities {
    /// Every listed activity, oldest first.
    pub(crate) fn items(&self) -> &[Tracked] {
        &self.items
    }

    /// How many agents are still running.
    pub(crate) fn agents_running(&self) -> usize {
        self.items
            .iter()
            .filter(|item| item.finished.is_none() && item.kind == ActivityKind::Agent)
            .count()
    }

    /// The activity that finished last, with how it ended, while it is still
    /// listed. Of activities that finished at the same moment, the one that
    /// started last.
    pub(crate) fn latest_finished(&self) -> Option<(&Tracked, &Finished)> {
        self.items
            .iter()
            .filter_map(|item| item.finished.as_ref().map(|finished| (item, finished)))
            .max_by(|(_, a), (_, b)| a.at.total_cmp(&b.at))
    }

    /// Record that an activity started at `now`. A repeated id replaces the
    /// earlier entry.
    pub(crate) fn start(
        &mut self,
        id: ActivityId,
        label: String,
        kind: ActivityKind,
        cancellable: bool,
        now: f64,
    ) {
        self.items.retain(|item| item.id != id);
        self.items.push(Tracked {
            id,
            label,
            kind,
            cancellable,
            started_at: now,
            cancel_requested: false,
            cancel_refusal: None,
            detail: None,
            doing: None,
            finished: None,
        });
    }

    /// Record what a running activity is doing now, in the worker's words.
    /// An id the shell never saw start is ignored.
    pub(crate) fn update(&mut self, id: ActivityId, detail: String) {
        if let Some(item) = self.items.iter_mut().find(|item| item.id == id) {
            item.detail = Some(detail);
            item.doing = None;
        }
    }

    /// Record what a running activity's agent is doing now, by stage and
    /// tool. An id the shell never saw start is ignored.
    pub(crate) fn doing(&mut self, id: ActivityId, doing: Doing) {
        if let Some(item) = self.items.iter_mut().find(|item| item.id == id) {
            item.detail = None;
            item.doing = Some(doing);
        }
    }

    /// Record that an activity finished at `now`, and return the cue its
    /// outcome deserves. An id the shell never saw start is ignored.
    pub(crate) fn finish(
        &mut self,
        id: ActivityId,
        outcome: ActivityOutcome,
        now: f64,
    ) -> Option<Cue> {
        let Some(item) = self.items.iter_mut().find(|item| item.id == id) else {
            let unknown = id.0;
            tracing::debug!(
                unknown,
                "a finish arrived for an activity that never started"
            );
            return None;
        };
        let cue = outcome_cue(item.kind, &outcome);
        item.finished = Some(Finished { outcome, at: now });
        cue
    }

    /// Mark a running activity as being cancelled, so the indicator shows it
    /// at once. Returns whether there was such an activity to mark.
    pub(crate) fn request_cancel(&mut self, id: ActivityId) -> bool {
        match self.items.iter_mut().find(|item| item.id == id) {
            Some(item) if item.can_cancel() => {
                item.cancel_requested = true;
                item.cancel_refusal = None;
                true
            }
            _ => false,
        }
    }

    /// The worker refused to cancel the activity `id`: it shows as running
    /// again, with the reason. An id the shell does not list is ignored.
    pub(crate) fn cancel_refused(&mut self, id: ActivityId, message: String) {
        if let Some(item) = self.items.iter_mut().find(|item| item.id == id) {
            item.cancel_requested = false;
            item.cancel_refusal = Some(message);
        }
    }

    /// Withdraw every cancel request: the worker has stopped and never
    /// received them.
    pub(crate) fn cancels_failed(&mut self) {
        for item in &mut self.items {
            item.cancel_requested = false;
        }
    }

    /// Drop finished activities that have lingered for [`LINGER_SECS`].
    pub(crate) fn prune(&mut self, now: f64) {
        self.items.retain(|item| match &item.finished {
            Some(finished) => now - finished.at < LINGER_SECS,
            None => true,
        });
    }

    /// Seconds until the next lingering activity should disappear, so the
    /// shell can schedule exactly one repaint for it instead of spinning.
    pub(crate) fn next_expiry(&self, now: f64) -> Option<f64> {
        self.items
            .iter()
            .filter_map(|item| item.finished.as_ref())
            .map(|finished| (finished.at + LINGER_SECS - now).max(0.0))
            .min_by(f64::total_cmp)
    }
}

#[cfg(test)]
mod tests;
