//! The services this process starts, each on a thread it owns, so the
//! process can wait for them to shut down before it exits.
//!
//! [`run_service`] returns once the UI's link is gone and the backend has
//! shut down, which is what stops Leviath's `lev serve` sidecar. A process
//! that exits first cuts that short and can leave the sidecar running. So
//! every service the binary starts goes through [`ServiceThreads`], and once
//! the command is over `main` calls [`ServiceThreads::join`]:
//!
//! - after a headless command (`chat`, `setup`, `key`), whose link is dropped
//!   when the command returns;
//! - after the window closes: `eframe::run_native` drops the app, and with it
//!   the link, before it returns.
//!
//! The wait is bounded ([`SHUTDOWN_TIMEOUT`]), so a service that hangs never
//! keeps the process from exiting.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use polywright_core::{LauncherLink, Repaint, WorkerEndpoint, WorkerLink, launcher_channel};
use polywright_project_agent::{ServiceParts, run_service};

use crate::launcher::{LauncherParts, run_launcher};

/// The longest [`ServiceThreads::join`] waits in the binary, for every
/// service together.
pub const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);

/// What a service thread runs: it serves the endpoint until the link is gone.
pub type Serve = Box<dyn FnOnce(WorkerEndpoint) + Send>;

/// The services started so far, each on its own thread.
#[derive(Default)]
pub struct ServiceThreads {
    /// One receiver per thread. Nothing is ever sent: a receiver disconnects
    /// when its thread's sender is dropped, as the thread ends.
    running: Mutex<Vec<Receiver<()>>>,
}

impl ServiceThreads {
    /// Start the Project Agent's service on `parts`, on a thread of its own,
    /// and return the UI's link. `repaint` is called after every event.
    pub fn spawn(&self, parts: ServiceParts, repaint: Repaint) -> WorkerLink {
        self.spawn_with(
            Box::new(move |endpoint| run_service(parts, endpoint)),
            repaint,
        )
    }

    /// Start `serve` on a thread of its own with the worker end of a new
    /// channel, and return the UI's link.
    pub fn spawn_with(&self, serve: Serve, repaint: Repaint) -> WorkerLink {
        let (link, endpoint) = polywright_core::channel(repaint);
        self.track("polywright-agent", move || serve(endpoint));
        link
    }

    /// Start the launcher service on `parts`, on a thread of its own, and
    /// return the UI's link. `repaint` is called after every event. The thread
    /// stops once the link is gone, like a project's service.
    pub fn spawn_launcher(&self, parts: LauncherParts, repaint: Repaint) -> LauncherLink {
        let (link, endpoint) = launcher_channel(repaint);
        self.track("polywright-launcher", move || {
            run_launcher(parts, &endpoint);
        });
        link
    }

    /// Run `run` on a thread called `name`, and remember it so
    /// [`ServiceThreads::join`] can wait for it.
    fn track(&self, name: &str, run: impl FnOnce() + Send + 'static) {
        let (finished, done) = mpsc::channel::<()>();
        std::thread::Builder::new()
            .name(name.to_string())
            .spawn(move || {
                // Dropped when `run` returns, or unwinds.
                let _finished = finished;
                run();
            })
            .expect("the OS refused to start a PolyWright service thread");
        self.running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(done);
    }

    /// Wait until every service started so far has finished, for at most
    /// `timeout` in all, and return how many are still running.
    ///
    /// A service finishes once its link is gone, so drop the links first.
    pub fn join(&self, timeout: Duration) -> usize {
        let deadline = Instant::now() + timeout;
        let running =
            std::mem::take(&mut *self.running.lock().unwrap_or_else(PoisonError::into_inner));
        let stuck = running
            .iter()
            .filter(|done| still_running(done, deadline))
            .count();
        if stuck > 0 {
            tracing::warn!(
                stuck,
                "the Project Agent did not shut down in time; a Leviath sidecar may be left \
                 running until PolyWright next starts"
            );
        }
        stuck
    }
}

/// Whether the thread behind `done` is still running at `deadline`.
fn still_running(done: &Receiver<()>, deadline: Instant) -> bool {
    let left = deadline.saturating_duration_since(Instant::now());
    done.recv_timeout(left) == Err(RecvTimeoutError::Timeout)
}

#[cfg(test)]
#[path = "services_tests.rs"]
mod tests;
