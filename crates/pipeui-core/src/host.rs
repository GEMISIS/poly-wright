//! The host ports: everything the engine's effects need from the outside
//! world, as object-safe traits a host implements (PolyWright over its
//! fenced file access, `notify`, `process::command` and autonomy policy; a
//! standalone host over `std-ports`; tests over `test-support` fakes).
//!
//! Every trait is `Send + Sync` and is called from the driver's thread or a
//! job it hands to the [`Spawner`]. Blocking calls (`read`, `write`,
//! `spawn`, `prepare`, `run`, a surface's `open`) are made only inside
//! spawned jobs, never on the driver's own loop.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::doc::{DeclaredPorts, SurfaceOptions, Transform as TransformDef};
use crate::engine::RunId;
use crate::path::ProjectPath;
use crate::payload::{ContentHash, Payload};
use crate::wellknown::{Cursor, Exit, FileRef, SurfaceDescriptor};

// ── Errors ───────────────────────────────────────────────────────────────────

/// What kind of failure a port reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortErrorKind {
    /// Nothing is there.
    NotFound,
    /// The host's fence or policy refused it.
    Denied,
    /// The OS failed.
    Io,
    /// The host doesn't support it (a web surface on Linux).
    Unsupported,
    /// The port has shut down.
    Closed,
    /// The request was malformed (a bad glob).
    Invalid,
}

/// A port's failure, with a message for the element's error strip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortError {
    /// What kind of failure.
    pub kind: PortErrorKind,
    /// What happened, as one sentence.
    pub message: String,
}

impl PortError {
    /// A failure of `kind`.
    pub fn new(kind: PortErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}

impl fmt::Display for PortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for PortError {}

// ── Files ────────────────────────────────────────────────────────────────────

/// What a write expects to find on disk, for conflict detection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Base {
    /// Write whatever is there (or isn't).
    Any,
    /// The file must not exist yet (a file sink with `create: true` writing
    /// a file its source saw missing).
    Absent,
    /// The file's content must still hash to this.
    Hash(ContentHash),
}

/// Why a write didn't happen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteError {
    /// The file changed since the base was read; `current` is its hash now,
    /// `None` when it is gone. Nothing was written.
    Conflict {
        /// The file's hash now.
        current: Option<ContentHash>,
    },
    /// The port failed.
    Port(PortError),
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Conflict { .. } => {
                f.write_str("the file changed on disk since it was read; nothing was written")
            }
            Self::Port(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for WriteError {}

/// Project files, fenced by the host: reads only from declared sources,
/// writes only to declared file sinks, never into `.git` or the host's own
/// folders. Paths have already passed [`crate::path::check`].
pub trait FileSystem: Send + Sync {
    /// The file's bytes, or `None` when it doesn't exist.
    fn read(&self, path: &ProjectPath) -> Result<Option<Arc<[u8]>>, PortError>;

    /// Write `data` atomically if the file still matches `base`, returning
    /// the new content's hash ([`ContentHash::of`]), which the engine uses
    /// to ignore the watcher's echo of its own write.
    fn write(&self, path: &ProjectPath, data: &[u8], base: Base)
    -> Result<ContentHash, WriteError>;

    /// The files matching any of `globs` ([`crate::path::glob_matches`]),
    /// sorted by path.
    fn list(&self, globs: &[String]) -> Result<Vec<FileRef>, PortError>;
}

/// How a watched file changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeKind {
    /// It appeared.
    Created,
    /// Its content changed.
    Modified,
    /// It went away (attached state is orphaned, not deleted).
    Removed,
    /// It moved here (attached state follows it).
    Renamed {
        /// Where it was.
        from: ProjectPath,
    },
}

/// One change the watcher saw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    /// The file, after the change.
    pub path: ProjectPath,
    /// What happened.
    pub kind: ChangeKind,
}

/// Where a watcher delivers batches of changes. It may be called from any
/// thread.
pub type ChangeSink = Arc<dyn Fn(Vec<FileChange>) + Send + Sync>;

/// A live watch or other subscription; [`Subscription::cancel`] ends it
/// (dropping it does not).
pub trait Subscription: Send {
    /// Stop delivering. Idempotent.
    fn cancel(&self);
}

/// File change notifications (debounced by the host, ~50 ms).
pub trait Watcher: Send + Sync {
    /// Deliver changes to files matching any of `globs` to `sink` until the
    /// returned subscription is cancelled.
    fn watch(&self, globs: &[String], sink: ChangeSink)
    -> Result<Box<dyn Subscription>, PortError>;
}

