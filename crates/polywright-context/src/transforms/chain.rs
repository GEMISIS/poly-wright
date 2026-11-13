//! Running a binding's transform steps: typing each against the catalog,
//! then computing, looking up or (when asked) starting each one's derived
//! item.

use std::collections::BTreeMap;

use panel_spec::binding::{Binding, TransformStep};
use panel_spec::catalog::TransformSpec;
use panel_spec::error::{ErrorCode, PanelError};
use panel_spec::shape::{Shape, matches};
use panel_spec::slice::{ModelSlice, SliceItem, ViewState};

use super::derive::{Freshness, Target, kinds};
use super::{Context, HeavyRequest, JobId, Run, State, TransformError, Transforms};
use crate::item::ItemRecord;
use crate::kind::KindCatalog;
use crate::query::slice_item;
use crate::store::Store;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

/// What a walk down the steps may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    /// Compute in-process steps; never start heavy ones.
    Resolve,
    /// Compute in-process steps and start every heavy one that needs it.
    Refresh,
    /// Compute nothing: only say how fresh each step is.
    Inspect,
}

/// What a walk found.
pub(super) struct Report {
    /// The slice after the last step reached.
    pub slice: ModelSlice,
    /// Each step reached and how fresh it is.
    pub steps: Vec<(String, Freshness)>,
    /// The jobs started.
    pub started: Vec<JobId>,
}

/// A binding that can't be resolved, saying `message`.
fn unresolvable(message: impl Into<String>) -> PanelError {
    PanelError::new(ErrorCode::BindingUnresolvable, message)
}

/// `binding` resolved as [`Store::resolve`] does, then walked down its
/// steps in `mode`.
pub(super) fn inspect(
    transforms: &Transforms,
    store: &Store,
    binding: &Binding,
    view: &ViewState,
    named: &BTreeMap<String, Binding>,
    mode: Mode,
) -> Result<Report, PanelError> {
    let mut base = binding.clone();
    base.transform.clear();
    let slice = store.resolve(&base, view, named)?;
    let catalog = kinds(store)?;
    walk(
        transforms,
        store,
        &catalog,
        &base,
        slice,
        &binding.transform,
        mode,
    )
}

/// What a step reads from a slice.
struct Input<'a> {
    /// The items it reads.
    items: Vec<&'a SliceItem>,
    /// The asset slot the binding named.
    slot: Option<&'a str>,
    /// The shapes the slice can be taken as.
    shapes: Vec<Shape>,
}

/// What `slice` offers a step: nothing, for a slice that is no items.
fn classify(slice: &ModelSlice) -> Input<'_> {
    let (items, slot, shapes) = match slice {
        ModelSlice::Item { item } => {
            let mut shapes = vec![Shape::any_record(), Shape::collection(Shape::any_record())];
            let pictures = item.parts.iter().filter_map(|p| p.mime.as_deref());
            shapes.extend(pictures.map(Shape::asset));
            (vec![item], None, shapes)
        }
        ModelSlice::Asset { item, slot } => {
            // What a view of the bare slot shows (a sprite's sheet), not its
            // first file (the index).
            let mime = item.media_part(slot).and_then(|p| p.mime.as_deref());
            let shapes = mime.map(Shape::asset).into_iter().collect();
            (vec![item], Some(slot.as_str()), shapes)
        }
        ModelSlice::Collection { items } => (
            items.iter().collect(),
            None,
            vec![Shape::collection(Shape::any_record())],
        ),
        _ => (Vec::new(), None, Vec::new()),
    };
    Input {
        items,
        slot,
        shapes,
    }
}

/// The records of `items`.
fn load(store: &Store, items: &[&SliceItem]) -> Result<Vec<ItemRecord>, PanelError> {
    let mut records = Vec::new();
    for item in items {
        let key = crate::item::ItemKey::parse(&item.key).map_err(unresolvable)?;
        let record = store.backend().load_item(&key)?;
        records.push(record.ok_or_else(|| unresolvable(format!("there is no item {key}")))?);
    }
    Ok(records)
}

/// The error for a step whose input is not what it takes.
fn mismatch(transforms: &Transforms, spec: &TransformSpec, actual: &[Shape]) -> PanelError {
    let shown: Vec<String> = actual.iter().map(Shape::to_string).collect();
    let fits: Vec<String> = transforms
        .catalog
        .transforms
        .values()
        .filter(|other| {
            actual
                .iter()
                .any(|shape| matches(&other.input, shape).is_ok())
        })
        .map(|other| other.id.clone())
        .collect();
    PanelError::new(
        ErrorCode::ShapeMismatch,
        format!(
            "{} takes {}, not {}",
            spec.id,
            spec.input,
            shown.join(" or ")
        ),
    )
    .expected(spec.input.to_string())
    .actual(shown.join(" or "))
    .suggest(fits)
}

