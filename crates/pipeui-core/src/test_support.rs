//! In-memory fakes of every host port (`test-support` feature), for this
//! crate's tests and for hosts' tests: a map-backed `FileSystem` with
//! scriptable conflicts, a manual `Watcher`, manual `HostNodes`, a
//! `CommandRunner` that replays
//! recorded transcripts, a recording `SurfaceHost`, a map `StateStore`, a
//! hand-advanced `Clock`, an inline `Spawner`, scripted transforms, and a
//! map `AssetReader`. No timing, no threads.
//!
//! Every failure a fake can script is one-shot: it applies to the next
//! call, then the fake behaves again.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::Value;

use crate::engine::RunId;
use crate::host::{
    Approval, ApprovalRequest, AssetReader, Base, CancelToken, ChangeSink, Clock, CommandRunner,
    FileChange, FileSystem, HostCall, HostNodes, HostOutput, Named, OutStream, PortError,
    PortErrorKind, ResolvedCommand, RunHandle, Spawner, StateKey, StateStore, StreamEvent,
    StreamSink, Subscription, SurfaceEvent, SurfaceHost, SurfaceRequest, SurfaceSink, Transform,
    TransformCall, TransformError, TransformErrorKind, TransformRunner, TransformSpec, Watcher,
    WriteError,
};
use crate::mime::Mime;
use crate::path::{ProjectPath, glob_matches};
use crate::payload::{ContentHash, Payload};
use crate::wellknown::{Exit, FileRef};

/// Lock `mutex`; a fake whose lock is poisoned already failed a test.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("a fake's lock")
}

// ── Files ────────────────────────────────────────────────────────────────────

/// A project's files, in memory.
#[derive(Debug, Default)]
pub struct FakeFs {
    /// Everything it holds.
    inner: Mutex<FsInner>,
}

/// [`FakeFs`]'s state.
#[derive(Debug, Default)]
struct FsInner {
    /// Content by path.
    files: BTreeMap<String, Arc<[u8]>>,
    /// The next read of a path fails with this.
    fail_read: BTreeMap<String, PortError>,
    /// The next write fails with this.
    fail_write: Option<WriteError>,
    /// The next listing fails with this.
    fail_list: Option<PortError>,
    /// Every write that landed: the path and the base it was made against.
    writes: Vec<(String, Base)>,
}

impl FakeFs {
    /// No files.
    pub fn new() -> Self {
        Self::default()
    }

    /// This fake with `path` holding `content`.
    pub fn with(self, path: &str, content: &str) -> Self {
        self.set(path, content.as_bytes());
        self
    }

    /// Put `content` at `path` (an outside edit).
    pub fn set(&self, path: &str, content: &[u8]) {
        lock(&self.inner)
            .files
            .insert(path.to_owned(), Arc::from(content));
    }

    /// Delete `path`.
    pub fn remove(&self, path: &str) {
        lock(&self.inner).files.remove(path);
    }

    /// The text at `path`, if any.
    pub fn text(&self, path: &str) -> Option<String> {
        let files = &lock(&self.inner).files;
        files
            .get(path)
            .map(|data| String::from_utf8_lossy(data).into_owned())
    }

    /// Fail the next read of `path`.
    pub fn fail_read(&self, path: &str, error: PortError) {
        lock(&self.inner).fail_read.insert(path.to_owned(), error);
    }

    /// Fail the next write.
    pub fn fail_write(&self, error: WriteError) {
        lock(&self.inner).fail_write = Some(error);
    }

    /// Fail the next listing.
    pub fn fail_list(&self, error: PortError) {
        lock(&self.inner).fail_list = Some(error);
    }

    /// Every write that landed, in order, with its base.
    pub fn writes(&self) -> Vec<(String, Base)> {
        lock(&self.inner).writes.clone()
    }
}

impl FileSystem for FakeFs {
    fn read(&self, path: &ProjectPath) -> Result<Option<Arc<[u8]>>, PortError> {
        let mut inner = lock(&self.inner);
        match inner.fail_read.remove(path.as_str()) {
            Some(error) => Err(error),
            None => Ok(inner.files.get(path.as_str()).cloned()),
        }
    }

