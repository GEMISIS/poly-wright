//! Following one task's run until it ends.
//!
//! Over the `runEvents` subscription when the sidecar serves it, otherwise by
//! reading the run once a second. Delivery on the subscription is
//! at-most-once and Leviath keeps no replay (gap G9), so the run is read
//! again whenever something may have been missed: after every (re)connect, on
//! `EventsDroppedEvent` and `DaemonLinkChangedEvent`, and on a slow timer.
//! When the sidecar dies the watcher waits for its restart and picks up where
//! the run is.

use std::sync::Arc;
use std::time::Duration;

use futures_util::future::{Either, select};
use polywright_backend::{TaskEvent, TaskSink};
use polywright_core::TaskId;
use polywright_core::task::TaskStatus;
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::events::{Next, Tracker};
use crate::gql::{Client, Endpoint, GqlError, decode, read_response};
use crate::inputs::events_variables;
use crate::ops::{EVENTS, EventData, Frame, RESULT, RUN, ResultData, RunData, RunResult, RunState};
use crate::preflight::describe;
use crate::sidecar::{Live, Phase, Sidecar};
use crate::ws::{Incoming, Socket};

/// Open a socket subscribed to `task`'s runs, and wait for the opening
/// frame, which says the subscription is live.
pub async fn open(endpoint: &Endpoint, task: &TaskId, timeout: Duration) -> Result<Socket, String> {
    let mut socket = Socket::connect(endpoint, timeout).await?;
    // A write that fails here shows as the wait below failing.
    let _ = socket.subscribe(EVENTS, events_variables(task)).await;
    tokio::time::timeout(timeout, opened(&mut socket))
        .await
        .map_err(|_| "the subscription did not open in time".to_string())??;
    Ok(socket)
}

/// Read until the opening frame.
async fn opened(socket: &mut Socket) -> Result<(), String> {
    loop {
        match socket.recv().await {
            Incoming::Next(payload) => {
                if let Ok(Frame::SubscriptionOpenedEvent {}) = frame(&payload) {
                    return Ok(());
                }
            }
            Incoming::Ping => {
                let _ = socket.pong().await;
            }
            Incoming::Error(error) => return Err(format!("the subscription was refused: {error}")),
            Incoming::Complete | Incoming::Closed => {
                return Err("the subscription closed before it opened".to_string());
            }
        }
    }
}

/// The frame in a `next` payload.
pub fn frame(payload: &Value) -> Result<Frame, GqlError> {
    let data = read_response(payload.to_string().as_bytes())?;
    decode::<EventData>(data).map(|data| data.run_events)
}

/// The run as it stands, or `None` when Leviath has no such run.
pub async fn read_run(
    client: &Client,
    run_id: &str,
    timeout: Duration,
) -> Result<Option<RunState>, GqlError> {
    let data = client
        .request(RUN, json!({ "id": run_id }), timeout)
        .await?;
    decode::<RunData>(data).map(|data| data.run)
}

/// A finished run's result, or `None` when Leviath has no such run.
pub async fn read_result(
    client: &Client,
    run_id: &str,
    timeout: Duration,
) -> Result<Option<RunResult>, GqlError> {
    let data = client
        .request(RESULT, json!({ "id": run_id }), timeout)
        .await?;
    decode::<ResultData>(data).map(|data| data.run)
}

/// How a step of following went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// Keep following.
    Go,
    /// The task's last event is sent.
    Done,
    /// The connection to the sidecar is lost: wait for it and reconnect.
    Lost,
}

/// Follows one task's run and reports it on the task's sink.
pub struct Watcher {
    sidecar: Arc<Sidecar>,
    sink: TaskSink,
    tracker: Tracker,
}

impl Watcher {
    /// A watcher for `task`, running as `run_id`, reporting on `sink`.
    pub fn new(sidecar: Arc<Sidecar>, sink: TaskSink, task: TaskId, run_id: String) -> Self {
        Self {
            sidecar,
            sink,
            tracker: Tracker::new(task, run_id),
        }
    }

    /// Follow the run until it ends or the window closes. `socket` is the
    /// subscription opened before the run was spawned, when there is one.
    pub async fn run(mut self, mut socket: Option<Socket>) {
        let reconnect = self.sidecar.timings().reconnect;
        while let Some(live) = self.wait_live().await {
            let step = match live.client.endpoint().subscriptions {
                true => self.follow(&live, socket.take()).await,
                false => self.poll(&live).await,
            };
            if step == Step::Done {
                return;
            }
            tokio::time::sleep(reconnect).await;
        }
    }

    /// Wait for the sidecar to be up; `None` once the window is closing.
    async fn wait_live(&mut self) -> Option<Arc<Live>> {
        let mut phases = self.sidecar.watch();
        loop {
            let phase = phases.borrow_and_update().clone();
            match phase {
                Phase::Up(live) => return Some(live),
                Phase::Shutdown => return None,
                Phase::Failed(status) => self.lost(&describe(&status)),
                Phase::Idle => {}
            }
            // The watcher holds the sidecar, so its sender outlives this.
            let _ = phases.changed().await;
        }
    }