/// `slice`, the derived `records` as a view sees them.
fn slice_of(
    records: &[ItemRecord],
    many: bool,
    pending: bool,
    store: &Store,
    catalog: &KindCatalog,
) -> ModelSlice {
    let root = store.root();
    let mut items: Vec<_> = records
        .iter()
        .map(|r| slice_item(r, catalog, root.as_deref()))
        .collect();
    for item in &mut items {
        item.pending = pending;
    }
    match (many, items.pop()) {
        (false, Some(item)) => ModelSlice::Item { item },
        (_, last) => {
            items.extend(last);
            ModelSlice::Collection { items }
        }
    }
}

/// Walk `steps` over `slice`, the resolution of `base`.
pub(super) fn walk(
    transforms: &Transforms,
    store: &Store,
    catalog: &KindCatalog,
    base: &Binding,
    mut slice: ModelSlice,
    steps: &[TransformStep],
    mode: Mode,
) -> Result<Report, PanelError> {
    let mut report = Report {
        slice: ModelSlice::Pending,
        steps: Vec::new(),
        started: Vec::new(),
    };
    let mut previous: Option<Shape> = None;
    let mut anchor = serde_json::to_string(&base.to_value()).unwrap_or_default();
    for step in steps {
        if matches!(slice, ModelSlice::Empty { .. } | ModelSlice::Pending) {
            break;
        }
        let spec = transforms.catalog.transform(&step.id).ok_or_else(|| {
            unresolvable(format!("there is no transform {:?}", step.id))
                .suggest(transforms.catalog.near_transforms(&step.id))
        })?;
        let transform = transforms
            .registry
            .get(&step.id)
            .ok_or_else(|| unresolvable(format!("{} has no implementation", step.id)))?;
        let input = classify(&slice);
        let shapes = match &previous {
            Some(shape) => vec![shape.clone()],
            None => input.shapes,
        };
        if !shapes.iter().any(|s| matches(&spec.input, s).is_ok()) {
            return Err(mismatch(transforms, spec, &shapes));
        }
        let slot = input.slot.map(str::to_owned);
        let records = load(store, &input.items)?;
        if let [only] = records.as_slice()
            && previous.is_none()
        {
            anchor = format!("{}#{}", only.key(), slot.as_deref().unwrap_or(""));
        }
        let target = Target::new(store, transform, &anchor, &records, &step.params)?;
        let existing = target.existing()?;
        let state = transforms.freshness_of(&target.group, target.is_fresh(&existing), &existing);
        report.steps.push((step.id.clone(), state.clone()));
        if mode == Mode::Inspect {
            if state != Freshness::Fresh {
                return Ok(report);
            }
            // A fresh step's output feeds the next without computing.
            slice = slice_of(&existing, transform.many(), false, store, catalog);
            previous = Some(spec.output.clone());
            anchor = target.group;
            continue;
        }
        let outcome = if transform.heavy() {
            let request = HeavyRequest {
                transform: step.id.clone(),
                inputs: records.clone(),
                config: step.params.clone(),
                slot,
            };
            transforms.heavy_step(&target, &state, existing, request, mode)?
        } else {
            let cx = Context {
                items: &records,
                config: &step.params,
                slot: slot.as_deref(),
                catalog,
                backend: store.backend(),
            };
            let made = target.ensure(&cx)?;
            Heavy::Ready(made, false)
        };
        let (made, pending) = match outcome {
            Heavy::Ready(made, pending) => (made, pending),
            Heavy::Started(job, made) => {
                report.started.push(job);
                (made, true)
            }
            Heavy::Waiting(made) => (made, true),
        };
        if made.is_empty() {
            return Ok(report);
        }
        slice = slice_of(&made, transform.many(), pending, store, catalog);
        previous = Some(spec.output.clone());
        anchor = target.group;
        if pending {
            report.slice = slice;
            return Ok(report);
        }
    }
    report.slice = slice;
    Ok(report)
}

/// What a step produced.
pub(super) enum Heavy {
    /// These derived items (pending while a job refreshes them).
    Ready(Vec<ItemRecord>, bool),
    /// A job was started; these derived items (maybe none) are what is
    /// there meanwhile.
    Started(JobId, Vec<ItemRecord>),
    /// A job is running; these derived items (maybe none) are there.
    Waiting(Vec<ItemRecord>),
}

impl Transforms {
    /// How fresh a step with `group` is.
    pub(super) fn freshness_of(
        &self,
        group: &str,
        fresh: bool,
        existing: &[ItemRecord],
    ) -> Freshness {
        let state = self.lock();
        if state.running.get(group).is_some_and(|run| self.live(run)) {
            Freshness::Running
        } else if let Some(message) = state.failed.get(group) {
            Freshness::Failed(message.clone())
        } else if existing.is_empty() {
            Freshness::Absent
        } else if fresh {
            Freshness::Fresh
        } else {
            Freshness::Stale
        }
    }