// ── Commands ─────────────────────────────────────────────────────────────────

/// What a command does, which decides whether it may run without asking:
/// `check`, `make`, `edit` and `run` are two-way doors, `external`,
/// `spending` and `destructive` one-way. A document may still spell a
/// two-way one by its old name ([`OldCategory`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CommandCategory {
    /// Verifies or tests anything: a test suite, a linter, a spelling,
    /// link or schema check.
    Check,
    /// Builds, renders, exports or converts, locally.
    Make,
    /// Changes the project's files: generates, formats, rewrites.
    Edit,
    /// Runs something locally: an app, a game, a simulation, a server.
    Run,
    /// Reaches outside the machine (deploys, publishes, calls services).
    External,
    /// Costs money.
    Spending,
    /// Deletes or overwrites what can't be restored.
    Destructive,
}

impl CommandCategory {
    /// Every category, in a stable order.
    pub const ALL: [CommandCategory; 7] = [
        Self::Check,
        Self::Make,
        Self::Edit,
        Self::Run,
        Self::External,
        Self::Spending,
        Self::Destructive,
    ];

    /// Whether running it is a one-way door: it always asks, under every
    /// autonomy level, and can never be "always allowed".
    pub fn is_one_way(self) -> bool {
        matches!(self, Self::External | Self::Spending | Self::Destructive)
    }

    /// Whether only what the user does may run it: it changes the project
    /// or the world, or costs. A check, a build or a local app may also run
    /// on its own (a file change, the panel opening); these never do.
    pub fn user_only(self) -> bool {
        matches!(
            self,
            Self::Edit | Self::External | Self::Spending | Self::Destructive
        )
    }

    /// The lowercase name the document uses.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Check => "check",
            Self::Make => "make",
            Self::Edit => "edit",
            Self::Run => "run",
            Self::External => "external",
            Self::Spending => "spending",
            Self::Destructive => "destructive",
        }
    }
}

/// An old name for a two-way [`CommandCategory`], still read: `testing`
/// and `lint` are `check`, `build` is `make` and `code` is `edit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OldCategory {
    /// Now [`CommandCategory::Check`].
    Testing,
    /// Now [`CommandCategory::Make`].
    Build,
    /// Now [`CommandCategory::Edit`].
    Code,
    /// Now [`CommandCategory::Check`].
    Lint,
}

impl OldCategory {
    /// Every old name, in a stable order.
    pub const ALL: [OldCategory; 4] = [Self::Testing, Self::Build, Self::Code, Self::Lint];

    /// The lowercase name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Testing => "testing",
            Self::Build => "build",
            Self::Code => "code",
            Self::Lint => "lint",
        }
    }

    /// The category it names now.
    pub fn now(self) -> CommandCategory {
        match self {
            Self::Testing | Self::Lint => CommandCategory::Check,
            Self::Build => CommandCategory::Make,
            Self::Code => CommandCategory::Edit,
        }
    }
}

/// A command's `category` as its document spells it: today's name, or an
/// old one kept as written, so the command's template hash, and every
/// "always allow" pinned to it, doesn't change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CategoryName {
    /// Today's name.
    Current(CommandCategory),
    /// An old name.
    Old(OldCategory),
}

impl CategoryName {
    /// The category it names.
    pub fn category(self) -> CommandCategory {
        match self {
            Self::Current(category) => category,
            Self::Old(old) => old.now(),
        }
    }
}

impl From<CommandCategory> for CategoryName {
    fn from(category: CommandCategory) -> Self {
        Self::Current(category)
    }
}

/// A command with every param substituted, ready to approve and spawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedCommand {
    /// The panel it belongs to.
    pub panel: String,
    /// The command node's id.
    pub node: String,
    /// What the approval strip calls it (the command's `title`, else its
    /// id).
    pub title: String,
    /// The program and its arguments; never run through a shell.
    pub argv: Vec<String>,
    /// The working directory; the project root when `None`.
    pub cwd: Option<ProjectPath>,
    /// Variables set on top of the inherited environment.
    pub env: BTreeMap<String, String>,
    /// What it does.
    pub category: CommandCategory,
    /// When to kill it.
    pub timeout_ms: Option<u64>,
    /// The hash of the command's declaration
    /// ([`crate::doc::Command::template_hash`]): what "always allow" is
    /// pinned to, so any edit asks again.
    pub template: ContentHash,
}

/// What the runner is asked to approve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalRequest {
    /// The run awaiting approval.
    pub run: RunId,
    /// What would run.
    pub command: ResolvedCommand,
}