    /// Say the task cannot be followed right now.
    fn lost(&mut self, problem: &str) {
        let mut out = Vec::new();
        let reason = format!("Lost contact with Leviath: {problem}");
        self.tracker
            .status(TaskStatus::NeedsAttention { reason }, &mut out);
        self.emit(out);
    }

    /// Send `events` to the sink.
    fn emit(&self, events: Vec<TaskEvent>) {
        for event in events {
            (self.sink)(event);
        }
    }

    /// Follow over the subscription until the run ends or the socket is lost.
    async fn follow(&mut self, live: &Live, socket: Option<Socket>) -> Step {
        let timings = self.sidecar.timings().clone();
        let mut socket = match socket {
            Some(socket) => socket,
            None => match open(live.client.endpoint(), self.tracker.task(), timings.ws).await {
                Ok(socket) => socket,
                Err(error) => {
                    tracing::warn!(%error, "could not follow a Leviath run");
                    return Step::Lost;
                }
            },
        };
        let step = self.reread(live).await;
        if step != Step::Go {
            return step;
        }
        let mut next_ping = Instant::now() + timings.ping;
        let mut next_read = Instant::now() + timings.reread;
        loop {
            let deadline = next_ping.min(next_read);
            let woke = match select(
                Box::pin(socket.recv()),
                Box::pin(tokio::time::sleep_until(deadline)),
            )
            .await
            {
                Either::Left((incoming, _)) => Some(incoming),
                Either::Right(_) => None,
            };
            let next = match woke {
                Some(Incoming::Next(payload)) => self.on_payload(&payload),
                Some(Incoming::Ping) => {
                    let _ = socket.pong().await;
                    Next::Continue
                }
                Some(other) => {
                    tracing::warn!(?other, "a Leviath run's subscription ended");
                    return Step::Lost;
                }
                None => {
                    let now = Instant::now();
                    if now >= next_ping {
                        let _ = socket.ping().await;
                        next_ping = now + timings.ping;
                    }
                    match now >= next_read {
                        true => {
                            next_read = now + timings.reread;
                            Next::Reread
                        }
                        false => Next::Continue,
                    }
                }
            };
            let step = match next {
                Next::Continue => Step::Go,
                Next::Reread => self.reread(live).await,
                Next::Complete => self.complete(live).await,
            };
            if step != Step::Go {
                return step;
            }
        }
    }

    /// Follow by reading the run on a timer, for a sidecar without
    /// subscriptions.
    async fn poll(&mut self, live: &Live) -> Step {
        let every = self.sidecar.timings().poll;
        loop {
            let step = self.reread(live).await;
            if step != Step::Go {
                return step;
            }
            tokio::time::sleep(every).await;
        }
    }

    /// Take in one `next` payload.
    fn on_payload(&mut self, payload: &Value) -> Next {
        match frame(payload) {
            Ok(frame) => {
                let mut out = Vec::new();
                let next = self.tracker.frame(&frame, &mut out);
                self.emit(out);
                next
            }
            Err(error) => {
                tracing::warn!(%error, "an unreadable frame from Leviath; reading the run");
                Next::Reread
            }
        }
    }

    /// Read the run and report what changed.
    async fn reread(&mut self, live: &Live) -> Step {
        let timeout = self.sidecar.timings().request;
        match read_run(&live.client, self.tracker.run_id(), timeout).await {
            Ok(Some(run)) => {
                let mut out = Vec::new();
                let next = self.tracker.snapshot(&run, &mut out);
                self.emit(out);
                match next {
                    Next::Complete => self.complete(live).await,
                    _ => Step::Go,
                }
            }
            Ok(None) => {
                (self.sink)(self.tracker.vanished());
                Step::Done
            }
            Err(error) => {
                tracing::warn!(%error, "could not read a Leviath run");
                Step::Lost
            }
        }
    }

    /// Read the finished run's result and send the last event.
    async fn complete(&mut self, live: &Live) -> Step {
        let timeout = self.sidecar.timings().request;
        match read_result(&live.client, self.tracker.run_id(), timeout).await {
            Ok(Some(result)) if result.status.is_terminal() => {
                (self.sink)(self.tracker.finished(&result));
                Step::Done
            }
            Ok(Some(_)) => Step::Go,
            Ok(None) => {
                (self.sink)(self.tracker.vanished());
                Step::Done
            }
            Err(error) => {
                tracing::warn!(%error, "could not read a finished Leviath run");
                Step::Lost
            }
        }
    }
}

#[cfg(test)]
#[path = "watch_tests.rs"]
mod tests;