    /// A heavy step in `mode`: what is there, and a job started when the
    /// mode is a refresh and the step needs one.
    fn heavy_step(
        &self,
        target: &Target,
        state: &Freshness,
        existing: Vec<ItemRecord>,
        request: HeavyRequest,
        mode: Mode,
    ) -> Result<Heavy, PanelError> {
        match (state, mode) {
            (Freshness::Fresh, _) => Ok(Heavy::Ready(existing, false)),
            (Freshness::Running, _) => Ok(Heavy::Waiting(existing)),
            (Freshness::Failed(message), Mode::Resolve) => Err(unresolvable(message.clone())),
            (Freshness::Stale, Mode::Resolve) => Ok(Heavy::Ready(existing, false)),
            (_, Mode::Refresh) => Ok(self.start(target, request, existing)?),
            _ => Ok(Heavy::Waiting(Vec::new())),
        }
    }

    /// Whether `run` is still in its time.
    fn live(&self, run: &Run) -> bool {
        run.started.elapsed() < self.timeout
    }

    /// Start `request` for `target`'s derived item, `existing` meanwhile;
    /// only waiting for it when a job is computing it already. The check
    /// and the claim are one step, so two refreshes that both found it
    /// idle start one job.
    pub(super) fn start(
        &self,
        target: &Target,
        request: HeavyRequest,
        existing: Vec<ItemRecord>,
    ) -> Result<Heavy, TransformError> {
        let runner = self
            .runner
            .as_ref()
            .ok_or_else(|| TransformError::NoRunner(request.transform.clone()))?;
        let generation = {
            let mut state = self.lock();
            if state
                .running
                .get(&target.group)
                .is_some_and(|run| self.live(run))
            {
                return Ok(Heavy::Waiting(existing));
            }
            let generation = state.next;
            state.next += 1;
            state.failed.remove(&target.group);
            let run = Run {
                generation,
                started: Instant::now(),
            };
            state.running.insert(target.group.clone(), run);
            generation
        };
        let launched = Arc::new(AtomicBool::new(false));
        let mut landing = Landing {
            state: Arc::clone(&self.state),
            target: target.clone(),
            sources: request.inputs.clone(),
            generation,
            launched: Arc::clone(&launched),
            answered: false,
        };
        let done = Box::new(move |outcome: Result<super::Output, String>| {
            landing.answer(outcome);
        });
        // A runner that will not start the job drops its completion, which
        // leaves the step as it was: not running, and not failed.
        let job = runner
            .start(request, done)
            .map_err(TransformError::Failed)?;
        launched.store(true, Ordering::SeqCst);
        Ok(Heavy::Started(job, existing))
    }
}

/// A started job's completion: it writes the job's output (or records its
/// failure), unless another job took its place, and fails the job when it
/// is dropped unanswered.
struct Landing {
    /// The engine's running and failed jobs.
    state: Arc<Mutex<State>>,
    /// Where the output goes.
    target: Target,
    /// The inputs it was computed from.
    sources: Vec<ItemRecord>,
    /// Which start it was.
    generation: u64,
    /// Whether the runner took the job (one it refused fails nothing).
    launched: Arc<AtomicBool>,
    /// Whether it was answered.
    answered: bool,
}

impl Landing {
    /// The engine's state, whatever panicked while holding it.
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether this job still computes its group.
    fn current(&self, state: &State) -> bool {
        state
            .running
            .get(&self.target.group)
            .is_some_and(|run| run.generation == self.generation)
    }

    /// The job ended with `outcome`.
    fn answer(&mut self, outcome: Result<super::Output, String>) {
        self.answered = true;
        if !self.current(&self.lock()) {
            return;
        }
        let landed = outcome
            .map_err(TransformError::Failed)
            .and_then(|output| self.target.write(&output, &self.sources));
        self.end(landed.err().map(|error| error.to_string()));
    }

    /// Stop running the group, failed with `message` when given, if this
    /// job still computes it.
    fn end(&self, message: Option<String>) {
        let mut state = self.lock();
        if !self.current(&state) {
            return;
        }
        state.running.remove(&self.target.group);
        if let Some(message) = message {
            state.failed.insert(self.target.group.clone(), message);
        }
    }
}

impl Drop for Landing {
    fn drop(&mut self) {
        if !self.answered {
            let lost = self.launched.load(Ordering::SeqCst);
            self.end(
                lost.then(|| "the job ended without an answer; refresh to run it again".to_owned()),
            );
        }
    }
}

#[cfg(test)]
mod tests;
