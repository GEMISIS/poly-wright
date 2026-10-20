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
//!   results come back on the data channel.
//! - Updates are coalesced per panel and presented at most every
//!   [`PRESENT_INTERVAL_MS`]: consecutive values on one port keep the
//!   latest, stream chunks are concatenated up to [`MAX_FLUSH_BYTES`] per
//!   flush.

use std::sync::Arc;

use crossbeam_channel::{Receiver, Sender};

use crate::compile::Compiled;
use crate::diag::Report;
use crate::engine::{ElementEvent, EngineMode, RunId, Update};
use crate::host::{
    ApprovalAnswer, ApprovalRequest, AssetReader, Clock, CommandRunner, FileSystem, Spawner,
    StateStore, TransformRunner, Watcher,
};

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
    /// A command needs the user's approval: draw the inline strip (Run once,
    /// Always allow when [`ApprovalRequest::can_remember`], Deny).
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
}

/// Where a driver delivers its events; called from the driver's thread.
pub type DriverSink = Arc<dyn Fn(DriverEvent) + Send + Sync>;

/// A message on a driver's control inbox. Public so hosts and tests can
/// name them; the [`Driver`] methods are the way to send them.
#[derive(Debug)]
pub enum Control {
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
    /// Stop everything and end the thread.
    Shutdown,
}

/// A running driver. Every method is non-blocking and safe to call from
/// the UI thread.
pub struct Driver {
    /// The control inbox.
    control: Sender<Control>,
    /// The driver thread's end of the inbox, held until the loop exists.
    _inbox: Receiver<Control>,
    /// The ports and the UI sink, for the loop.
    _parts: (Ports, DriverSink),
}

impl Driver {
    /// Start a driver for one project.
    pub fn start(ports: Ports, sink: DriverSink) -> Self {
        let (control, inbox) = crossbeam_channel::unbounded();
        Self {
            control,
            _inbox: inbox,
            _parts: (ports, sink),
        }
    }

    /// Start a panel's engine.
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

    /// Stop every engine and end the thread.
    pub fn shutdown(self) {
        self.send(Control::Shutdown);
    }

    /// Queue `message`; a driver whose thread has ended ignores it.
    fn send(&self, message: Control) {
        let _ = self.control.send(message);
    }
}
