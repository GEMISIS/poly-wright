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
//! # Restarts
//!
//! A live app's command with `restart: on_crash` whose run crashes (it
//! exited unsuccessfully and wasn't cancelled) runs again after a backoff
//! of 1, 2 then 4 s, at most 3 times in any 60 s, with
//! [`Effect::RequestRun`]'s `approved` set: the restart reuses its first
//! run's approval. A run signal, a cancel, a reload that changes the
//! command and closing the panel each forget a pending restart.
//!
//! # Live app views
//!
//! A command with `surface` asks for its session with its
//! [`Effect::RequestRun`]; the host opens it as the run spawns and reports
//! back with [`Input::Surface`]. Its first descriptor makes the run live:
//! the latest value on `size` and on each value-mode declared `ports.in` is
//! sent then ([`Effect::SurfaceSend`]), and every later value, input event
//! and `ports.in` signal as it arrives. The app's emits are checked against
//! its `ports.out` (type and schema, an issue on the command otherwise);
//! its log lines join the command's `stderr` and `output` streams, so a
//! `log` element shows them beside its process output; a session error is
//! an issue on the command. When the run ends the last descriptor is sent
//! again as `ended` and [`Effect::CloseSurface`] follows, as it does for a
//! running command when the panel closes.
//!
//! # Preview
//!
//! An engine made with [`Engine::preview`] (an unaccepted panel) reads
//! (sources, transforms, elements) but never writes files or state, runs a
//! command, or sends to the agent: those effects are not emitted, and the
//! nodes show [`NodeState::Disabled`].
//!
//! # Values, streams and storage
//!
//! - A value port's latest value is kept: it is replayed to edges a
//!   [`Input::Reload`] adds, and sampled by command params. A delivery
//!   equal (by hash) to the port's last one is dropped.
//! - `collect` gathers a stream into one value at its end (up to
//!   [`crate::payload::MAX_COLLECT`]); a stream that ends with an error
//!   (cancelled, restarted) delivers nothing.
//! - A `file` source re-reads its file when the watcher reports it and
//!   emits only when the content's hash changed, so its own sink's write
//!   echo is ignored. A `file` sink validates, pretty-prints JSON, waits
//!   [`FILE_SINK_DEBOUNCE_MS`], and writes against the base its writer
//!   saw ([`DIRTY_PORT`]); a refused write emits `conflict` with the
//!   file's current content, and the next write goes over it.
//! - A `state` sink's value reaches the `state` sources with the same key
//!   on the next round of the same input.
//!
//! # Host sources and sinks
//!
//! A host source is subscribed when it opens ([`Effect::Subscribe`]) and
//! ended like a watch; what it delivers ([`Input::Host`]) is emitted on
//! the ports it names, each checked against the source's declared ports.
//! A host sink hands every value that reaches it to the host
//! ([`Effect::HostSend`]); one whose kind has a category asks the runner
//! first, as a command of that category does, and a call still waiting
//! for the user can be cancelled. What a call returns ([`Input::HostDone`])
//! is emitted on the sink's ports; a failure or a denial is an issue on
//! the sink. A preview engine subscribes but never sends.
//!
//! # Only the user starts work
//!
//! A port only the user may send to
//! ([`crate::catalog::PortSpec::user_only`]: a dispatch, an agent message,
//! a file write, an edit or costly command's run) takes a signal only
//! while the engine handles something the user did: an
//! [`Input::Element`], or a transform's result or a host sink's answer
//! that one set off. Nor does it take one by a pipe the compiler found
//! could carry what the user didn't do ([`crate::compile::unasked`]), such
//! as a selection's `item`, which also follows an items refresh. Anything
//! else is dropped, and the sink's strip says once that the panel tried to
//! set it off on its own ([`crate::diag::Code::NotByUser`]).
//!
//! # Opening
//!
//! An `open` sink asks with [`Effect::Open`] only while the engine handles
//! something the user did: an [`Input::Element`], or a transform's result
//! when an element event ran it. In any other input (a timer, a file
//! change, a command's output, a debounced pipe) the request is dropped
//! with an issue on the sink, so a panel can't take over the view.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::Value;

