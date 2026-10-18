//! Counting what agents do, for the pace the UI shows.
//!
//! Every Project Agent tool call, and every tool call, stage change and
//! sub-agent spawn a specialist's backend reports, is one action. They are
//! added up here and sent as [`Event::Actions`] at most once every
//! [`REPORT_EVERY`]: the first after a quiet spell goes out at once, and the
//! ones that follow it within that time go out together when it is up. A
//! report is never 0, and nothing counted is lost.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use polywright_core::worker::{Event, EventSender};
use tokio::runtime::Handle;

use crate::service::BusyGuard;

/// The shortest time between two reports: about four a second.
pub(crate) const REPORT_EVERY: Duration = Duration::from_millis(250);

/// What has been counted and reported so far.
#[derive(Debug, Default)]
struct Tally {
    /// Counted, not reported yet.
    pending: u32,
    /// When the last report went out.
    reported: Option<Instant>,
    /// Whether a report is already waiting for its time.
    due: bool,
}

impl Tally {
    /// Send what is pending, now.
    fn report(&mut self, events: &EventSender) {
        self.reported = Some(Instant::now());
        self.due = false;
        events.emit(Event::Actions(std::mem::take(&mut self.pending)));
    }
}

/// Adds up actions and reports them to the UI.
pub(crate) struct Actions {
    tally: Arc<Mutex<Tally>>,
    events: EventSender,
    runtime: Handle,
    /// The service's count of work in flight; a report waiting for its time
    /// is counted in it.
    busy: Arc<AtomicUsize>,
    every: Duration,
}

impl Actions {
    /// Report to `events`, at most once every `every`, waiting on `runtime`
    /// and counting a waiting report in `busy`.
    pub(crate) fn new(
        events: EventSender,
        runtime: Handle,
        busy: Arc<AtomicUsize>,
        every: Duration,
    ) -> Self {
        Self {
            tally: Arc::new(Mutex::new(Tally::default())),
            events,
            runtime,
            busy,
            every,
        }
    }

    /// Count `count` more actions.
    pub(crate) fn add(&self, count: u32) {
        if count == 0 {
            return;
        }
        let mut tally = lock(&self.tally);
        tally.pending = tally.pending.saturating_add(count);
        if tally.due {
            return;
        }
        let wait = tally
            .reported
            .map_or(Duration::ZERO, |at| self.every.saturating_sub(at.elapsed()));
        if wait.is_zero() {
            tally.report(&self.events);
            return;
        }
        tally.due = true;
        self.busy.fetch_add(1, Ordering::SeqCst);
        let guard = BusyGuard(Arc::clone(&self.busy));
        let shared = Arc::clone(&self.tally);
        let events = self.events.clone();
        self.runtime.spawn(async move {
            let _guard = guard;
            tokio::time::sleep(wait).await;
            lock(&shared).report(&events);
        });
    }
}

/// Lock `tally`, ignoring poison: a count is never left half-made.
fn lock(tally: &Mutex<Tally>) -> MutexGuard<'_, Tally> {
    tally.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use polywright_core::{WorkerLink, channel};
    use polywright_testkit::wait_until;

    use super::*;

    struct Rig {
        actions: Actions,
        link: WorkerLink,
        busy: Arc<AtomicUsize>,
        _runtime: tokio::runtime::Runtime,
    }

    fn rig(every: Duration) -> Rig {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let (link, endpoint) = channel(Arc::new(|| {}));
        let (_commands, events) = endpoint.split();
        let busy = Arc::new(AtomicUsize::new(0));
        let actions = Actions::new(events, runtime.handle().clone(), Arc::clone(&busy), every);
        Rig {
            actions,
            link,
            busy,
            _runtime: runtime,
        }
    }

    /// The count `event` reports, when it is a report.
    fn reported(event: &Event) -> Option<u32> {
        match event {
            Event::Actions(count) => Some(*count),
            _ => None,
        }
    }

    #[test]
    fn only_reports_have_counts() {
        assert_eq!(reported(&Event::Actions(2)), Some(2));
        assert_eq!(reported(&Event::ProjectStateReady), None);
    }

    impl Rig {
        /// Every report so far, once none is waiting.
        fn reports(&self) -> Vec<u32> {
            let busy = Arc::clone(&self.busy);
            wait_until("the waiting report", &mut || {
                busy.load(Ordering::SeqCst) == 0
            });
            let events = self.link.drain();
            let counts: Vec<u32> = events.iter().filter_map(reported).collect();
            assert_eq!(counts.len(), events.len(), "only reports: {events:?}");
            counts
        }
    }

    #[test]
    fn the_first_actions_are_reported_at_once() {
        let rig = rig(Duration::from_secs(600));
        rig.actions.add(2);
        assert_eq!(rig.link.drain(), vec![Event::Actions(2)]);
    }

    #[test]
    fn actions_soon_after_a_report_wait_and_go_out_together() {
        let rig = rig(Duration::from_millis(200));
        rig.actions.add(1);
        rig.actions.add(2);
        rig.actions.add(3);
        // Nothing is reported for no actions.
        rig.actions.add(0);
        assert_eq!(rig.reports(), vec![1, 5]);
        // A quiet spell over, the next is reported at once again.
        std::thread::sleep(Duration::from_millis(250));
        rig.actions.add(4);
        assert_eq!(rig.link.drain(), vec![Event::Actions(4)]);
    }

    #[test]
    fn a_steady_stream_is_reported_a_few_times_a_second() {
        let rig = rig(REPORT_EVERY);
        let start = Instant::now();
        for _ in 0..60 {
            rig.actions.add(1);
            std::thread::sleep(Duration::from_millis(10));
        }
        let spell = start.elapsed();
        let reports = rig.reports();
        // One at once, then at most one per 250 ms, the last after the spell.
        let most = spell.as_millis() / REPORT_EVERY.as_millis() + 2;
        assert!(reports.len() as u128 <= most, "{reports:?} in {spell:?}");
        assert!(reports.len() >= 2, "{reports:?} in {spell:?}");
        assert!(reports.iter().all(|count| *count > 0), "{reports:?}");
        assert_eq!(reports.iter().sum::<u32>(), 60);
    }

    #[test]
    fn a_count_survives_a_poisoned_lock() {
        let rig = rig(Duration::from_secs(600));
        polywright_testkit::with_silenced_panics(|| {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _held = rig.actions.tally.lock().unwrap();
                panic!("poison the tally");
            }));
        });
        rig.actions.add(1);
        assert_eq!(rig.link.drain(), vec![Event::Actions(1)]);
    }
}