impl ApprovalRequest {
    /// Whether the user may be offered "Always allow in this panel": only
    /// for two-way categories.
    pub fn can_remember(&self) -> bool {
        !self.command.category.is_one_way()
    }
}

/// The runner's decision on a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Approval {
    /// Run it now.
    Allow,
    /// Ask the user (the panel draws Run once / Always allow / Deny).
    Ask,
    /// Never run it; why.
    Deny {
        /// Why, for the panel.
        reason: String,
    },
}

/// The user's answer to an [`Approval::Ask`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalAnswer {
    /// Run this once.
    RunOnce,
    /// Run it, and don't ask again for this template in this panel
    /// (two-way categories only).
    AlwaysAllow,
    /// Don't run it.
    Deny,
}

/// Which output a chunk came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutStream {
    /// Standard output.
    Stdout,
    /// Standard error.
    Stderr,
}

/// What a running command reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamEvent {
    /// Some output bytes (not split on lines).
    Output {
        /// Which stream.
        stream: OutStream,
        /// The bytes.
        data: Arc<[u8]>,
    },
    /// It ended; always the last event.
    Exit(Exit),
}

/// Where a run delivers its events. It may block (the driver's bounded data
/// channel), which is how a chatty child is slowed rather than dropped.
pub type StreamSink = Arc<dyn Fn(StreamEvent) + Send + Sync>;

/// A running command.
pub trait RunHandle: Send {
    /// Stop it: SIGTERM to its process group, SIGKILL after 3 s. It still
    /// reports an [`StreamEvent::Exit`] with `cancelled: true`. Idempotent.
    fn cancel(&self);
}

/// Runs a panel's declared commands under the project's autonomy rules.
pub trait CommandRunner: Send + Sync {
    /// Whether `request` may run now, must ask, or never may. One-way
    /// categories never return [`Approval::Allow`] unless the user has
    /// just answered.
    fn approve(&self, request: &ApprovalRequest) -> Approval;

    /// Remember an "Always allow" for `request`'s panel and template.
    fn remember(&self, request: &ApprovalRequest) -> Result<(), PortError>;

    /// Start `command` (stdin null), delivering its output and exit to
    /// `sink`.
    fn spawn(
        &self,
        run: RunId,
        command: &ResolvedCommand,
        sink: StreamSink,
    ) -> Result<Box<dyn RunHandle>, PortError>;
}

// ── Live app views ───────────────────────────────────────────────────────────

/// A live view to open for one run of a command with `surface`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurfaceRequest {
    /// The panel it belongs to.
    pub panel: String,
    /// The command node.
    pub node: String,
    /// The run it serves.
    pub run: RunId,
    /// The command's `surface`.
    pub options: SurfaceOptions,
    /// The app's declared data ports (empty when it declares none).
    pub ports: DeclaredPorts,
}

/// How bad a line the app logged is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    /// For information.
    Info,
    /// Worth a look.
    Warn,
    /// Something failed.
    Error,
}

/// What a live view session reports, for the engine
/// ([`crate::engine::Input::Surface`]).
#[derive(Debug, Clone, PartialEq)]
pub enum SurfaceEvent {
    /// The view's descriptor changed (opened, connected, resized, stalled,
    /// fell back to another profile): emitted on the command's `surface`.
    Descriptor(SurfaceDescriptor),
    /// The app emitted on one of its declared `ports.out`.
    Emit {
        /// The port.
        port: String,
        /// What it sent, labelled with the type the app gave.
        payload: Payload,
    },
    /// The app's title, sanitized and capped by the host.
    Title(String),
    /// The pointer shape the app asks for.
    Cursor(Cursor),
    /// A line the app logged.
    Log {
        /// How bad it is.
        level: LogLevel,
        /// The line.
        text: String,
    },
    /// The session failed: it couldn't open, the app never connected, or
    /// it broke the protocol or a limit.
    Error(PortError),
}

/// Where a session delivers its events. It may be called from any thread,
/// and may block briefly (the driver's bounded data channel).
pub type SurfaceSink = Arc<dyn Fn(SurfaceEvent) + Send + Sync>;

/// Live app views: the sessions, sockets and frames between a command's
/// running app and the `live_view`s showing it. The engine never sees a
/// frame; it sees descriptors, data and the app's emits.
pub trait SurfaceHost: Send + Sync {
    /// Prepare `request`'s session before its process starts, delivering
    /// what happens to it to `sink` (its `waiting` descriptor first), and
    /// return the variables to add to the process's environment. Called in
    /// the job that spawns the run, after approval, so the variables never
    /// touch the approved template. On an error the run still starts, with
    /// no view.
    fn open(
        &self,
        request: &SurfaceRequest,
        sink: SurfaceSink,
    ) -> Result<BTreeMap<String, String>, PortError>;