use crate::compile::{Compiled, NodeKind};
use crate::diag::Diagnostic;
use crate::doc::{AgentMode, PortRef};
use crate::host::{
    Approval, Base, FileChange, HostCall, Named, OutStream, PortError, ResolvedCommand, StateKey,
    SurfaceEvent, SurfaceRequest, TransformCall, TransformError, TransformSpec, WriteError,
};
use crate::open::OpenRequest;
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
    /// A run's live view session reported something (from the
    /// [`crate::host::SurfaceSink`] its [`Effect::RequestRun`] opened).
    Surface {
        /// The run.
        run: RunId,
        /// What happened.
        event: SurfaceEvent,
    },
    /// A host source emitted, or failed ([`Effect::Subscribe`]).
    Host {
        /// The source node.
        node: String,
        /// What it emitted, or why it failed.
        result: Result<Vec<Named>, PortError>,
    },
    /// A [`Effect::HostSend`] finished: what the sink emits, or why it
    /// failed.
    HostDone {
        /// The call.
        run: RunId,
        /// What it emits, or why it failed.
        result: Result<Vec<Named>, PortError>,
    },
    /// The user cancelled a command or transform node's current run, or a
    /// host sink's calls still waiting for approval.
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
    /// Start a host source ([`crate::host::HostNodes::subscribe`]); what it
    /// emits comes as [`Input::Host`], until [`Effect::Unwatch`] ends it.
    Subscribe(HostCall),
    /// Stop a node's watch, or a host source's subscription.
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
    /// Move every state value attached to `from` so it is attached to
    /// `to` ([`crate::host::StateStore::rename`]): an attached file was
    /// renamed. Idempotent, so every panel attached to the file may ask.
    RenameState {
        /// Where the file was.
        from: ProjectPath,
        /// Where it is now.
        to: ProjectPath,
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
        /// For a command with `surface`: the live view to open
        /// ([`crate::host::SurfaceHost::open`]) when it spawns, whose
        /// variables join the environment after approval.
        surface: Option<SurfaceRequest>,
        /// Already approved: a crashed live app's restart under the
        /// approval its first run had (`restart: on_crash`). The driver
        /// spawns it without asking the runner, so it never asks again and
        /// never escalates.
        approved: bool,
    },
    /// Hand a value to a host sink ([`crate::host::HostNodes::send`]);
    /// answer with [`Input::HostDone`]. With `approval`, the runner is
    /// asked first, exactly as for a command's [`Effect::RequestRun`], and
    /// the decision fed back as [`Input::Approval`]; the call is made only
    /// once it is allowed.
    HostSend {
        /// The call, unique like a run.
        run: RunId,
        /// The sink.
        call: HostCall,
        /// What reached it, on which port.
        input: Named,
        /// What the approval strip shows, for a sink that asks first.
        approval: Option<ResolvedCommand>,
    },
    /// Cancel a run.
    CancelRun {
        /// The run.
        run: RunId,
    },
    /// Deliver a value that reached a surface command's `input`, `size` or
    /// a declared `ports.in` to its running app
    /// ([`crate::host::SurfaceHost::send`]).
    SurfaceSend {
        /// The run.
        run: RunId,
        /// The command's port.
        port: String,
        /// What arrived.
        payload: Payload,
    },
    /// End a run's live view session: the run ended, or its panel closed
    /// ([`crate::host::SurfaceHost::close`]).
    CloseSurface {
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
        /// What it asks of the agent: an ask for chat, or a change to make.
        mode: AgentMode,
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
    /// Open something (an `open` sink), checked against the targets.
    Open {
        /// The sink node.
        node: String,
        /// What to open.
        request: OpenRequest,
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
    /// A state node whose attached file was deleted: its value is kept,
    /// visible and removable, until the file comes back.
    Orphaned,
}

/// The most lines one `lines`-mode call carries.
pub const LINES_BATCH: usize = 512;

/// The most lines a `lines`-mode transform holds while a call is in
/// flight; past it the oldest are dropped, with a warning.
pub const LINES_QUEUE: usize = 8 * LINES_BATCH;

/// How long a `file` sink waits after its last value before writing.
pub const FILE_SINK_DEBOUNCE_MS: u64 = 300;

/// The most bytes one `file` sink write holds: what a `file` source reads
/// back ([`crate::payload::MAX_COLLECT`], 16 MB), so a panel never saves
/// a file it can't open again. Room for a large sprite sheet, a long WAV
/// or a scanned page; video and project archives stay with their tools.
pub const MAX_WRITE: usize = crate::payload::MAX_COLLECT;

/// The shortest `timer` period; a shorter `every_ms` is raised to it.
pub const MIN_TIMER_MS: u64 = 1000;

/// How many rounds one input may take around loops through storage (a
/// sink feeding its own source) before the engine stops it.
pub const MAX_ROUNDS: usize = 32;

/// The element port a form uses to say it has unsaved edits: while it is
/// `true`, a file sink it feeds keeps the base it last saw, so a save over
/// an outside edit is a conflict rather than a silent overwrite.
pub const DIRTY_PORT: &str = "dirty";

/// Hands out [`RunId`]s. Clones share one counter, so every engine on a
/// driver draws from it and runs are unique within the driver.
#[derive(Debug, Clone, Default)]
pub struct RunIds(Arc<AtomicU64>);

impl RunIds {
    /// A counter whose first id is 1.
    pub fn new() -> Self {
        Self::default()
    }

    /// The next id.
    pub fn next(&self) -> RunId {
        RunId(self.0.fetch_add(1, Ordering::Relaxed) + 1)
    }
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
    /// Between [`Input::Open`] and [`Input::Close`].
    open: bool,
    /// Where run ids come from.
    run_ids: RunIds,
    /// Edge indices by emitting port.
    routes: BTreeMap<PortRef, Vec<usize>>,
    /// The nodes in evaluation order (those of `compiled.order` that exist).
    ranked: Vec<String>,
    /// Each node's place in `ranked`.
    rank: BTreeMap<String, usize>,
    /// The latest value or event on every emitting port: replayed to new
    /// edges, sampled by params, and the dedup baseline.
    values: BTreeMap<PortRef, Signal>,
    /// The latest value or event delivered to every accepting port.
    inputs: BTreeMap<PortRef, Signal>,
    /// Collect buffers, debounce holds and loop guards, by edge.
    edges: BTreeMap<(PortRef, PortRef), flow::EdgeState>,
    /// `file` sources.
    files: BTreeMap<String, sources::FileState>,
    /// `timer` sources: when each next ticks, and its period.
    timers: BTreeMap<String, (u64, u64)>,
    /// Nodes with a live watch.
    watched: BTreeSet<String>,
    /// Whether the panel is on screen.
    visible: bool,
    /// Attached files that moved: declared path to where it is now.
    renamed: BTreeMap<ProjectPath, ProjectPath>,
    /// State nodes whose attached file is gone.
    orphaned: BTreeSet<String>,
    /// Transforms.
    transforms: BTreeMap<String, transforms::TransformState>,
    /// Commands.
    commands: BTreeMap<String, commands::CommandState>,
    /// `file` sinks.
    file_sinks: BTreeMap<String, sinks::FileSinkState>,
    /// Host sinks' calls not yet done.
    host_runs: BTreeMap<RunId, hosted::HostRun>,
    /// Elements that said they have unsaved edits ([`DIRTY_PORT`]).
    dirty: BTreeSet<String>,
    /// Whether the input being handled is the user's doing: an element
    /// event, or a transform's result or a host sink's answer when one ran
    /// it.
    by_user: bool,
    /// The ports only the user may send to
    /// ([`crate::catalog::PortSpec::user_only`]).
    user_only: BTreeSet<PortRef>,
    /// The edges into them that could carry what the user didn't do
    /// ([`crate::compile::unasked`]), by their ends: never delivered.
    unasked: BTreeSet<(PortRef, PortRef)>,
    /// The nodes this engine already said it stopped, so it says so once.
    stopped: BTreeSet<String>,
    /// The error strip on each node that has one.
    issues: BTreeMap<String, Diagnostic>,
    /// Each node's state, for the Pipeline drawer.
    states: BTreeMap<String, NodeState>,
    /// The timer last requested with [`Effect::SetTimer`].
    timer_at: Option<u64>,
    /// This round's deliveries, by rank.
    pending: BTreeMap<usize, Vec<(String, Signal)>>,
    /// Deliveries to nodes this round already passed: the next round's.
    later: Vec<(PortRef, Signal)>,
    /// The rank being fired.
    cursor: Option<usize>,
    /// Effects so far for this input.
    out: Vec<Effect>,
    /// Presentation changes so far for this input.
    updates: Vec<Update>,
}

impl Engine {
    /// A live engine for an accepted panel.
    pub fn new(compiled: Compiled) -> Self {
        let mut engine = Self {
            compiled,
            mode: EngineMode::Live,
            now_ms: 0,
            open: false,
            run_ids: RunIds::new(),
            routes: BTreeMap::new(),
            ranked: Vec::new(),
            rank: BTreeMap::new(),
            values: BTreeMap::new(),
            inputs: BTreeMap::new(),
            edges: BTreeMap::new(),
            files: BTreeMap::new(),
            timers: BTreeMap::new(),
            watched: BTreeSet::new(),
            visible: false,
            renamed: BTreeMap::new(),
            orphaned: BTreeSet::new(),
            transforms: BTreeMap::new(),
            commands: BTreeMap::new(),
            file_sinks: BTreeMap::new(),
            host_runs: BTreeMap::new(),
            dirty: BTreeSet::new(),
            by_user: false,
            user_only: BTreeSet::new(),
            unasked: BTreeSet::new(),
            stopped: BTreeSet::new(),
            issues: BTreeMap::new(),
            states: BTreeMap::new(),
            timer_at: None,
            pending: BTreeMap::new(),
            later: Vec::new(),
            cursor: None,
            out: Vec::new(),
            updates: Vec::new(),
        };
        engine.index();
        engine
    }

    /// A preview engine for a proposed panel.
    pub fn preview(compiled: Compiled) -> Self {
        Self {
            mode: EngineMode::Preview,
            ..Self::new(compiled)
        }
    }

    /// This engine, drawing run ids from `ids` (shared by every engine on
    /// one driver).
    pub fn with_run_ids(self, ids: RunIds) -> Self {
        Self {
            run_ids: ids,
            ..self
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

    /// Whether it is between [`Input::Open`] and [`Input::Close`].
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Everything a renderer attaching now needs: the latest value on every
    /// element port, every error strip, and every node's state.
    pub fn snapshot(&self) -> Vec<Update> {
        let ports = self
            .inputs
            .iter()
            .filter(|(to, signal)| matches!(signal, Signal::Value(_)) && self.is_element(&to.node))
            .map(|(to, signal)| Update::Port {
                node: to.node.clone(),
                port: to.port.clone(),
                signal: signal.clone(),
            });
        let issues = self.issues.iter().map(|(node, issue)| Update::Issue {
            node: node.clone(),
            issue: Some(issue.clone()),
        });
        let states = self.states.iter().map(|(node, state)| Update::State {
            node: node.clone(),
            state: state.clone(),
        });
        ports.chain(issues).chain(states).collect()
    }

    /// Apply one input; the effects to carry out, in order.
    pub fn input(&mut self, input: Input) -> Vec<Effect> {
        let known = target(&input).is_none_or(|node| self.compiled.nodes.contains_key(node));
        self.by_user = matches!(input, Input::Element(_));
        match input {
            Input::Open => self.open(),
            Input::Close => self.close(),
            Input::Tick { now_ms } => {
                self.now_ms = now_ms;
                self.tick();
            }
            Input::Reload(compiled) => self.reload(*compiled),
            _ if !self.open || !known => {}
            Input::Visible(visible) => self.set_visible(visible),
            Input::Element(event) => self.element(event),
            Input::FileRead { node, path, result } => self.file_read(&node, &path, result),
            Input::FilesListed { node, result } => self.files_listed(&node, result),
            Input::FilesChanged(changes) => self.files_changed(changes),
            Input::FileWritten { node, path, result } => self.file_written(&node, &path, result),
            Input::StateLoaded { node, result } => self.state_loaded(&node, result),
            Input::Approval { run, approval } => self.approval(run, approval),
            Input::RunFailed { run, error } => self.run_failed(run, error),
            Input::CommandChunk { run, stream, data } => self.command_chunk(run, stream, data),
            Input::CommandExit { run, exit } => self.command_exit(run, exit),
            Input::TransformReady { node, error } => self.transform_ready(&node, error),
            Input::TransformDone { run, result } => self.transform_done(run, result),
            Input::Surface { run, event } => self.surface_event(run, event),
            Input::Host { node, result } => self.host_emitted(&node, result),
            Input::HostDone { run, result } => self.host_done(run, result),
            Input::Cancel { node } => self.cancel(&node),
        }
        self.settle();
        self.by_user = false;
        self.finish()
    }

    /// The panel's id.
    fn panel(&self) -> String {
        self.compiled.doc.id.clone()
    }

    /// Whether `node` is an element.
    fn is_element(&self, node: &str) -> bool {
        matches!(
            self.compiled.nodes.get(node).map(|n| &n.kind),
            Some(NodeKind::Element { .. })
        )
    }
}

/// The node an input is addressed to, if it names one.
fn target(input: &Input) -> Option<&str> {
    match input {
        Input::FileRead { node, .. }
        | Input::FilesListed { node, .. }
        | Input::FileWritten { node, .. }
        | Input::StateLoaded { node, .. }
        | Input::TransformReady { node, .. }
        | Input::Host { node, .. }
        | Input::Cancel { node } => Some(node),
        Input::Element(event) => Some(&event.node),
        _ => None,
    }
}

mod commands;
mod flow;
mod hosted;
mod lifecycle;
mod restart;
mod sinks;
mod sources;
mod surface;
mod transforms;

#[cfg(test)]
pub(crate) mod tests;
