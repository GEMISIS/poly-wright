//! The sans-IO engine: one panel's graph, driven by [`Input`]s, answering
//! with [`Effect`]s. Deterministic: the same inputs give the same effects.
//!
//! # Time
//!
//! The engine reads no clock. The driver sends [`Input::Tick`] with the
//! clock's `now_ms` before each batch of inputs and when a timer it set
//! with [`Effect::SetTimer`] is due; every input after it happens at that
//! time (debounce, `min_interval_ms`, timers).
//!
//! # Ticks
//!
//! Each input is evaluated in [`crate::compile::Compiled::order`] with no
//! glitches: a node fires at most once per input and sees consistent
//! inputs. Values are deduplicated by [`crate::payload::Payload::hash`].
//!
//! # Commands
//!
//! A command that fires becomes [`Effect::RequestRun`]. The driver asks
//! [`crate::host::CommandRunner::approve`]: on `Allow` it spawns at once;
//! on `Ask` it surfaces the request and spawns when the user grants it; in
//! every case it feeds [`Input::Approval`] back (`Ask` = waiting, `Allow` =
//! started, `Deny` = refused) so the command's `state` port is right.
//!
//! # Preview
//!
//! An engine made with [`Engine::preview`] (an unaccepted panel) reads
//! (sources, transforms, elements) but never writes files or state, runs a
//! command, or sends to the agent: those effects are not emitted, and the
//! nodes show [`NodeState::Disabled`].

use std::sync::Arc;

use serde_json::Value;

use crate::compile::Compiled;
use crate::diag::Diagnostic;
use crate::host::{
    Approval, Base, FileChange, Named, OutStream, PortError, ResolvedCommand, StateKey,
    TransformCall, TransformError, TransformSpec, WriteError,
};
use crate::path::ProjectPath;
use crate::payload::{ContentHash, Payload, Signal};
use crate::wellknown::{Exit, FileRef};

/// One command or transform invocation, unique within a driver.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RunId(pub u64);

/// Whether an engine may change anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EngineMode {
    /// An accepted panel: everything runs.
    #[default]
    Live,
    /// A proposed panel: reads only; sinks and commands are off.
    Preview,
}

/// A signal from an element the user interacted with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElementEvent {
    /// The element's id.
    pub node: String,
    /// The port it emitted on (`click`, `value`, `submit`...).
    pub port: String,
    /// What it emitted.
    pub signal: Payload,
}

/// Everything that can happen to an engine.
#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    /// Start: read sources, watch files, load state, prepare transforms.
    Open,
    /// Stop: cancel runs, drop watches.
    Close,
    /// The current time; see the module docs.
    Tick {
        /// The clock's monotonic milliseconds.
        now_ms: u64,
    },
    /// The panel became visible or hidden (the `panel` source's `visible`).
    Visible(bool),
    /// An element emitted.
    Element(ElementEvent),
    /// A [`Effect::ReadFile`] finished: the bytes, `None` when missing.
    FileRead {
        /// The source node that asked.
        node: String,
        /// The file.
        path: ProjectPath,
        /// What was read.
        result: Result<Option<Arc<[u8]>>, PortError>,
    },
    /// A [`Effect::ListFiles`] finished.
    FilesListed {
        /// The source node that asked.
        node: String,
        /// The files.
        result: Result<Vec<FileRef>, PortError>,
    },
    /// Watched files changed.
    FilesChanged(Vec<FileChange>),
    /// A [`Effect::WriteFile`] finished: the new content's hash.
    FileWritten {
        /// The sink node that asked.
        node: String,
        /// The file.
        path: ProjectPath,
        /// What happened.
        result: Result<ContentHash, WriteError>,
    },
    /// A [`Effect::LoadState`] finished.
    StateLoaded {
        /// The node that asked.
        node: String,
        /// The value, `None` when nothing is stored.
        result: Result<Option<Value>, PortError>,
    },
    /// The runner's (or user's) decision on a [`Effect::RequestRun`].
    Approval {
        /// The run.
        run: RunId,
        /// The decision.
        approval: Approval,
    },
    /// A spawn failed before the process started.
    RunFailed {
        /// The run.
        run: RunId,
        /// Why.
        error: PortError,
    },
    /// Output from a running command.
    CommandChunk {
        /// The run.
        run: RunId,
        /// Which stream.
        stream: OutStream,
        /// The bytes.
        data: Arc<[u8]>,
    },
    /// A command ended.
    CommandExit {
        /// The run.
        run: RunId,
        /// How.
        exit: Exit,
    },
    /// A transform was prepared, or failed to be (`None` on success).
    TransformReady {
        /// The transform node.
        node: String,
        /// The failure, if any.
        error: Option<TransformError>,
    },
    /// A [`Effect::RunTransform`] finished.
    TransformDone {
        /// The invocation.
        run: RunId,
        /// The outputs, or why not.
        result: Result<Vec<Named>, TransformError>,
    },
    /// The user cancelled a command or transform node's current run.
    Cancel {
        /// The node.
        node: String,
    },
    /// The document changed: diff by id, keep cached values and element
    /// state for nodes that remain.
    Reload(Box<Compiled>),
}

