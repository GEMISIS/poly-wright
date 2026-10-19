//! What the headless commands (`chat`, `setup`, `key`) share: the service
//! they talk to, and waiting on it without spinning.
//!
//! The service is the one the window runs, reached through the same
//! [`WorkerLink`]. The link never waits, so a headless command polls it with
//! [`pump`]: it drains whatever events have arrived and, when there are none,
//! calls an injected `wait`. The binary makes that a [`Doorbell`] wait, which
//! returns as soon as the service emits an event (the service rings the bell
//! where the window would repaint) or after [`POLL_INTERVAL`] at the latest.
//! Tests pass a `wait` that plays the service's part, so nothing here sleeps
//! or starts a thread.
//!
//! A link cannot tell an idle service from a stopped one, so while it is idle
//! [`pump`] cancels [`LIVENESS_PROBE`], an activity no service ever starts: the
//! send fails once the service has gone, and the command reports
//! [`SERVICE_STOPPED`] instead of waiting forever.

use std::io::Write;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use anyhow::Context;
use polywright_core::profile::Profile;
use polywright_core::worker::NoticeLevel;
use polywright_core::{ActivityId, Command, Event, Project, Repaint, WorkerLink};

/// What a headless command asks the composition root for: the service,
/// running on `project`, in `profile`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceRequest {
    /// The project the service works on.
    pub project: Project,
    /// Where everything is kept: the real installation or a sandbox.
    pub profile: Profile,
}

/// The longest a [`Doorbell`] wait in the binary lasts without an event: how
/// often an idle command checks the service is still running.
pub const POLL_INTERVAL: Duration = Duration::from_millis(250);

/// An activity id no service allocates (ids start at 1), so cancelling it
/// does nothing. [`pump`] sends it while idle to learn whether the service
/// is still there.
pub const LIVENESS_PROBE: ActivityId = ActivityId(0);

/// The error when the service stops before a command has its answer.
pub const SERVICE_STOPPED: &str = "the PolyWright service stopped unexpectedly";

/// Wakes a waiting headless command when the service has news.
///
/// Its [`Doorbell::repaint`] is the [`Repaint`] the service calls after every
/// event; [`Doorbell::wait`] returns once that has happened, or after a
/// timeout. A ring that comes before the wait is not lost.
#[derive(Clone, Default)]
pub struct Doorbell {
    rung: Arc<(Mutex<bool>, Condvar)>,
}

impl Doorbell {
    /// Ring the bell: the next [`Doorbell::wait`], or the one in progress,
    /// returns at once.
    pub fn ring(&self) {
        let (flag, bell) = &*self.rung;
        *flag.lock().unwrap_or_else(PoisonError::into_inner) = true;
        bell.notify_all();
    }

    /// A [`Repaint`] that rings this bell, for the service.
    pub fn repaint(&self) -> Repaint {
        let bell = self.clone();
        Arc::new(move || bell.ring())
    }

    /// Wait until the bell has rung, or for `timeout`, whichever is first,
    /// and reset it.
    pub fn wait(&self, timeout: Duration) {
        let (flag, bell) = &*self.rung;
        let guard = flag.lock().unwrap_or_else(PoisonError::into_inner);
        let (mut rung, _) = bell
            .wait_timeout_while(guard, timeout, |rung| !*rung)
            .unwrap_or_else(PoisonError::into_inner);
        *rung = false;
    }
}

/// Something waiting on the service: it takes each event as it arrives and
/// says when it has what it was waiting for.
pub trait Listener {
    /// Take one event. An error ends the wait with that error.
    fn event(&mut self, event: Event) -> anyhow::Result<()>;

    /// Act on anything other than the service, such as a line the user typed
    /// during the wait. Called before every check of [`Listener::done`]. An
    /// error ends the wait with that error.
    fn between(&mut self) -> anyhow::Result<()>;

    /// Whether the wait is over.
    fn done(&self) -> bool;
}

/// Send `command`, failing with [`SERVICE_STOPPED`] if the service has gone.
pub fn send(link: &WorkerLink, command: Command) -> anyhow::Result<()> {
    anyhow::ensure!(link.send(command), SERVICE_STOPPED);
    Ok(())
}

/// Give `listener` the service's events until it is done, calling `wait`
/// whenever none are pending, and [`Listener::between`] before each check.
/// Fails with [`SERVICE_STOPPED`] if the service stops first, once every
/// event it sent has been taken.
pub fn pump(link: &WorkerLink, wait: &dyn Fn(), listener: &mut dyn Listener) -> anyhow::Result<()> {
    let mut stopped = false;
    loop {
        listener.between()?;
        if listener.done() {
            return Ok(());
        }
        let events = link.drain();
        if !events.is_empty() {
            for event in events {
                listener.event(event)?;
            }
        } else if stopped {
            anyhow::bail!(SERVICE_STOPPED);
        } else if link.send(Command::Cancel(LIVENESS_PROBE)) {
            wait();
        } else {
            // Drain once more before giving up: events sent just before the
            // service stopped are still in the channel.
            stopped = true;
        }
    }
}

/// How a notice is introduced on a line of its own, such as `warning`.
pub fn notice_prefix(level: NoticeLevel) -> &'static str {
    match level {
        NoticeLevel::Info => "note",
        NoticeLevel::Warning => "warning",
        NoticeLevel::Error => "error",
    }
}

/// Write `text` to `out` and flush it.
pub fn write_text(out: &mut dyn Write, text: &str) -> anyhow::Result<()> {
    out.write_all(text.as_bytes())
        .and_then(|()| out.flush())
        .context("could not write the output")
}

#[cfg(test)]
#[path = "headless_tests.rs"]
mod tests;