    /// Deliver `payload` on `port` (`input`, `size` or a declared
    /// `ports.in`) to `run`'s app. Never blocks; a run with no session
    /// drops it.
    fn send(&self, run: RunId, port: &str, payload: &Payload);

    /// End `run`'s session: tell the app, then forget it. Never blocks;
    /// idempotent, and a run with no session is ignored.
    fn close(&self, run: RunId);
}

// ── Host sources and sinks ───────────────────────────────────────────────────

/// One host source or sink, as a document declares it
/// ([`crate::catalog::HostKind`]).
#[derive(Debug, Clone, PartialEq)]
pub struct HostCall {
    /// The panel it belongs to.
    pub panel: String,
    /// Its node id.
    pub node: String,
    /// The host's kind.
    pub kind: String,
    /// Its other fields, as written (checked against the kind's).
    pub config: Map<String, Value>,
    /// Its accepted ports that something is piped to, by name: a sink can
    /// tell a port it is bound through (such as `subject`) from one left
    /// unwired.
    pub bound: Vec<String>,
    /// For a sink's call, whether the user's own doing sent the value: an
    /// element event, or what a transform or another host sink it set off
    /// sent. The engine never sends a port only the user may send to
    /// ([`crate::catalog::PortSpec::user_only`]) a value that isn't, so a
    /// host can refuse one that claims otherwise. Always false for a
    /// source's subscription.
    pub by_user: bool,
}

/// Where a host source delivers what it emits, or why it failed. It may be
/// called from any thread, and may block briefly (the driver's bounded
/// data channel).
pub type HostOutput = Arc<dyn Fn(Result<Vec<Named>, PortError>) + Send + Sync>;

/// The sources and sinks a host adds to the core's: records only it keeps,
/// read and changed through its own rules.
pub trait HostNodes: Send + Sync {
    /// Start the host source `call`, delivering what it emits to `output`
    /// until the returned subscription is cancelled: its first values, then
    /// new ones whenever what it reads changes. Called on the driver's
    /// thread, so it must not block: a first value that takes reading
    /// comes from a thread of its own.
    fn subscribe(
        &self,
        call: &HostCall,
        output: HostOutput,
    ) -> Result<Box<dyn Subscription>, PortError>;

    /// Act on `input`, which reached the host sink `call` (after the user
    /// allowed it, for a sink that asks first), returning what the sink
    /// emits. Called in a spawned job; it may block.
    fn send(&self, call: &HostCall, input: &Named) -> Result<Vec<Named>, PortError>;
}

/// The host nodes of a host that adds none: every call is refused.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoHostNodes;

impl HostNodes for NoHostNodes {
    fn subscribe(
        &self,
        call: &HostCall,
        _output: HostOutput,
    ) -> Result<Box<dyn Subscription>, PortError> {
        Err(unsupported(call))
    }

    fn send(&self, call: &HostCall, _input: &Named) -> Result<Vec<Named>, PortError> {
        Err(unsupported(call))
    }
}

/// This host has no `call.kind`.
fn unsupported(call: &HostCall) -> PortError {
    PortError::new(
        PortErrorKind::Unsupported,
        format!("this app has no {} node", call.kind),
    )
}

// ── State ────────────────────────────────────────────────────────────────────

/// Where a state value is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Storage {
    /// On this machine only (the default).
    #[default]
    Local,
    /// In the project, shared with everyone who has it.
    Shared,
}

/// One persisted state value.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StateKey {
    /// The panel's id.
    pub panel: String,
    /// The key within the panel (the state node's `key`, else its id).
    pub key: String,
    /// The project file it is attached to: it follows renames and is
    /// orphaned (kept, visible, removable) on delete.
    pub attach: Option<ProjectPath>,
    /// Where it is kept.
    pub storage: Storage,
}

/// Persistent panel state, written debounced by the host.
pub trait StateStore: Send + Sync {
    /// The stored value, `None` if there is none.
    fn load(&self, key: &StateKey) -> Result<Option<Value>, PortError>;
    /// Store `value`.
    fn save(&self, key: &StateKey, value: &Value) -> Result<(), PortError>;
    /// Forget the value.
    fn remove(&self, key: &StateKey) -> Result<(), PortError>;
    /// Move every value attached to `from` so it is attached to `to`.
    fn rename(&self, from: &ProjectPath, to: &ProjectPath) -> Result<(), PortError>;
    /// The panel's attached values whose file is gone.
    fn orphans(&self, panel: &str) -> Result<Vec<StateKey>, PortError>;
}

