//! The driver: one std thread per project that runs every open panel's
//! [`Engine`], carries out their effects through the host [`Ports`], and
//! reports to the UI through a [`DriverSink`].
//!
//! - Two inboxes: an unbounded control channel (open, close, element
//!   events, approvals, cancels) and a bounded data channel of
//!   [`DATA_CAPACITY`] entries (command output, file changes, finished
//!   jobs). A child process blocks on the bounded channel rather than
//!   having its output dropped.
//! - Blocking port calls run as jobs on the host's [`Spawner`]; their
//!   results come back on the data channel. `builtin` transforms are
//!   prepared by the core ([`crate::builtins::prepare`]), the rest by the
//!   host's [`TransformRunner`].
//! - Updates are coalesced per panel and presented at most every
//!   [`PRESENT_INTERVAL_MS`]: consecutive values on one port keep the
//!   latest, stream chunks are concatenated up to [`MAX_FLUSH_BYTES`] per
//!   port per flush (the rest waits for the next flush; nothing is
//!   dropped).
//! - Every engine's runs draw from one [`crate::engine::RunIds`], so a
//!   [`RunId`] is unique within the driver.
//!
//! # Time
//!
//! The driver reads the host's [`Clock`] and sleeps until the earliest
//! timer or presentation that is due. A host whose clock can jump (a test's
//! fake clock) calls [`Driver::wake`] after moving it.

mod present;
mod run;

use std::sync::Arc;
use std::thread::JoinHandle;

use crossbeam_channel::Sender;

use crate::compile::Compiled;
use crate::diag::Report;
use crate::doc::AgentMode;
use crate::engine::{ElementEvent, EngineMode, RunId, Update};
use crate::host::{
    ApprovalAnswer, ApprovalRequest, AssetReader, Clock, CommandRunner, FileSystem, HostNodes,
    Spawner, StateStore, SurfaceHost, TransformRunner, Watcher,
};
use crate::open::OpenRequest;
use crate::payload::Payload;

#[cfg(doc)]
use crate::engine::Engine;

/// How many entries the data inbox holds before senders block.
pub const DATA_CAPACITY: usize = 1024;

/// The least time between two presentations of one panel's updates.
pub const PRESENT_INTERVAL_MS: u64 = 16;

/// The most stream bytes one port gets per presentation.
pub const MAX_FLUSH_BYTES: usize = 256 * 1024;

/// Every host port a driver needs.
#[derive(Clone)]
pub struct Ports {
    /// Project files.
    pub fs: Arc<dyn FileSystem>,
    /// File change notifications.
    pub watcher: Arc<dyn Watcher>,
    /// Commands, under the autonomy rules.
    pub runner: Arc<dyn CommandRunner>,
    /// Persistent state.
    pub state: Arc<dyn StateStore>,
    /// Time.
    pub clock: Arc<dyn Clock>,
    /// JS and wasm transforms.
    pub transforms: Arc<dyn TransformRunner>,
    /// Worker threads for blocking calls.
    pub spawner: Arc<dyn Spawner>,
    /// Panels' own assets.
    pub assets: Arc<dyn AssetReader>,
    /// Live app views.
    pub surfaces: Arc<dyn SurfaceHost>,
    /// The sources and sinks the host adds ([`crate::host::NoHostNodes`]
    /// for a host that adds none).
    pub host: Arc<dyn HostNodes>,
}

/// What a driver reports to the UI.
#[derive(Debug, Clone, PartialEq)]
pub enum DriverEvent {
    /// A panel's coalesced presentation changes.
    Updates {
        /// The panel.
        panel: String,
        /// The changes, in order.
        updates: Vec<Update>,
    },
    /// A command, or a host sink that asks first, needs the user's
    /// approval: draw the inline strip (Run once, Always allow when
    /// [`ApprovalRequest::can_remember`], Deny).
    Approval {
        /// The panel.
        panel: String,
        /// The request.
        request: ApprovalRequest,
    },
    /// An approval request is no longer pending (answered or cancelled).
    ApprovalClosed {
        /// The panel.
        panel: String,
        /// The run.
        run: RunId,
    },
    /// Diagnostics found while running a panel.
    Diagnostics {
        /// The panel.
        panel: String,
        /// What was found.
        report: Report,
    },
    /// An `agent` sink sent a message: post it to the project's agent.
    Agent {
        /// The panel.
        panel: String,
        /// The sink node.
        node: String,
        /// What it asks: [`AgentMode::Ask`], a message for chat, or
        /// [`AgentMode::Change`], a change to make to the project that
        /// `message` describes.
        mode: AgentMode,
        /// The message.
        message: Payload,
    },
    /// A `notify` sink fired: show a desktop notification.
    Notify {
        /// The panel.
        panel: String,
        /// The sink node.
        node: String,
        /// The title.
        title: String,
        /// The body.
        body: String,
    },
    /// An `open` sink fired in answer to the user: open what it names.
    Open {
        /// The panel.
        panel: String,
        /// The sink node.
        node: String,
        /// What to open, checked against the catalog's targets.
        request: OpenRequest,
    },
}

