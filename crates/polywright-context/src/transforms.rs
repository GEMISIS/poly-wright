//! Transforms: typed `shape A -> shape B` steps whose output is a
//! *derived* item.
//!
//! A binding may pipe what it resolves through catalogued transforms
//! (`transform: [tf.thumbnail]`). Each step reads its input items, computes
//! an output, and writes it as a derived item: kind `derived_<name>`
//! (registered on first use, policy derived), linked to its source by
//! `derived_from`, carrying a [`Derivation`](crate::item::Derivation) of the
//! transform, the `key@version` of every input and the params it ran with.
//! Derived items refuse authored edits; only PolyWright ([`Actor::System`],
//! [`Origin::System`]) writes them.
//!
//! | Transform | In | Out | Runs |
//! |---|---|---|---|
//! | `tf.tabulate` | items | `{columns, rows}` | in process |
//! | `tf.series_extract` | items | `{x, y, points}` | in process |
//! | `tf.thumbnail` | image | an image part | in process |
//! | `tf.sprite_frames_split` | sprite sheet | one item per frame, each with an image part | in process |
//! | `tf.image_regions` | image | `{rows}` of labelled boxes | heavy |
//! | `tf.ocr` | image | `{text}` | heavy |
//! | `tf.transcribe` | audio | `{text}` | heavy |
//!
//! # Freshness
//!
//! A derived item is stale when its inputs (or params) are no longer the
//! ones in its derivation. In-process transforms are cheap, so resolving a
//! binding recomputes a stale or missing one. Heavy transforms never run on
//! their own (nothing unattended): resolving shows what is there (or
//! [`ModelSlice::Pending`] when nothing is) and [`Transforms::refresh`], which
//! a person's gesture calls, starts the work through the [`HeavyRunner`].
//!
//! # Heavy runners
//!
//! [`HeavyRunner::start`] gets the transform, its input items and params and
//! a [`Completion`]. It returns a [`JobId`] at once and, when the work ends,
//! calls the completion with the [`Output`] (or a failure message) from any
//! thread. The completion writes the derived item, which the change bus
//! announces; until then the binding resolves to a pending slice.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use panel_spec::binding::Binding;
use panel_spec::catalog::Catalog;
use panel_spec::error::{ErrorCode, PanelError};
use panel_spec::slice::{Actor, ModelSlice, Origin, ViewState};
use serde_json::{Map, Value};

use crate::backend::{ItemStore, StoreError};
use crate::item::{ItemRecord, PartRef};
use crate::kind::{KindCatalog, PartSlot};
use crate::store::{Refusal, Store};

mod chain;
mod derive;
#[cfg(any(test, feature = "test-support"))]
pub mod fake;
mod local;

pub use derive::Freshness;

/// One heavy job a [`HeavyRunner`] started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JobId(pub u64);

impl std::fmt::Display for JobId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "job-{}", self.0)
    }
}

/// A file a transform produced, to be kept as a part of its output item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputFile {
    /// The slot of the output kind it fills.
    pub slot: String,
    /// Its file name, which helps detect its type.
    pub name: String,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

/// One item a transform produced.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OutputItem {
    /// The item's fields.
    pub fields: Map<String, Value>,
    /// The item's files.
    pub files: Vec<OutputFile>,
}

/// What a transform produced: one item, or (for a gallery) one per member
/// in order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Output {
    /// The items.
    pub items: Vec<OutputItem>,
}

/// Why a transform did not produce its output.
#[derive(Debug, thiserror::Error)]
pub enum TransformError {
    /// No transform has this id.
    #[error("there is no transform {0:?}")]
    Unknown(String),
    /// The input is not what the transform takes.
    #[error("{0}")]
    Input(String),
    /// The params are not usable.
    #[error("{0}")]
    Config(String),
    /// The work itself failed.
    #[error("{0}")]
    Failed(String),
    /// A heavy transform was asked to run in process.
    #[error("{0} runs as a background job")]
    Heavy(String),
    /// A heavy transform has no runner to start it.
    #[error("no runner is set up for {0}")]
    NoRunner(String),
    /// Writing the derived item was refused.
    #[error(transparent)]
    Store(#[from] Refusal),
}

impl From<StoreError> for TransformError {
    fn from(error: StoreError) -> Self {
        TransformError::Store(Refusal::from(error))
    }
}

impl From<TransformError> for PanelError {
    fn from(error: TransformError) -> Self {
        let code = match &error {
            TransformError::Store(refusal) => return refusal.panel_error(),
            TransformError::Input(_) => ErrorCode::ShapeMismatch,
            _ => ErrorCode::BindingUnresolvable,
        };
        PanelError::new(code, error.to_string())
    }
}

impl From<StoreError> for PanelError {
    fn from(error: StoreError) -> Self {
        TransformError::from(error).into()
    }
}

/// What an in-process transform reads.
pub struct Context<'a> {
    /// The input items, in binding order.
    pub items: &'a [ItemRecord],
    /// The step's params.
    pub config: &'a Map<String, Value>,
    /// The asset slot the binding named, when it did.
    pub slot: Option<&'a str>,
    /// The kinds.
    pub catalog: &'a KindCatalog,
    /// Where the items' files are.
    backend: &'a dyn ItemStore,
}

