//! Internal test support shared across PolyWright's test suites.
//!
//! Consumed only as a dev-dependency, and excluded from the 100% coverage gate
//! for the same reason `xtask` is: every line here runs inside other packages'
//! gated suites, and gating test scaffolding forces tests of test helpers.
//!
//! This crate depends on no other PolyWright crate on purpose. A helper that
//! needs a PolyWright type lives in that crate's own `#[cfg(test)]` module:
//! a dev-dependency cycle would link two copies of the crate under test, whose
//! types do not unify.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// A no-op `tracing::Subscriber` that reports every callsite and level as
/// enabled.
///
/// Without a subscriber, `tracing`'s macros skip evaluating their field
/// expressions, so `tracing::debug!(path = %p, "...")` shows its field
/// sub-region as uncovered even when the branch ran. Installing this makes
/// those expressions evaluate.
pub struct AlwaysOnSubscriber;

impl tracing::Subscriber for AlwaysOnSubscriber {
    fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
        true
    }
    fn register_callsite(
        &self,
        _metadata: &'static tracing::Metadata<'static>,
    ) -> tracing::subscriber::Interest {
        tracing::subscriber::Interest::always()
    }
    fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        let _ = self.enabled(event.metadata());
    }
    fn enter(&self, _span: &tracing::span::Id) {}
    fn exit(&self, _span: &tracing::span::Id) {}
    fn max_level_hint(&self) -> Option<tracing::metadata::LevelFilter> {
        Some(tracing::metadata::LevelFilter::TRACE)
    }
}

/// Install [`AlwaysOnSubscriber`] as the *thread-local* default for the life
/// of the returned guard, and as the process-global default too.
///
/// The global install is what makes this reliable. `tracing` caches each
/// callsite's interest the first time it is hit; with many test threads, a
/// callsite first reached on a thread without a subscriber could stay
/// disabled, so its field expressions read as uncovered on one OS and not
/// another (seen on Linux CI). With an always-on global default every
/// callsite is enabled on every thread. Test binaries that install a real
/// global subscriber (such as `tests/logging.rs`) must not call this.
pub fn tracing_guard() -> tracing::subscriber::DefaultGuard {
    install_global();
    tracing::subscriber::set_default(AlwaysOnSubscriber)
}

fn install_global() {
    static INSTALLED: OnceLock<()> = OnceLock::new();
    INSTALLED.get_or_init(|| {
        let _ = tracing::subscriber::set_global_default(AlwaysOnSubscriber);
        tracing::callsite::rebuild_interest_cache();
    });
}

/// Serializes tests that swap the process-global panic hook.
pub static PANIC_HOOK_LOCK: Mutex<()> = Mutex::new(());

/// Run `f` with the panic hook silenced, restoring the previous hook after.
/// `f` is expected to catch its own panic (for example with `catch_unwind`).
pub fn with_silenced_panics<T>(f: impl FnOnce() -> T) -> T {
    let _guard = PANIC_HOOK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let out = f();
    std::panic::set_hook(prev);
    out
}

/// Poll `ready` every 2 ms until it returns `true`, panicking with `context`
/// after 30 s.
///
/// Lives here rather than in gated code because the number of times a polling
/// loop's body runs is timing-dependent, and a racy line must not fail the
/// coverage gate.
pub fn wait_until(context: &str, ready: &mut dyn FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !ready() {
        assert!(Instant::now() < deadline, "timed out waiting for {context}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// A step to run while waiting, at most once per `period`, starting with the
/// first call; it is handed how many times it has run.
///
/// Pair it with [`wait_until`] to keep re-making a change (rewriting a file,
/// say) until an OS notification about it arrives, so an event the OS missed
/// under load cannot hang a test. Lives here for the same reason as
/// [`wait_until`]: how often it fires is timing-dependent.
pub fn every(period: Duration, mut step: impl FnMut(u32)) -> impl FnMut() {
    let mut runs = 0;
    let mut last: Option<Instant> = None;
    move || {
        if last.is_none_or(|at| at.elapsed() >= period) {
            last = Some(Instant::now());
            step(runs);
            runs += 1;
        }
    }
}

/// A throwaway project folder, deleted when dropped.
pub struct TempProject {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl TempProject {
    /// An empty project folder with an unpredictable name.
    pub fn new() -> Self {
        let dir = tempfile::tempdir().expect("create a temp dir");
        let root = dir.path().to_path_buf();
        Self { _dir: dir, root }
    }

    /// An empty project folder whose last path component is `name`, so tests
    /// can assert on the project's display name.
    pub fn named(name: &str) -> Self {
        let dir = tempfile::tempdir().expect("create a temp dir");
        let root = dir.path().join(name);
        std::fs::create_dir(&root).expect("create the project folder");
        Self { _dir: dir, root }
    }

    /// The project folder.
    pub fn path(&self) -> &Path {
        &self.root
    }

    /// Add a `.polywright/` directory.
    pub fn with_marker(self) -> Self {
        self.with_dir(".polywright")
    }

    /// Add a directory at `relative`, creating parents as needed.
    pub fn with_dir(self, relative: &str) -> Self {
        std::fs::create_dir_all(self.root.join(relative)).expect("create a directory");
        self
    }

    /// Add a file at `relative` holding `contents`, creating parents as needed.
    pub fn with_file(self, relative: &str, contents: &str) -> Self {
        let path = self.root.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create the file's parent");
        }
        std::fs::write(path, contents).expect("write a file");
        self
    }
}

impl Default for TempProject {
    fn default() -> Self {
        Self::new()
    }
}

/// An in-memory [`eframe::Storage`], so persistence can be tested without
/// touching the user's real settings file.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct FakeStorage {
    /// Every stored key and its value.
    pub values: BTreeMap<String, String>,
    /// How many times `flush` was called.
    pub flushes: usize,
}

impl eframe::Storage for FakeStorage {
    fn get_string(&self, key: &str) -> Option<String> {
        self.values.get(key).cloned()
    }

    fn set_string(&mut self, key: &str, value: String) {
        self.values.insert(key.to_string(), value);
    }

    fn remove_string(&mut self, key: &str) {
        self.values.remove(key);
    }

    fn flush(&mut self) {
        self.flushes += 1;
    }
}

/// A thread-safe log of values a seam was called with: give a clone to the
/// code under test and read the log back afterwards.
pub struct Recorder<T> {
    items: Arc<Mutex<Vec<T>>>,
}

impl<T> Recorder<T> {
    /// An empty recorder.
    pub fn new() -> Self {
        Self {
            items: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Record `item`.
    pub fn push(&self, item: T) {
        self.items
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(item);
    }

    /// Remove and return everything recorded so far.
    pub fn take(&self) -> Vec<T> {
        std::mem::take(&mut *self.items.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// How many items are recorded.
    pub fn len(&self) -> usize {
        self.items.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    /// Whether nothing is recorded.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl<T> Clone for Recorder<T> {
    fn clone(&self) -> Self {
        Self {
            items: Arc::clone(&self.items),
        }
    }
}

impl<T> Default for Recorder<T> {
    fn default() -> Self {
        Self::new()
    }
}

pub mod projects;