/// Where a driver delivers its events; called from the driver's thread.
pub type DriverSink = Arc<dyn Fn(DriverEvent) + Send + Sync>;

/// A message on a driver's control inbox.
#[derive(Debug)]
enum Control {
    /// Start a panel's engine.
    Open {
        /// The panel.
        panel: String,
        /// Its graph.
        compiled: Box<Compiled>,
        /// Live or preview.
        mode: EngineMode,
    },
    /// Replace a panel's graph, keeping state.
    Reload {
        /// The panel.
        panel: String,
        /// Its new graph.
        compiled: Box<Compiled>,
    },
    /// Stop a panel's engine.
    Close(String),
    /// A panel became visible or hidden.
    Visible(String, bool),
    /// An element emitted.
    Element(String, ElementEvent),
    /// The user answered an approval.
    Approve(String, RunId, ApprovalAnswer),
    /// The user cancelled a node's run.
    Cancel(String, String),
    /// Send a panel's whole current state as one [`DriverEvent::Updates`].
    Replay(String),
    /// The clock may have moved: check timers and presentations.
    Wake,
    /// Stop everything and end the thread.
    Shutdown,
}

/// A running driver. Every method is non-blocking and safe to call from
/// the UI thread. Dropping it stops the thread too.
pub struct Driver {
    /// The control inbox.
    control: Sender<Control>,
    /// The driver's thread.
    thread: JoinHandle<()>,
}

impl Driver {
    /// Start a driver for one project.
    pub fn start(ports: Ports, sink: DriverSink) -> Self {
        let (control, inbox) = crossbeam_channel::unbounded();
        let worker = run::Loop::new(ports, sink, inbox);
        let thread = std::thread::Builder::new()
            .name("pipeui-driver".to_owned())
            .spawn(move || worker.run())
            .expect("the OS starts the driver's thread");
        Self { control, thread }
    }

    /// Start a panel's engine (replacing one already open under `panel`).
    pub fn open(&self, panel: &str, compiled: Compiled, mode: EngineMode) {
        self.send(Control::Open {
            panel: panel.to_owned(),
            compiled: Box::new(compiled),
            mode,
        });
    }

    /// Replace a panel's graph after its document changed.
    pub fn reload(&self, panel: &str, compiled: Compiled) {
        self.send(Control::Reload {
            panel: panel.to_owned(),
            compiled: Box::new(compiled),
        });
    }

    /// Stop a panel's engine.
    pub fn close(&self, panel: &str) {
        self.send(Control::Close(panel.to_owned()));
    }

    /// Tell a panel whether it is on screen.
    pub fn visible(&self, panel: &str, visible: bool) {
        self.send(Control::Visible(panel.to_owned(), visible));
    }

    /// Deliver an element's signal.
    pub fn element(&self, panel: &str, event: ElementEvent) {
        self.send(Control::Element(panel.to_owned(), event));
    }

    /// Deliver the user's answer to an approval request.
    pub fn approve(&self, panel: &str, run: RunId, answer: ApprovalAnswer) {
        self.send(Control::Approve(panel.to_owned(), run, answer));
    }

    /// Cancel a command or transform node's current run.
    pub fn cancel(&self, panel: &str, node: &str) {
        self.send(Control::Cancel(panel.to_owned(), node.to_owned()));
    }

    /// Ask for a panel's whole current state (every element port's latest
    /// value, every error strip and node state), for a renderer attaching
    /// late.
    pub fn replay(&self, panel: &str) {
        self.send(Control::Replay(panel.to_owned()));
    }

    /// Re-check timers and presentations now: the clock moved.
    pub fn wake(&self) {
        self.send(Control::Wake);
    }

    /// Stop every engine and end the thread; join the handle to wait for it.
    pub fn shutdown(self) -> JoinHandle<()> {
        self.send(Control::Shutdown);
        self.thread
    }

    /// Queue `message`; a driver whose thread has ended ignores it.
    fn send(&self, message: Control) {
        let _ = self.control.send(message);
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests;