// ── Time, threads and assets ─────────────────────────────────────────────────

/// Time, so tests can drive it.
pub trait Clock: Send + Sync {
    /// Monotonic milliseconds since an arbitrary origin: what debounce,
    /// `min_interval_ms` and timers measure.
    fn now_ms(&self) -> u64;
    /// Wall-clock milliseconds since the Unix epoch: what run timestamps
    /// show.
    fn wall_ms(&self) -> u64;
}

/// Runs blocking work off the driver's thread.
pub trait Spawner: Send + Sync {
    /// Run `job` on some worker thread; `name` labels it for activity
    /// lists and logs.
    fn spawn(&self, name: &str, job: Box<dyn FnOnce() + Send>);
}

/// Reads a panel's own assets (`transforms/`, `web/`, `schemas/` under the
/// panel's folder), or a proposed panel's in-memory assets.
pub trait AssetReader: Send + Sync {
    /// The asset at `path` (relative to the panel folder, such as
    /// `transforms/summarize.js`), or `None` if there is none.
    fn read(&self, panel: &str, path: &str) -> Result<Option<Arc<[u8]>>, PortError>;
}

// ── Transforms ───────────────────────────────────────────────────────────────

/// A payload on a named port: a transform's inputs and outputs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    /// The port.
    pub port: String,
    /// What is on it.
    pub payload: Payload,
}

/// Everything a runner needs to prepare one transform node.
#[derive(Debug, Clone, PartialEq)]
pub struct TransformSpec {
    /// The panel it belongs to (for [`AssetReader::read`]).
    pub panel: String,
    /// The transform node's id.
    pub node: String,
    /// Its declaration.
    pub def: TransformDef,
}

/// One invocation of a prepared transform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransformCall {
    /// `value` mode: the latest value on every input port (JS `run(inputs)`).
    Value(Vec<Named>),
    /// `lines` mode: the next batch of whole lines from the one input
    /// stream (JS `onLines(lines, emit, state)`); at most 512 per call.
    Lines {
        /// The input port.
        port: String,
        /// The lines, without their line endings.
        lines: Vec<String>,
    },
}

/// Cooperative cancellation for one invocation. Clones share the flag.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    /// A token not yet cancelled.
    pub fn new() -> Self {
        Self::default()
    }

    /// Ask the invocation to stop (the wasm runner turns this into an epoch
    /// interrupt).
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    /// Whether [`CancelToken::cancel`] was called.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// What kind of transform failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransformErrorKind {
    /// The JS doesn't parse.
    Syntax,
    /// A component doesn't implement the WIT world, or the JS exports no
    /// `run`/`onLines`.
    Interface,
    /// It threw or trapped.
    Runtime,
    /// It ran out of fuel.
    Fuel,
    /// It passed its time limit.
    Timeout,
    /// It passed its memory limit.
    Memory,
    /// Its output passed the output cap, or named an undeclared port, or
    /// had the wrong type.
    Output,
    /// It was cancelled.
    Cancelled,
    /// Reading its asset failed.
    Asset,
}

/// A transform's failure, with a source location when there is one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransformError {
    /// What kind of failure.
    pub kind: TransformErrorKind,
    /// What happened.
    pub message: String,
    /// 1-based line in the transform's source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// 1-based column in the transform's source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
}

impl TransformError {
    /// A failure with no location.
    pub fn new(kind: TransformErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            line: None,
            column: None,
        }
    }
}

impl fmt::Display for TransformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.line, self.column) {
            (Some(line), Some(column)) => {
                write!(f, "line {line}, column {column}: {}", self.message)
            }
            (Some(line), None) => write!(f, "line {line}: {}", self.message),
            _ => f.write_str(&self.message),
        }
    }
}

impl std::error::Error for TransformError {}

/// One prepared transform node: one live instance, called once at a time.
pub trait Transform: Send {
    /// Run one invocation, returning a payload per output port it set.
    fn run(
        &mut self,
        call: TransformCall,
        cancel: &CancelToken,
    ) -> Result<Vec<Named>, TransformError>;
}

/// Prepares transforms: compiles JS or checks a component against the WIT
/// world. `builtin` transforms are prepared by the core, never here.
pub trait TransformRunner: Send + Sync {
    /// Prepare `spec`, reading its source through `assets`.
    fn prepare(
        &self,
        spec: &TransformSpec,
        assets: &dyn AssetReader,
    ) -> Result<Box<dyn Transform>, TransformError>;
}

#[cfg(test)]
mod tests;