    fn write(
        &self,
        path: &ProjectPath,
        data: &[u8],
        base: Base,
    ) -> Result<ContentHash, WriteError> {
        let mut inner = lock(&self.inner);
        if let Some(error) = inner.fail_write.take() {
            return Err(error);
        }
        let current = inner.files.get(path.as_str()).map(|d| ContentHash::of(d));
        let fits = match base {
            Base::Any => true,
            Base::Absent => current.is_none(),
            Base::Hash(hash) => current == Some(hash),
        };
        if !fits {
            return Err(WriteError::Conflict { current });
        }
        inner.files.insert(path.to_string(), Arc::from(data));
        inner.writes.push((path.to_string(), base));
        Ok(ContentHash::of(data))
    }

    fn list(&self, globs: &[String]) -> Result<Vec<FileRef>, PortError> {
        let mut inner = lock(&self.inner);
        if let Some(error) = inner.fail_list.take() {
            return Err(error);
        }
        Ok(inner
            .files
            .iter()
            .filter(|(path, _)| globs.iter().any(|glob| glob_matches(glob, path)))
            .map(|(path, data)| FileRef {
                path: path.clone(),
                mime: Some(Mime::for_path(path).to_string()),
                size: Some(data.len() as u64),
                ..FileRef::default()
            })
            .collect())
    }
}

// ── Watching ─────────────────────────────────────────────────────────────────

/// One live watch.
type Watch = (Vec<String>, ChangeSink, Arc<AtomicBool>);

/// A watcher the test drives by hand with [`FakeWatcher::change`].
#[derive(Default)]
pub struct FakeWatcher {
    /// The watches and a scripted failure.
    inner: Mutex<(Vec<Watch>, Option<PortError>)>,
}

impl FakeWatcher {
    /// No watches.
    pub fn new() -> Self {
        Self::default()
    }

    /// Fail the next watch.
    pub fn fail_watch(&self, error: PortError) {
        lock(&self.inner).1 = Some(error);
    }

    /// How many watches are live.
    pub fn active(&self) -> usize {
        let inner = lock(&self.inner);
        inner
            .0
            .iter()
            .filter(|w| w.2.load(Ordering::SeqCst))
            .count()
    }

    /// Deliver `changes` to every live watch with a glob matching a changed
    /// path (or the path a renamed file came from).
    pub fn change(&self, changes: Vec<FileChange>) {
        let sinks: Vec<ChangeSink> = {
            let inner = lock(&self.inner);
            inner
                .0
                .iter()
                .filter(|(globs, _, live)| {
                    live.load(Ordering::SeqCst) && changes.iter().any(|c| hits(globs, c))
                })
                .map(|(_, sink, _)| sink.clone())
                .collect()
        };
        for sink in sinks {
            sink(changes.clone());
        }
    }
}

/// Whether `change` is one `globs` watch.
fn hits(globs: &[String], change: &FileChange) -> bool {
    let from = match &change.kind {
        crate::host::ChangeKind::Renamed { from } => Some(from.as_str()),
        _ => None,
    };
    globs.iter().any(|glob| {
        glob_matches(glob, change.path.as_str()) || from.is_some_and(|f| glob_matches(glob, f))
    })
}

/// A [`FakeWatcher`] watch's handle.
struct Live(Arc<AtomicBool>);

