//! Following one task's run until it ends.
//!
//! Over the `runEvents` subscription when the sidecar serves it, otherwise by
//! reading the run once a second. The watcher keeps the number of the last
//! frame it read and the server that numbered it, and a new subscription
//! resumes from there: the server replays the frames it kept since, so a
//! blip loses none. When it cannot (another server process, or frames older
//! than it keeps) it says so with an `EventsDroppedEvent`, and the watcher
//! reads again what frames would have told it: the tool each live run is in
//! ([`crate::agent_reads`]), as it does once when it starts. The run itself
//! is read again whenever something may have been missed: after every
//! (re)connect, on `EventsDroppedEvent` and `DaemonLinkChangedEvent`, and on
//! a slow timer. When the sidecar dies the watcher waits for its restart and
//! picks up where the run is.
//!
//! When the subscription will not open, or is lost, while the sidecar is up,
//! the run is read on the poll timer until the next try at the subscription,
//! the tries backing off. After [`STREAM_FAILURES`] failures in a row the task
//! says so ([`crate::events::STREAM_LOST`]) until a subscription opens again.
//!
//! The task's tree of agents ([`crate::agents`]) is read whole when the
//! watcher starts, every [`crate::Timings::agents`] while it follows, and
//! once more as the run ends; the frames move it in between. After each
//! read, the work item of any worker not seen yet names its row. It goes to the
//! sink as a [`TaskEvent::Agents`] when it changed, at most once per
//! [`crate::Timings::agents_flush`], and always just before the task's last
//! event. A tree that cannot be read is tried again on the next tick; it
//! never stops the task being followed.

use std::sync::Arc;
use std::time::Duration;

use futures_util::future::{Either, select};
use polywright_backend::{TaskEvent, TaskSink};
use polywright_core::TaskId;
use polywright_core::task::TaskStatus;
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::agent_reads::{MAX_READS, last_tools, placements};
use crate::agents::fetch;
use crate::askers::Askers;
use crate::events::{Next, Tracker};
use crate::gql::{Client, Endpoint, GqlError, decode, read_response};
use crate::inputs::{events_variables, running_below};
use crate::ops::{
    EVENTS, EventData, Frame, RESULT, RUN, ResultData, Resume, RunData, RunResult, frame_seq,
};
use crate::preflight::describe;
use crate::sidecar::{Live, Phase, Sidecar, backoff};
use crate::ws::{Incoming, Socket};

/// How many failures of the event stream in a row before the task says it
/// is lost.
pub const STREAM_FAILURES: u32 = 5;

/// A live subscription, and where its stream starts.
pub struct Stream {
    /// The socket that carries it.
    pub socket: Socket,
    /// The opening frame's number, and the server that numbered it.
    pub opened: Resume,
}

/// Open a socket subscribed to `task`'s runs and the runs below them, and
/// wait for the opening frame, which says the subscription is live. `run` is
/// the task's run, once Leviath has named it; `resume`, where an earlier
/// stream got to, replays the frames since.
pub async fn open(
    endpoint: &Endpoint,
    task: &TaskId,
    run: Option<&str>,
    resume: Option<&Resume>,
    timeout: Duration,
) -> Result<Stream, String> {
    let mut socket = Socket::connect(endpoint, timeout).await?;
    let variables = events_variables(task, run, resume);
    // A write that fails here shows as the wait below failing.
    let _ = socket.subscribe(EVENTS, variables).await;
    let opened = tokio::time::timeout(timeout, opened(&mut socket))
        .await
        .map_err(|_| "the subscription did not open in time".to_string())??;
    Ok(Stream { socket, opened })
}

