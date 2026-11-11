//! Where the panel host's blocking work runs: the service's blocking pool,
//! each job behind a catch. A bug in one (a panic) ends just that job, and
//! the user is told, as for any other piece of the service's work
//! ([`crate::service`]); the thread goes on to the next.
//!
//! Work that must not flood the pool, or must run in order, goes through a
//! [`Lane`]: its jobs run in the order given, at most so many at a time,
//! the rest waiting in its queue rather than on a thread.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use polywright_core::contain;
use polywright_core::worker::{Event, EventSender, NoticeLevel};
use tokio::runtime::Handle;

/// Runs the panel host's blocking jobs, telling `events` of a bug.
#[derive(Clone)]
pub(crate) struct Jobs {
    /// The service's runtime.
    runtime: Handle,
    /// Where a bug is told.
    events: EventSender,
}

impl std::fmt::Debug for Jobs {
    /// Its runtime; where bugs are told says nothing.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Jobs")
            .field("runtime", &self.runtime)
            .finish_non_exhaustive()
    }
}

impl Jobs {
    /// Jobs on `runtime`'s blocking pool, their bugs told to `events`.
    pub(crate) fn new(runtime: Handle, events: EventSender) -> Self {
        Self { runtime, events }
    }

    /// Jobs on `runtime`'s blocking pool whose bugs are told to no one: for
    /// tests of the host's parts alone.
    #[cfg(test)]
    pub(crate) fn untold(runtime: Handle) -> Self {
        let (_link, endpoint) = polywright_core::channel(std::sync::Arc::new(|| {}));
        Self::new(runtime, endpoint.split().1)
    }

    /// The runtime, for the async work around a job.
    pub(crate) fn runtime(&self) -> &Handle {
        &self.runtime
    }

    /// Run `job` on the blocking pool. A panic in it is a bug in PolyWright
    /// while `doing` it ("syncing the panels"): it ends just this job, and
    /// the user is told.
    pub(crate) fn run(&self, doing: &str, job: impl FnOnce() + Send + 'static) {
        self.run_boxed(doing, Box::new(job));
    }

    /// [`Jobs::run`], for any job: one copy of the containment, however
    /// many kinds of job there are.
    fn run_boxed(&self, doing: &str, job: Box<dyn FnOnce() + Send>) {
        let (doing, events) = (doing.to_owned(), self.events.clone());
        self.runtime.spawn_blocking(move || {
            if let Err(panic) = contain::catch(job) {
                told(&events, &doing, &panic);
            }
        });
    }
}

/// Tell `events` of a bug `panic` said while `doing` something.
fn told(events: &EventSender, doing: &str, panic: &str) {
    tracing::error!(doing, %panic, "a bug in a panel's job was contained");
    events.emit(Event::Notice {
        level: NoticeLevel::Error,
        text: contain::bug(doing, panic),
    });
}

/// A job a [`Lane`] runs.
type Job = Box<dyn FnOnce() + Send>;

/// Jobs run in the order given, at most `limit` at a time: the rest wait in
/// its queue, not on a thread of the pool. One with a limit of one runs its
/// jobs one after another.
pub(crate) struct Lane {
    /// What its jobs do, as a bug in one is told ("decoding pictures").
    doing: &'static str,
    /// How many run at once.
    limit: usize,
    /// The jobs waiting, and how many run.
    state: Mutex<(VecDeque<Job>, usize)>,
}

impl std::fmt::Debug for Lane {
    /// What it does and how full it is.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (waiting, running) = {
            let state = super::lock(&self.state);
            (state.0.len(), state.1)
        };
        f.debug_struct("Lane")
            .field("doing", &self.doing)
            .field("limit", &self.limit)
            .field("waiting", &waiting)
            .field("running", &running)
            .finish()
    }
}

impl Lane {
    /// A lane running at most `limit` (at least one) of its jobs at once,
    /// which do `doing`.
    pub(crate) fn new(doing: &'static str, limit: usize) -> Arc<Self> {
        Arc::new(Self {
            doing,
            limit: limit.max(1),
            state: Mutex::default(),
        })
    }