impl Subscription for Live {
    fn cancel(&self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl Watcher for FakeWatcher {
    fn watch(
        &self,
        globs: &[String],
        sink: ChangeSink,
    ) -> Result<Box<dyn Subscription>, PortError> {
        let mut inner = lock(&self.inner);
        if let Some(error) = inner.1.take() {
            return Err(error);
        }
        let live = Arc::new(AtomicBool::new(true));
        inner.0.push((globs.to_vec(), sink, live.clone()));
        Ok(Box::new(Live(live)))
    }
}

// ── Host sources and sinks ───────────────────────────────────────────────────

/// One live host subscription: its call, where it delivers, and whether it
/// is live.
type HostSub = (HostCall, HostOutput, Arc<AtomicBool>);

/// Host nodes the test drives by hand: sources emit with
/// [`FakeHost::emit`], and sinks answer with what
/// [`FakeHost::answer`] scripted (nothing, by default).
#[derive(Default)]
pub struct FakeHost {
    /// Everything it holds.
    inner: Mutex<HostInner>,
}

/// [`FakeHost`]'s state.
#[derive(Default)]
struct HostInner {
    /// Every subscription made.
    subs: Vec<HostSub>,
    /// The next subscription fails with this.
    fail_subscribe: Option<PortError>,
    /// What the next sends answer, in order.
    answers: Vec<Result<Vec<Named>, PortError>>,
    /// Every value sent.
    sent: Vec<(HostCall, Named)>,
}

impl FakeHost {
    /// No subscriptions.
    pub fn new() -> Self {
        Self::default()
    }

    /// Fail the next subscription.
    pub fn fail_subscribe(&self, error: PortError) {
        lock(&self.inner).fail_subscribe = Some(error);
    }

    /// Answer the next send with `result`.
    pub fn answer(&self, result: Result<Vec<Named>, PortError>) {
        lock(&self.inner).answers.push(result);
    }

    /// The calls of the live subscriptions.
    pub fn subscribed(&self) -> Vec<HostCall> {
        lock(&self.inner)
            .subs
            .iter()
            .filter(|sub| sub.2.load(Ordering::SeqCst))
            .map(|sub| sub.0.clone())
            .collect()
    }

    /// Deliver `result` to every live subscription of the node `node`.
    pub fn emit(&self, node: &str, result: Result<Vec<Named>, PortError>) {
        let outputs: Vec<HostOutput> = lock(&self.inner)
            .subs
            .iter()
            .filter(|sub| sub.0.node == node && sub.2.load(Ordering::SeqCst))
            .map(|sub| sub.1.clone())
            .collect();
        for output in outputs {
            output(result.clone());
        }
    }

    /// Every value sent, with its call.
    pub fn sent(&self) -> Vec<(HostCall, Named)> {
        lock(&self.inner).sent.clone()
    }
}

impl HostNodes for FakeHost {
    fn subscribe(
        &self,
        call: &HostCall,
        output: HostOutput,
    ) -> Result<Box<dyn Subscription>, PortError> {
        let mut inner = lock(&self.inner);
        if let Some(error) = inner.fail_subscribe.take() {
            return Err(error);
        }
        let live = Arc::new(AtomicBool::new(true));
        inner.subs.push((call.clone(), output, live.clone()));
        Ok(Box::new(Live(live)))
    }

    fn send(&self, call: &HostCall, input: &Named) -> Result<Vec<Named>, PortError> {
        let mut inner = lock(&self.inner);
        inner.sent.push((call.clone(), input.clone()));
        match inner.answers.is_empty() {
            true => Ok(Vec::new()),
            false => inner.answers.remove(0),
        }
    }
}

// ── Commands ─────────────────────────────────────────────────────────────────

/// A stdout chunk for a transcript.
pub fn stdout(text: &str) -> StreamEvent {
    StreamEvent::Output {
        stream: OutStream::Stdout,
        data: Arc::from(text.as_bytes()),
    }
}

/// A stderr chunk for a transcript.
pub fn stderr(text: &str) -> StreamEvent {
    StreamEvent::Output {
        stream: OutStream::Stderr,
        data: Arc::from(text.as_bytes()),
    }
}

/// A transcript's exit with `code`.
pub fn exited(code: i32) -> StreamEvent {
    StreamEvent::Exit(Exit {
        code: Some(code),
        success: code == 0,
        ..Exit::default()
    })
}

/// [`FakeRunner`]'s state.
#[derive(Default)]
struct RunnerInner {
    /// What `approve` answers for a request not remembered.
    approval: Option<Approval>,
    /// Remembered approvals: panel and template.
    remembered: BTreeSet<(String, ContentHash)>,
    /// The next `remember` fails with this.
    fail_remember: Option<PortError>,
    /// Transcripts by argv, and whether each run stays running after it.
    scripts: BTreeMap<Vec<String>, (Vec<StreamEvent>, bool)>,
    /// Everything spawned, in order.
    spawned: Vec<ResolvedCommand>,
    /// Runs still running, with where their events go.
    held: BTreeMap<RunId, StreamSink>,
    /// Every cancelled run, in order.
    cancelled: Vec<RunId>,
}

/// A command runner that replays transcripts instead of running anything.
#[derive(Default, Clone)]
pub struct FakeRunner {
    /// Its state, shared with its run handles.
    inner: Arc<Mutex<RunnerInner>>,
}

impl FakeRunner {
    /// A runner that allows everything and knows no transcripts.
    pub fn new() -> Self {
        Self::default()
    }

    /// Answer `approval` from now on (for requests not remembered).
    pub fn approve_with(&self, approval: Approval) {
        lock(&self.inner).approval = Some(approval);
    }

    /// Fail the next `remember`.
    pub fn fail_remember(&self, error: PortError) {
        lock(&self.inner).fail_remember = Some(error);
    }

    /// Replay `events` whenever `argv` is spawned.
    pub fn script(&self, argv: &[&str], events: Vec<StreamEvent>) {
        self.add(argv, events, false);
    }

    /// Replay `events` whenever `argv` is spawned, then keep it running
    /// until [`FakeRunner::send`] sends its exit, or it is cancelled.
    pub fn hold(&self, argv: &[&str], events: Vec<StreamEvent>) {
        self.add(argv, events, true);
    }

    /// Add a transcript.
    fn add(&self, argv: &[&str], events: Vec<StreamEvent>, held: bool) {
        let argv = argv.iter().map(|a| (*a).to_owned()).collect();
        lock(&self.inner).scripts.insert(argv, (events, held));
    }

    /// Send `event` to a held run, which ends it if it is an exit.
    pub fn send(&self, run: RunId, event: StreamEvent) {
        let sink = {
            let mut inner = lock(&self.inner);
            match event {
                StreamEvent::Exit(_) => inner.held.remove(&run),
                StreamEvent::Output { .. } => inner.held.get(&run).cloned(),
            }
        };
        if let Some(sink) = sink {
            sink(event);
        }
    }

    /// Everything spawned so far.
    pub fn spawned(&self) -> Vec<ResolvedCommand> {
        lock(&self.inner).spawned.clone()
    }

    /// Every run cancelled so far.
    pub fn cancelled(&self) -> Vec<RunId> {
        lock(&self.inner).cancelled.clone()
    }

    /// The runs still running.
    pub fn running(&self) -> Vec<RunId> {
        lock(&self.inner).held.keys().copied().collect()
    }
}

impl CommandRunner for FakeRunner {
    fn approve(&self, request: &ApprovalRequest) -> Approval {
        let inner = lock(&self.inner);
        let key = (request.command.panel.clone(), request.command.template);
        if request.can_remember() && inner.remembered.contains(&key) {
            return Approval::Allow;
        }
        inner.approval.clone().unwrap_or(Approval::Allow)
    }

    fn remember(&self, request: &ApprovalRequest) -> Result<(), PortError> {
        let mut inner = lock(&self.inner);
        if let Some(error) = inner.fail_remember.take() {
            return Err(error);
        }
        let key = (request.command.panel.clone(), request.command.template);
        inner.remembered.insert(key);
        Ok(())
    }

    fn spawn(
        &self,
        run: RunId,
        command: &ResolvedCommand,
        sink: StreamSink,
    ) -> Result<Box<dyn RunHandle>, PortError> {
        let (events, held) = {
            let mut inner = lock(&self.inner);
            let Some(script) = inner.scripts.get(&command.argv).cloned() else {
                let message = format!("no transcript for {:?}", command.argv);
                return Err(PortError::new(PortErrorKind::NotFound, message));
            };
            inner.spawned.push(command.clone());
            if script.1 {
                inner.held.insert(run, sink.clone());
            }
            script
        };
        for event in events {
            sink(event);
        }
        let handle = FakeHandle {
            run,
            runner: self.clone(),
            held,
        };
        Ok(Box::new(handle))
    }
}

/// A [`FakeRunner`] run's handle.
struct FakeHandle {
    /// The run.
    run: RunId,
    /// The runner.
    runner: FakeRunner,
    /// Whether it stays running until finished or cancelled.
    held: bool,
}

impl RunHandle for FakeHandle {
    fn cancel(&self) {
        lock(&self.runner.inner).cancelled.push(self.run);
        if self.held {
            let exit = Exit {
                cancelled: true,
                ..Exit::default()
            };
            self.runner.send(self.run, StreamEvent::Exit(exit));
        }
    }
}

// ── Live app views ───────────────────────────────────────────────────────────

/// [`FakeSurfaces`]'s state.
#[derive(Default)]
struct SurfacesInner {
    /// The variables every `open` returns.
    env: BTreeMap<String, String>,
    /// The next `open` fails with this.
    fail_open: Option<PortError>,
    /// Open sessions, with where their events go.
    open: BTreeMap<RunId, (SurfaceRequest, SurfaceSink)>,
    /// Every session opened, in order.
    opened: Vec<SurfaceRequest>,
    /// Everything sent to an open session, in order.
    sent: Vec<(RunId, String, Payload)>,
    /// Every close, in order.
    closed: Vec<RunId>,
}

/// A live view host with no app behind it: it records what it is sent,
/// and a test plays the app with [`FakeSurfaces::report`].
#[derive(Default, Clone)]
pub struct FakeSurfaces {
    /// Its state.
    inner: Arc<Mutex<SurfacesInner>>,
}

impl FakeSurfaces {
    /// A host whose sessions open with no variables.
    pub fn new() -> Self {
        Self::default()
    }

    /// Return `name=value` from every `open` from now on.
    pub fn env(&self, name: &str, value: &str) {
        let mut inner = lock(&self.inner);
        inner.env.insert(name.to_owned(), value.to_owned());
    }

    /// Fail the next `open`.
    pub fn fail_open(&self, error: PortError) {
        lock(&self.inner).fail_open = Some(error);
    }

    /// Report `event` as `run`'s app would; `false` when `run` has no open
    /// session.
    pub fn report(&self, run: RunId, event: SurfaceEvent) -> bool {
        let sink = lock(&self.inner)
            .open
            .get(&run)
            .map(|(_, sink)| sink.clone());
        sink.map(|sink| sink(event)).is_some()
    }

    /// Every session opened so far.
    pub fn opened(&self) -> Vec<SurfaceRequest> {
        lock(&self.inner).opened.clone()
    }

    /// Everything sent to an open session so far: run, port, payload.
    pub fn sent(&self) -> Vec<(RunId, String, Payload)> {
        lock(&self.inner).sent.clone()
    }

    /// Every run closed so far.
    pub fn closed(&self) -> Vec<RunId> {
        lock(&self.inner).closed.clone()
    }
}

impl SurfaceHost for FakeSurfaces {
    fn open(
        &self,
        request: &SurfaceRequest,
        sink: SurfaceSink,
    ) -> Result<BTreeMap<String, String>, PortError> {
        let mut inner = lock(&self.inner);
        if let Some(error) = inner.fail_open.take() {
            return Err(error);
        }
        inner.opened.push(request.clone());
        inner.open.insert(request.run, (request.clone(), sink));
        Ok(inner.env.clone())
    }

    fn send(&self, run: RunId, port: &str, payload: &Payload) {
        let mut inner = lock(&self.inner);
        if inner.open.contains_key(&run) {
            inner.sent.push((run, port.to_owned(), payload.clone()));
        }
    }

    fn close(&self, run: RunId) {
        let mut inner = lock(&self.inner);
        inner.open.remove(&run);
        inner.closed.push(run);
    }
}

// ── State ────────────────────────────────────────────────────────────────────

/// [`FakeState`]'s state.
#[derive(Debug, Default)]
struct StateInner {
    /// The values.
    values: Vec<(StateKey, Value)>,
    /// The next load fails with this.
    fail_load: Option<PortError>,
    /// The next save, remove or rename fails with this.
    fail_save: Option<PortError>,
    /// Attached files that are gone, for `orphans`.
    gone: BTreeSet<ProjectPath>,
}

/// State in memory.
#[derive(Debug, Default)]
pub struct FakeState {
    /// Its state.
    inner: Mutex<StateInner>,
}

impl FakeState {
    /// Nothing stored.
    pub fn new() -> Self {
        Self::default()
    }

    /// The value stored under `key`.
    pub fn get(&self, key: &StateKey) -> Option<Value> {
        let inner = lock(&self.inner);
        inner
            .values
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
    }

    /// Every key stored.
    pub fn keys(&self) -> Vec<StateKey> {
        lock(&self.inner)
            .values
            .iter()
            .map(|(k, _)| k.clone())
            .collect()
    }

    /// Fail the next load.
    pub fn fail_load(&self, error: PortError) {
        lock(&self.inner).fail_load = Some(error);
    }

    /// Fail the next save, remove or rename.
    pub fn fail_save(&self, error: PortError) {
        lock(&self.inner).fail_save = Some(error);
    }

    /// Say `path` is gone (or back, with `gone: false`), for `orphans`.
    pub fn set_gone(&self, path: &ProjectPath, gone: bool) {
        let mut inner = lock(&self.inner);
        if gone {
            inner.gone.insert(path.clone());
        } else {
            inner.gone.remove(path);
        }
    }

    /// The scripted save failure, if any.
    fn check(inner: &mut StateInner) -> Result<(), PortError> {
        inner.fail_save.take().map_or(Ok(()), Err)
    }
}

impl StateStore for FakeState {
    fn load(&self, key: &StateKey) -> Result<Option<Value>, PortError> {
        if let Some(error) = lock(&self.inner).fail_load.take() {
            return Err(error);
        }
        Ok(self.get(key))
    }

    fn save(&self, key: &StateKey, value: &Value) -> Result<(), PortError> {
        let mut inner = lock(&self.inner);
        Self::check(&mut inner)?;
        inner.values.retain(|(k, _)| k != key);
        inner.values.push((key.clone(), value.clone()));
        Ok(())
    }

    fn remove(&self, key: &StateKey) -> Result<(), PortError> {
        let mut inner = lock(&self.inner);
        Self::check(&mut inner)?;
        inner.values.retain(|(k, _)| k != key);
        Ok(())
    }

    fn rename(&self, from: &ProjectPath, to: &ProjectPath) -> Result<(), PortError> {
        let mut inner = lock(&self.inner);
        Self::check(&mut inner)?;
        for (key, _) in &mut inner.values {
            if key.attach.as_ref() == Some(from) {
                key.attach = Some(to.clone());
            }
        }
        Ok(())
    }

    fn orphans(&self, panel: &str) -> Result<Vec<StateKey>, PortError> {
        let inner = lock(&self.inner);
        Ok(inner
            .values
            .iter()
            .filter(|(k, _)| {
                k.panel == panel && k.attach.as_ref().is_some_and(|a| inner.gone.contains(a))
            })
            .map(|(k, _)| k.clone())
            .collect())
    }
}

// ── Time, threads and assets ─────────────────────────────────────────────────

/// What [`FakeClock::wall_ms`] adds to the monotonic time.
pub const WALL_OFFSET_MS: u64 = 1_700_000_000_000;

/// A clock the test moves.
#[derive(Debug, Default)]
pub struct FakeClock {
    /// Monotonic milliseconds.
    now: AtomicU64,
}

impl FakeClock {
    /// A clock at `now_ms`.
    pub fn new(now_ms: u64) -> Self {
        Self {
            now: AtomicU64::new(now_ms),
        }
    }

    /// Move it on by `ms`.
    pub fn advance(&self, ms: u64) {
        self.now.fetch_add(ms, Ordering::SeqCst);
    }
}

impl Clock for FakeClock {
    fn now_ms(&self) -> u64 {
        self.now.load(Ordering::SeqCst)
    }

    fn wall_ms(&self) -> u64 {
        self.now_ms() + WALL_OFFSET_MS
    }
}

/// Runs every job at once, on the caller's thread.
#[derive(Debug, Default)]
pub struct InlineSpawner {
    /// Every job's name, in order.
    names: Mutex<Vec<String>>,
}

impl InlineSpawner {
    /// No jobs yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Every job's name so far.
    pub fn names(&self) -> Vec<String> {
        lock(&self.names).clone()
    }
}

impl Spawner for InlineSpawner {
    fn spawn(&self, name: &str, job: Box<dyn FnOnce() + Send>) {
        lock(&self.names).push(name.to_owned());
        job();
    }
}

/// A panel's assets in memory.
#[derive(Debug, Default)]
pub struct FakeAssets {
    /// Content by panel and path.
    files: BTreeMap<(String, String), Arc<[u8]>>,
}

impl FakeAssets {
    /// No assets.
    pub fn new() -> Self {
        Self::default()
    }

    /// This fake with `panel`'s asset `path` holding `content`.
    pub fn with(mut self, panel: &str, path: &str, content: &str) -> Self {
        let key = (panel.to_owned(), path.to_owned());
        self.files.insert(key, Arc::from(content.as_bytes()));
        self
    }
}

impl AssetReader for FakeAssets {
    fn read(&self, panel: &str, path: &str) -> Result<Option<Arc<[u8]>>, PortError> {
        let key = (panel.to_owned(), path.to_owned());
        Ok(self.files.get(&key).cloned())
    }
}

// ── Transforms ───────────────────────────────────────────────────────────────

/// What a fake transform does with one call.
pub type TransformFn =
    Arc<dyn Fn(&TransformCall) -> Result<Vec<Named>, TransformError> + Send + Sync>;

/// Every call fake transforms received: the node and the call.
pub type Calls = Arc<Mutex<Vec<(String, TransformCall)>>>;

/// Prepares [`FakeTransform`]s by node id.
#[derive(Default)]
pub struct FakeTransforms {
    /// What each node does.
    nodes: Mutex<BTreeMap<String, TransformFn>>,
    /// Every call, shared with the transforms.
    calls: Calls,
}

impl FakeTransforms {
    /// No nodes: every `prepare` fails.
    pub fn new() -> Self {
        Self::default()
    }

    /// This runner with `node` doing `run`.
    pub fn with(self, node: &str, run: TransformFn) -> Self {
        lock(&self.nodes).insert(node.to_owned(), run);
        self
    }

    /// Every call so far.
    pub fn calls(&self) -> Vec<(String, TransformCall)> {
        lock(&self.calls).clone()
    }
}

impl TransformRunner for FakeTransforms {
    fn prepare(
        &self,
        spec: &TransformSpec,
        _: &dyn AssetReader,
    ) -> Result<Box<dyn Transform>, TransformError> {
        let Some(run) = lock(&self.nodes).get(&spec.node).cloned() else {
            let message = format!("no fake for the transform {:?}", spec.node);
            return Err(TransformError::new(TransformErrorKind::Interface, message));
        };
        Ok(Box::new(FakeTransform {
            node: spec.node.clone(),
            run,
            calls: self.calls.clone(),
        }))
    }
}

/// A prepared fake transform: records each call, then runs its function,
/// or fails with `Cancelled` when its token was cancelled first.
pub struct FakeTransform {
    /// The node.
    node: String,
    /// What it does.
    run: TransformFn,
    /// Where calls are recorded.
    calls: Calls,
}

impl FakeTransform {
    /// A transform for `node` doing `run`, recording calls in `calls`.
    pub fn new(node: &str, run: TransformFn, calls: Calls) -> Self {
        Self {
            node: node.to_owned(),
            run,
            calls,
        }
    }
}

impl Transform for FakeTransform {
    fn run(
        &mut self,
        call: TransformCall,
        cancel: &CancelToken,
    ) -> Result<Vec<Named>, TransformError> {
        if cancel.is_cancelled() {
            let error = TransformError::new(TransformErrorKind::Cancelled, "cancelled");
            return Err(error);
        }
        let result = (self.run)(&call);
        lock(&self.calls).push((self.node.clone(), call));
        result
    }
}

#[cfg(test)]
mod tests;