/// Read until the opening frame, and say where its stream starts.
async fn opened(socket: &mut Socket) -> Result<Resume, String> {
    loop {
        match socket.recv().await {
            Incoming::Next(payload) => {
                if let Ok(Frame::SubscriptionOpenedEvent {
                    seq,
                    server_instance,
                }) = frame(&payload)
                {
                    return Ok(Resume {
                        seq,
                        server_instance,
                    });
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

/// The frame in a `next` payload: [`GqlError::Graphql`] when Leviath
/// answered the event with an error, any other error when the payload is
/// not a frame PolyWright can read.
pub fn frame(payload: &Value) -> Result<Frame, GqlError> {
    let data = read_response(payload.to_string().as_bytes())?;
    decode::<EventData>(data).map(|data| data.run_events)
}

/// The run as it stands, `None` when Leviath has no such run, with the runs
/// below it still going.
pub async fn read_run(
    client: &Client,
    run_id: &str,
    timeout: Duration,
) -> Result<RunData, GqlError> {
    let variables = json!({ "id": run_id, "below": running_below(run_id) });
    let data = client.request(RUN, variables, timeout).await?;
    decode::<RunData>(data)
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
    /// The subscription would not open, or ended; the sidecar may be up.
    Stream,
}

/// What the watcher's warning says of a `next` payload that gave no frame.
///
/// An event Leviath answered with an error is not a frame that could not
/// be read, so the two say what they are: in the live run of 2026-11-11 six
/// watchers logged a `REQUEST_TIMEOUT` as an unreadable frame at once. With
/// a `lev` at or after Leviath #1106 that code means one event took longer
/// than the limit to resolve; with an older one it is the subscription's
/// age (any event that had to wait once the subscription was 30 s old).
/// PolyWright does not check today which of the two it runs.
fn lost_frame_words(error: &GqlError) -> &'static str {
    match error {
        GqlError::Graphql { .. } => "Leviath answered an event with an error; reading the run",
        _ => "an unreadable frame from Leviath; reading the run",
    }
}

/// Follows one task's run and reports it on the task's sink.
pub struct Watcher {
    sidecar: Arc<Sidecar>,
    sink: TaskSink,
    tracker: Tracker,
    /// Failures of the event stream since a subscription last opened.
    failures: u32,
    /// When the task's tree of agents is read next.
    next_tree: Instant,
    /// The earliest the tree may be sent next.
    next_flush: Instant,
    /// Where the stream got to, for the next subscription to resume from.
    resume: Option<Resume>,
    /// Whether frames were lost that no replay brings back, so the tool
    /// each live run is in is read on the next read of the tree.
    resync: bool,
}

impl Watcher {
    /// A watcher for `task`, running as `run_id`, reporting on `sink`.
    pub fn new(sidecar: Arc<Sidecar>, sink: TaskSink, task: TaskId, run_id: String) -> Self {
        Self {
            sidecar,
            sink,
            tracker: Tracker::new(task, run_id),
            failures: 0,
            next_tree: Instant::now(),
            next_flush: Instant::now(),
            resume: None,
            // Started, or started again: what any frame said before is lost.
            resync: true,
        }
    }

    /// The run that asked each open question this watcher reported for a
    /// sub-agent, as its tracker keeps it while it follows.
    pub fn askers(&self) -> Askers {
        self.tracker.askers()
    }

    /// Follow the run until it ends or the window closes. `socket` is the
    /// subscription opened before the run was spawned, when there is one.
    pub async fn run(mut self, mut socket: Option<Stream>) {
        let reconnect = self.sidecar.timings().reconnect;
        while let Some(live) = self.wait_live().await {
            let step = match live.client.endpoint().subscriptions {
                true => self.subscribed(&live, socket.take()).await,
                false => self.poll(&live, None).await,
            };
            if step == Step::Done {
                return;
            }
            tokio::time::sleep(reconnect).await;
        }
    }

    /// Follow over subscriptions, reading the run on a timer whenever one
    /// will not open or is lost, until the run ends or the sidecar is lost.
    async fn subscribed(&mut self, live: &Live, mut socket: Option<Stream>) -> Step {
        loop {
            let step = self.follow(live, socket.take()).await;
            if step != Step::Stream {
                return step;
            }
            self.failures = self.failures.saturating_add(1);
            if self.failures >= STREAM_FAILURES {
                self.tracker.set_stream_lost(true);
            }
            let timings = self.sidecar.timings();
            let until = Instant::now() + backoff(timings, self.failures);
            let step = self.poll(live, Some(until)).await;
            if step != Step::Go {
                return step;
            }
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
    async fn follow(&mut self, live: &Live, stream: Option<Stream>) -> Step {
        let timings = self.sidecar.timings().clone();
        let stream = match stream {
            Some(stream) => stream,
            None => match self.subscribe(live, timings.ws).await {
                Ok(stream) => stream,
                Err(error) => {
                    tracing::warn!(%error, "could not subscribe to a Leviath run");
                    return Step::Stream;
                }
            },
        };
        let mut socket = stream.socket;
        self.opened(stream.opened);
        self.failures = 0;
        self.tracker.set_stream_lost(false);
        let step = self.reread(live).await;
        if step != Step::Go {
            return step;
        }
        self.tick(live).await;
        let mut next_ping = Instant::now() + timings.ping;
        let mut next_read = Instant::now() + timings.reread;
        loop {
            let deadline = next_ping.min(next_read).min(self.agents_due());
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
                    return Step::Stream;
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
            self.tick(live).await;
        }
    }

    /// Subscribe again to the task's runs, the runs already below its own
    /// included, resuming where the last stream got to.
    async fn subscribe(&self, live: &Live, timeout: Duration) -> Result<Stream, String> {
        let (task, run) = (self.tracker.task(), Some(self.tracker.run_id()));
        let resume = self.resume.as_ref();
        open(live.client.endpoint(), task, run, resume, timeout).await
    }

    /// Take in where a new stream starts. One served by another process
    /// than the last cannot take up where it left off: what it missed is
    /// read again. (Frames too old to replay are announced by a frame.)
    fn opened(&mut self, opened: Resume) {
        self.tracker.reconnected();
        let last = self.resume.as_ref();
        if last.is_some_and(|last| last.server_instance != opened.server_instance) {
            self.resynced();
        }
        self.resume = Some(opened);
    }

    /// Frames were lost for good: read the tool each live run is in, with
    /// the tree, at once.
    fn resynced(&mut self) {
        self.resync = true;
        self.next_tree = Instant::now();
    }

    /// Follow by reading the run on a timer: for good, for a sidecar without
    /// subscriptions, or until `until`, while a subscription is lost. `Go`
    /// once `until` has passed.
    async fn poll(&mut self, live: &Live, until: Option<Instant>) -> Step {
        let every = self.sidecar.timings().poll;
        loop {
            let step = self.reread(live).await;
            if step == Step::Go {
                self.tick(live).await;
            }
            let over = until.is_some_and(|until| Instant::now() >= until);
            if step != Step::Go || over {
                return step;
            }
            tokio::time::sleep(every).await;
        }
    }

    /// Take in one `next` payload, noting how far the stream got.
    fn on_payload(&mut self, payload: &Value) -> Next {
        let seq = payload.get("data").and_then(frame_seq);
        if let (Some(seq), Some(resume)) = (seq, self.resume.as_mut()) {
            resume.seq = resume.seq.max(seq);
        }
        match frame(payload) {
            Ok(frame) => {
                if let Frame::EventsDroppedEvent { .. } = frame {
                    self.resynced();
                }
                let mut out = Vec::new();
                let next = self.tracker.frame(&frame, &mut out);
                self.emit(out);
                next
            }
            // Either way the frame is lost for good: the payload has no
            // usable `data`, so how far the stream got does not move and no
            // replay brings it back. Reading the run makes good the run's
            // own state, and only it; resyncing reads the tree and the tool
            // each live run is in at once, which a lost tool frame leaves
            // stale. The two read different things, so neither repeats the
            // other.
            Err(error) => {
                let words = lost_frame_words(&error);
                tracing::warn!(%error, "{words}");
                self.resynced();
                Next::Reread
            }
        }
    }

    /// Read the run and report what changed.
    async fn reread(&mut self, live: &Live) -> Step {
        let timeout = self.sidecar.timings().request;
        match read_run(&live.client, self.tracker.run_id(), timeout).await {
            Ok(RunData {
                run: Some(run),
                below,
            }) => {
                let mut out = Vec::new();
                let next = self.tracker.snapshot(&run, below.as_ref(), &mut out);
                self.emit(out);
                match next {
                    Next::Complete => self.complete(live).await,
                    _ => Step::Go,
                }
            }
            Ok(RunData { run: None, .. }) => {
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
                self.read_tree(live).await;
                let finished = self.tracker.finished(&result);
                self.flush(true);
                (self.sink)(finished);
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

    /// When the tree next needs the watcher: to be read, or to be sent.
    fn agents_due(&mut self) -> Instant {
        match self.tracker.agents().dirty() {
            true => self.next_tree.min(self.next_flush),
            false => self.next_tree,
        }
    }

    /// Read the tree when it is due, and send it when it changed and may
    /// be sent.
    async fn tick(&mut self, live: &Live) {
        if Instant::now() >= self.next_tree {
            self.read_tree(live).await;
        }
        self.flush(false);
    }

    /// Read the task's tree of agents whole, and take it in.
    async fn read_tree(&mut self, live: &Live) {
        let timings = self.sidecar.timings();
        let request = timings.request;
        self.next_tree = Instant::now() + timings.agents;
        let root = self.tracker.run_id().to_string();
        match fetch(&live.client, &root, request).await {
            Ok(fetched) => {
                let mut out = Vec::new();
                self.tracker.fetched(&fetched, &mut out);
                self.emit(out);
            }
            Err(error) => tracing::warn!(%error, "could not read a Leviath run's agents"),
        }
        self.read_placements(live, request).await;
        if self.resync {
            self.read_last_tools(live, request).await;
        }
    }

    /// Read the work item of each worker in the tree whose spec is not read
    /// yet, the first [`MAX_READS`] of them. A worker asked about is never
    /// asked again, listed or not: its spec does not change.
    async fn read_placements(&mut self, live: &Live, timeout: Duration) {
        let unplaced = self.tracker.agents().unplaced();
        if unplaced.is_empty() {
            return;
        }
        let found = match placements(&live.client, &unplaced, timeout).await {
            Ok(found) => found,
            Err(error) => {
                tracing::warn!(%error, "could not read what Leviath's workers work on");
                return;
            }
        };
        let book = self.tracker.agents();
        for run in unplaced.iter().take(MAX_READS) {
            let item = found.iter().find(|(id, _)| id == run);
            book.place(run, item.and_then(|(_, item)| item.as_deref()));
        }
    }

    /// Read the tool each live run whose tool is not known called last, the
    /// first [`MAX_READS`] of them, once after frames were lost.
    async fn read_last_tools(&mut self, live: &Live, timeout: Duration) {
        let toolless = self.tracker.agents().toolless();
        let found = match toolless.is_empty() {
            true => Vec::new(),
            false => match last_tools(&live.client, &toolless, timeout).await {
                Ok(found) => found,
                Err(error) => {
                    tracing::warn!(%error, "could not read the tools Leviath's runs are in");
                    return;
                }
            },
        };
        self.resync = false;
        let mut out = Vec::new();
        self.tracker.last_tools(&found, &mut out);
        self.emit(out);
    }

    /// Send the tree when it changed, and either `now` says to or it has
    /// not been sent within [`crate::Timings::agents_flush`].
    fn flush(&mut self, now: bool) {
        let due = now || Instant::now() >= self.next_flush;
        if !(self.tracker.agents().dirty() && due) {
            return;
        }
        self.next_flush = Instant::now() + self.sidecar.timings().agents_flush;
        let tree = self.tracker.agents().take();
        let task = self.tracker.task().clone();
        (self.sink)(TaskEvent::Agents { task, tree });
    }
}

#[cfg(test)]
#[path = "watch_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "sub_agents_tests.rs"]
mod sub_agents_tests;

#[cfg(test)]
#[path = "resume_tests.rs"]
mod resume_tests;
