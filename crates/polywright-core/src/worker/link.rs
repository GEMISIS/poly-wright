//! The worker channel's two ends: the UI's [`WorkerLink`], which never
//! waits, and the worker's [`WorkerEndpoint`], split into a
//! [`CommandReceiver`] for the thread that waits on commands and an
//! [`EventSender`] any thread can share.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

use super::{Command, Event, Repaint};

/// The UI's end of the worker channel. No method ever waits.
pub struct WorkerLink {
    pub(super) commands: Sender<Command>,
    pub(super) events: Receiver<Event>,
    /// Raised once every event sender is gone: the worker stopped.
    gone: AtomicBool,
}

impl WorkerLink {
    /// Queue `command` for the worker. Returns `false` if the worker has stopped.
    pub fn send(&self, command: Command) -> bool {
        self.commands.send(command).is_ok()
    }

    /// Every event that has arrived since the last call, without waiting.
    /// Returns an empty `Vec` (which does not allocate) when nothing is pending.
    pub fn drain(&self) -> Vec<Event> {
        let mut events = Vec::new();
        loop {
            match self.events.try_recv() {
                Ok(event) => events.push(event),
                Err(TryRecvError::Empty) => return events,
                Err(TryRecvError::Disconnected) => {
                    self.gone.store(true, Ordering::Relaxed);
                    return events;
                }
            }
        }
    }

    /// Whether the worker has stopped, as the last [`WorkerLink::drain`]
    /// found: everything it sent was read, and it can send no more.
    pub fn stopped(&self) -> bool {
        self.gone.load(Ordering::Relaxed)
    }
}

/// The worker's end of the channel.
pub struct WorkerEndpoint {
    commands: Receiver<Command>,
    events: Sender<Event>,
    repaint: Repaint,
}

impl WorkerEndpoint {
    /// Wait for the next command. Returns `None` once the UI's link is gone.
    pub fn recv(&self) -> Option<Command> {
        self.commands.recv().ok()
    }

    /// The next command if one is already queued, without waiting.
    pub fn try_recv(&self) -> Option<Command> {
        self.commands.try_recv().ok()
    }

    /// Send `event` to the UI and wake it. Returns `false` if the UI has gone.
    pub fn emit(&self, event: Event) -> bool {
        let sent = self.events.send(event).is_ok();
        (self.repaint)();
        sent
    }
}

/// The worker end's command half, after [`WorkerEndpoint::split`]: owned by
/// the one thread that waits for commands.
pub struct CommandReceiver {
    commands: Receiver<Command>,
}

impl CommandReceiver {
    /// Wait for the next command. Returns `None` once the UI's link is gone.
    pub fn recv(&self) -> Option<Command> {
        self.commands.recv().ok()
    }

    /// The next command if one is already queued, without waiting.
    pub fn try_recv(&self) -> Option<Command> {
        self.commands.try_recv().ok()
    }
}

/// The worker end's event half, after [`WorkerEndpoint::split`]: cheap to
/// clone, and usable from any thread.
#[derive(Clone)]
pub struct EventSender {
    events: Sender<Event>,
    repaint: Repaint,
}

impl EventSender {
    /// Send `event` to the UI and wake it. Returns `false` if the UI has gone.
    pub fn emit(&self, event: Event) -> bool {
        let sent = self.events.send(event).is_ok();
        (self.repaint)();
        sent
    }

    /// Wake the UI with no event: something it shares with the worker
    /// changed (a live view's frame landed).
    pub fn wake(&self) {
        (self.repaint)();
    }
}

impl WorkerEndpoint {
    /// Split into a command receiver for one thread and an event sender any
    /// number of threads can share, so a worker can wait on commands without
    /// polling while other threads report events.
    pub fn split(self) -> (CommandReceiver, EventSender) {
        (
            CommandReceiver {
                commands: self.commands,
            },
            EventSender {
                events: self.events,
                repaint: self.repaint,
            },
        )
    }
}

/// Create a connected link and endpoint.
///
/// [`super::spawn_worker`] uses this for the real worker; UI tests use it to stand in
/// for the worker, reading commands from the endpoint and emitting events.
pub fn channel(repaint: Repaint) -> (WorkerLink, WorkerEndpoint) {
    let (command_tx, command_rx) = mpsc::channel();
    let (event_tx, event_rx) = mpsc::channel();
    let link = WorkerLink {
        commands: command_tx,
        events: event_rx,
        gone: AtomicBool::new(false),
    };
    let endpoint = WorkerEndpoint {
        commands: command_rx,
        events: event_tx,
        repaint,
    };
    (link, endpoint)
}
