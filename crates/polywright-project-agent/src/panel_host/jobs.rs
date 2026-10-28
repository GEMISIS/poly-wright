//! Where the panel host's blocking work runs: the service's blocking pool,
//! each job behind a catch. A bug in one (a panic) ends just that job, and
//! the user is told, as for any other piece of the service's work
//! ([`crate::service`]); the thread goes on to the next.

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
                tracing::error!(doing, %panic, "a bug in a panel's job was contained");
                events.emit(Event::Notice {
                    level: NoticeLevel::Error,
                    text: contain::bug(&doing, &panic),
                });
            }
        });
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
        // Parts tested alone tell their bugs to no one; the runtime's end
        // waits for the job.
        let untold = Jobs::untold(runtime.handle().clone());
        untold.run("reading the items", || panic!("told to no one"));
        drop(runtime);
    }
}