impl Context<'_> {
    /// The bytes of `part`: the project file, else the blob cache.
    pub fn bytes(&self, part: &PartRef) -> Result<Vec<u8>, TransformError> {
        if let Ok(Some(bytes)) = self.backend.read_file(&part.path) {
            return Ok(bytes);
        }
        match self.backend.load_blob(&part.blob.sha256) {
            Ok(Some(bytes)) => Ok(bytes),
            _ => Err(TransformError::Input(format!(
                "the file {} can't be read",
                part.path
            ))),
        }
    }

    /// The only input item, which `what` needs exactly one of.
    pub fn one(&self, what: &str) -> Result<&ItemRecord, TransformError> {
        match self.items {
            [one] => Ok(one),
            other => Err(TransformError::Input(format!(
                "{what} takes one item, not {}",
                other.len()
            ))),
        }
    }

    /// The part of `item` whose type `pattern` covers: the named slot's
    /// when the binding named one, else the first that fits.
    pub fn part<'i>(
        &self,
        item: &'i ItemRecord,
        pattern: &str,
    ) -> Result<&'i PartRef, TransformError> {
        let patterns = [pattern.to_owned()];
        item.parts
            .iter()
            .filter(|part| self.slot.is_none_or(|slot| part.slot == slot))
            .find(|part| part.blob.mime_type.matches_any(&patterns))
            .ok_or_else(|| TransformError::Input(format!("{} has no {pattern} file", item.key())))
    }
}

/// A transform: reads input items, produces output items.
pub trait Transform: Send + Sync {
    /// The catalogued id (`tf.thumbnail`).
    fn id(&self) -> &str;
    /// The slots its output items' files go in.
    fn slots(&self) -> Vec<PartSlot> {
        Vec::new()
    }
    /// Whether it makes one output item per member (a gallery).
    fn many(&self) -> bool {
        false
    }
    /// Whether it runs as a background job rather than in process.
    fn heavy(&self) -> bool {
        false
    }
    /// Compute the output; a heavy transform is run by its [`HeavyRunner`]
    /// instead and refuses here.
    fn run(&self, cx: &Context<'_>) -> Result<Output, TransformError>;
}

/// The call a [`HeavyRunner`] makes, from any thread, when a job ends.
pub type Completion = Box<dyn FnOnce(Result<Output, String>) + Send>;

/// What a [`HeavyRunner`] is asked to do.
#[derive(Debug, Clone)]
pub struct HeavyRequest {
    /// The transform's id.
    pub transform: String,
    /// Its input items.
    pub inputs: Vec<ItemRecord>,
    /// Its params.
    pub config: Map<String, Value>,
    /// The asset slot the binding named.
    pub slot: Option<String>,
}

/// Runs heavy transforms as background jobs (Leviath tasks, in the app).
///
/// `start` must not block on the work: it returns the job's id, and when
/// the work ends the runner calls `done` exactly once, from any thread,
/// with the output or a failure message. Dropping `done` unanswered fails
/// the job, so the next refresh starts it again; a job that never answers
/// at all is given up on after [`Transforms::with_timeout`]'s time.
pub trait HeavyRunner: Send + Sync {
    /// Start `request`; `done` delivers its outcome later.
    fn start(&self, request: HeavyRequest, done: Completion) -> Result<JobId, String>;
}

/// How long a heavy job may run before a refresh may start it again.
pub const HEAVY_TIMEOUT: Duration = Duration::from_secs(60 * 60);

/// One job computing a derived group.
#[derive(Debug, Clone, Copy)]
struct Run {
    /// Which start it was, so a job another took the place of changes
    /// nothing.
    generation: u64,
    /// When it started.
    started: Instant,
}

/// What the engine remembers between calls.
#[derive(Default)]
struct State {
    /// The derived groups a job is computing.
    running: BTreeMap<String, Run>,
    /// Failure messages by derived group, until the next refresh.
    failed: BTreeMap<String, String>,
    /// The generation the next start takes.
    next: u64,
}

/// The transforms: a registry of [`Transform`]s keyed by catalog id, the
/// catalog their shapes are checked against and a [`HeavyRunner`].
///
/// [`Transforms::resolve`] resolves a binding with transform steps (what
/// [`Store::resolve_with`] calls); [`Transforms::refresh`] is the explicit
/// "run it again" a heavy transform needs.
pub struct Transforms {
    /// The shapes steps are checked against.
    catalog: Catalog,
    /// The transforms by id.
    registry: BTreeMap<String, Arc<dyn Transform>>,
    /// Starts heavy jobs.
    runner: Option<Arc<dyn HeavyRunner>>,
    /// Running and failed jobs.
    state: Arc<Mutex<State>>,
    /// How long a job may run before it is given up on.
    timeout: Duration,
}

impl Default for Transforms {
    fn default() -> Self {
        Self::new(Catalog::builtin())
    }
}

impl Transforms {
    /// The six built-in transforms over `catalog`, with no heavy runner.
    pub fn new(catalog: Catalog) -> Self {
        let mut transforms = Self {
            catalog,
            registry: BTreeMap::new(),
            runner: None,
            state: Arc::default(),
            timeout: HEAVY_TIMEOUT,
        };
        for transform in local::builtin() {
            transforms.register(transform);
        }
        transforms
    }