/// Everything an engine asks its host to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Read a file for a `file` source; answer with [`Input::FileRead`].
    ReadFile {
        /// The source node.
        node: String,
        /// The file.
        path: ProjectPath,
    },
    /// List files for a `files` source; answer with [`Input::FilesListed`].
    ListFiles {
        /// The source node.
        node: String,
        /// The globs.
        globs: Vec<String>,
    },
    /// Start watching for a node; changes come as [`Input::FilesChanged`].
    Watch {
        /// The node the watch belongs to.
        node: String,
        /// Paths or globs.
        globs: Vec<String>,
    },
    /// Stop a node's watch.
    Unwatch {
        /// The node.
        node: String,
    },
    /// Write a file for a `file` sink; answer with [`Input::FileWritten`].
    WriteFile {
        /// The sink node.
        node: String,
        /// The file.
        path: ProjectPath,
        /// The content.
        data: Arc<[u8]>,
        /// What must be on disk for the write to go ahead.
        base: Base,
    },
    /// Load state; answer with [`Input::StateLoaded`].
    LoadState {
        /// The node.
        node: String,
        /// The key.
        key: StateKey,
    },
    /// Store state (the host debounces).
    SaveState {
        /// The key.
        key: StateKey,
        /// The value.
        value: Value,
    },
    /// Approve and spawn a command; see the module docs.
    RequestRun {
        /// The run.
        run: RunId,
        /// What to run.
        command: ResolvedCommand,
    },
    /// Cancel a run.
    CancelRun {
        /// The run.
        run: RunId,
    },
    /// Prepare a transform node (at open and on reload); answer with
    /// [`Input::TransformReady`].
    PrepareTransform(TransformSpec),
    /// Drop a prepared transform (removed on reload, or close).
    DropTransform {
        /// The node.
        node: String,
    },
    /// Invoke a prepared transform; answer with [`Input::TransformDone`].
    RunTransform {
        /// The invocation.
        run: RunId,
        /// The transform node.
        node: String,
        /// The inputs.
        call: TransformCall,
    },
    /// Send [`Input::Tick`] at this time (replaces any earlier request).
    SetTimer {
        /// The clock's monotonic milliseconds.
        at_ms: u64,
    },
    /// Show these changes; the driver coalesces them for the UI.
    Present(Vec<Update>),
    /// Send a message to the agent (an `agent` sink).
    Agent {
        /// The sink node.
        node: String,
        /// The message.
        message: Payload,
    },
    /// Show a desktop notification (a `notify` sink).
    Notify {
        /// The sink node.
        node: String,
        /// The title.
        title: String,
        /// The body.
        body: String,
    },
    /// A diagnostic found while running (also shown as an element issue).
    Diagnostic(Diagnostic),
}

/// One presentation change for the renderer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    /// A signal delivered to an element's accepted port: a new value
    /// (replace), a stream chunk (append) or end, or an event (act: `play`,
    /// `clear`).
    Port {
        /// The element's id.
        node: String,
        /// The accepted port.
        port: String,
        /// What arrived.
        signal: Signal,
    },
    /// Set (`Some`) or clear (`None`) the inline error strip on a node; for
    /// a non-element node the strip shows on the elements it feeds.
    Issue {
        /// The node.
        node: String,
        /// The problem.
        issue: Option<Diagnostic>,
    },
    /// A node's state changed, for the Pipeline drawer.
    State {
        /// The node.
        node: String,
        /// Its state.
        state: NodeState,
    },
}

/// What a node is doing, for the Pipeline drawer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeState {
    /// Waiting for inputs.
    Idle,
    /// Has inputs but is waiting (debounce, min interval, a missing input).
    Waiting,
    /// Waiting for the user to approve a run.
    AwaitingApproval(RunId),
    /// Running.
    Running(RunId),
    /// Its last run or read succeeded.
    Ok,
    /// Its last run or read failed.
    Failed(String),
    /// Off: a preview engine's sink or command.
    Disabled,
}

/// One panel's running graph.
#[derive(Debug, Clone)]
pub struct Engine {
    /// The graph.
    compiled: Compiled,
    /// Live or preview.
    mode: EngineMode,
    /// The time of the last [`Input::Tick`].
    now_ms: u64,
}

impl Engine {
    /// A live engine for an accepted panel.
    pub fn new(compiled: Compiled) -> Self {
        Self {
            compiled,
            mode: EngineMode::Live,
            now_ms: 0,
        }
    }

    /// A preview engine for a proposed panel.
    pub fn preview(compiled: Compiled) -> Self {
        Self {
            mode: EngineMode::Preview,
            ..Self::new(compiled)
        }
    }

    /// Live or preview.
    pub fn mode(&self) -> EngineMode {
        self.mode
    }

    /// The graph it runs.
    pub fn compiled(&self) -> &Compiled {
        &self.compiled
    }

    /// The time of the last tick.
    pub fn now_ms(&self) -> u64 {
        self.now_ms
    }

    /// Apply one input; the effects to carry out, in order.
    pub fn input(&mut self, input: Input) -> Vec<Effect> {
        if let Input::Tick { now_ms } = input {
            self.now_ms = now_ms;
        }
        Vec::new()
    }
}