    /// Run `job` on `jobs`' pool once its turn comes. A panic in it ends
    /// just it, and is told as [`Jobs::run`] tells one.
    pub(crate) fn run(self: &Arc<Self>, jobs: &Jobs, job: impl FnOnce() + Send + 'static) {
        let start = {
            let mut state = super::lock(&self.state);
            state.0.push_back(Box::new(job));
            let start = state.1 < self.limit;
            state.1 += usize::from(start);
            start
        };
        if start {
            let (lane, events) = (Arc::clone(self), jobs.events.clone());
            jobs.run(self.doing, move || lane.drain(&events));
        }
    }

    /// Run its jobs until none waits.
    fn drain(&self, events: &EventSender) {
        loop {
            let next = {
                let mut state = super::lock(&self.state);
                let next = state.0.pop_front();
                state.1 -= usize::from(next.is_none());
                next
            };
            let Some(job) = next else {
                return;
            };
            if let Err(panic) = contain::catch(job) {
                told(events, self.doing, &panic);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use polywright_core::channel;
    use polywright_core::worker::split_details;
    use polywright_testkit::wait_until;

    use super::*;

    #[test]
    fn a_job_that_panics_ends_alone_and_says_so() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (link, endpoint) = channel(std::sync::Arc::new(|| {}));
        let (_commands, events) = endpoint.split();
        let jobs = Jobs::new(runtime.handle().clone(), events);
        jobs.run("reading the items", || panic!("a bug in reading"));
        let (ran, done) = std::sync::mpsc::channel();
        jobs.run("reading the items", move || ran.send(()).unwrap());
        done.recv().unwrap();
        let mut seen = Vec::new();
        wait_until("the bug's notice", &mut || {
            seen.extend(link.drain());
            !seen.is_empty()
        });
        let text = contain::bug("reading the items", "a bug in reading");
        assert!(split_details(&text).0.contains("while reading the items"));
        let notice = Event::Notice {
            level: NoticeLevel::Error,
            text,
        };
        assert_eq!(seen, [notice]);
        assert!(format!("{jobs:?}").starts_with("Jobs { runtime: "));
        // Parts tested alone tell their bugs to no one. Dropping the
        // runtime waits for a blocking job that has started, but discards
        // one still queued for a thread: so the test waits until this one
        // has started before it drops the runtime, and the job always runs.
        let untold = Jobs::untold(runtime.handle().clone());
        let (started, start) = std::sync::mpsc::channel();
        untold.run("reading the items", move || {
            started.send(()).unwrap();
            panic!("told to no one")
        });
        start.recv().unwrap();
        drop(runtime);
    }

    #[test]
    fn a_lane_runs_at_most_its_limit_at_once_in_order_past_a_bug() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (link, endpoint) = channel(Arc::new(|| {}));
        let jobs = Jobs::new(runtime.handle().clone(), endpoint.split().1);
        // Two at a time, however many wait.
        let lane = Lane::new("decoding", 2);
        let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (done, finished) = std::sync::mpsc::channel();
        for _ in 0..8 {
            let (now, most, done) = (Arc::clone(&now), Arc::clone(&most), done.clone());
            lane.run(&jobs, move || {
                let running = now.fetch_add(1, Ordering::SeqCst) + 1;
                most.fetch_max(running, Ordering::SeqCst);
                std::thread::sleep(std::time::Duration::from_millis(5));
                now.fetch_sub(1, Ordering::SeqCst);
                done.send(()).unwrap();
            });
        }
        for _ in 0..8 {
            finished.recv().unwrap();
        }
        assert!(most.load(Ordering::SeqCst) <= 2);
        // One at a time runs them in order; a bug ends just its job.
        let serial = Lane::new("handling a change", 0);
        let order = Arc::new(Mutex::new(Vec::new()));
        for n in 0..5 {
            let (order, done) = (Arc::clone(&order), done.clone());
            serial.run(&jobs, move || {
                order.lock().unwrap().push(n);
                assert_ne!(n, 2, "a bug in the third");
                done.send(()).unwrap();
            });
        }
        for _ in 0..4 {
            finished.recv().unwrap();
        }
        assert_eq!(*order.lock().unwrap(), [0, 1, 2, 3, 4]);
        let mut seen = Vec::new();
        wait_until("the bug's notice", &mut || {
            seen.extend(link.drain());
            !seen.is_empty()
        });
        assert!(
            matches!(&seen[0], Event::Notice { text, .. } if text.contains("handling a change"))
        );
        wait_until("the lane to empty", &mut || {
            format!("{serial:?}").contains("waiting: 0, running: 0")
        });
        assert!(format!("{serial:?}").contains("limit: 1"));
    }
}