    /// The same, started by `runner` when a heavy one runs.
    pub fn with_runner(mut self, runner: Arc<dyn HeavyRunner>) -> Self {
        self.runner = Some(runner);
        self
    }

    /// The same, giving up on a heavy job that has not answered after
    /// `timeout` (an hour, [`HEAVY_TIMEOUT`], unless set): a refresh then
    /// starts it again, and its late answer is passed over.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Add (or replace) `transform`.
    pub fn register(&mut self, transform: Arc<dyn Transform>) {
        self.registry.insert(transform.id().to_owned(), transform);
    }

    /// The ids of the transforms there are.
    pub fn ids(&self) -> Vec<String> {
        self.registry.keys().cloned().collect()
    }

    /// `binding` resolved as [`Store::resolve`] does, its transform steps
    /// run: an in-process step that is stale or missing is computed now, a
    /// heavy one never is. A heavy step with nothing to show resolves to
    /// [`ModelSlice::Pending`].
    pub fn resolve(
        &self,
        store: &Store,
        binding: &Binding,
        view: &ViewState,
        named: &BTreeMap<String, Binding>,
    ) -> Result<ModelSlice, PanelError> {
        store.resolve_with(binding, view, named, self)
    }

    /// Run `binding`'s steps, starting every heavy one that is missing or
    /// stale: the explicit refresh. Returns the jobs it started.
    pub fn refresh(
        &self,
        store: &Store,
        binding: &Binding,
        view: &ViewState,
        named: &BTreeMap<String, Binding>,
    ) -> Result<Vec<JobId>, PanelError> {
        let report = chain::inspect(self, store, binding, view, named, chain::Mode::Refresh)?;
        Ok(report.started)
    }

    /// How fresh each of `binding`'s steps is, with nothing computed or
    /// started.
    pub fn freshness(
        &self,
        store: &Store,
        binding: &Binding,
        view: &ViewState,
        named: &BTreeMap<String, Binding>,
    ) -> Result<Vec<(String, Freshness)>, PanelError> {
        let report = chain::inspect(self, store, binding, view, named, chain::Mode::Inspect)?;
        Ok(report.steps)
    }

    /// Run `steps` over `slice`, what `base` resolved to; what
    /// [`Store::resolve_with`] calls for a binding with steps.
    pub(crate) fn apply(
        &self,
        store: &Store,
        catalog: &KindCatalog,
        base: &Binding,
        slice: ModelSlice,
        steps: &[panel_spec::binding::TransformStep],
    ) -> Result<ModelSlice, PanelError> {
        let report = chain::walk(
            self,
            store,
            catalog,
            base,
            slice,
            steps,
            chain::Mode::Resolve,
        )?;
        Ok(report.slice)
    }

    /// What the engine remembers, whatever panicked while holding it.
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The actor and origin every derived write carries.
    fn writer() -> (Actor, Origin) {
        (Actor::System, Origin::System)
    }
}

#[cfg(test)]
mod tests;
