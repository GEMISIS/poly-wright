//! Heavy transforms as Leviath tasks: `tf.image_regions`, `tf.ocr` and
//! `tf.transcribe`.
//!
//! A binding's heavy step never runs on its own: it shows what is there
//! (pending when nothing is) until a person's Refresh
//! ([`PanelCommand::Refresh`](polywright_core::worker::PanelCommand)) starts
//! it through the [`LeviathRunner`]. The runner returns at once and, off
//! the worker's thread, starts the media reader
//! ([`polywright_agents::media_reader`]) as a task in the open conversation,
//! the step's input item handed to it as any dispatch hands its items (its
//! file attached). Its model is one Leviath's catalog says reads the file's
//! type, as the capability check picks it, named bare so Leviath routes it
//! on the user's own providers. When the task ends, its JSON answer is the
//! step's output, and the derived item it makes is announced like any
//! change; a failed task, or one with no answer of the step's shape, is the
//! step's failure. Either way the runner answers exactly once: from the
//! task's end ([`Service::heavy_ended`]), with no thread waiting on it
//! meanwhile, or when the host stops first.
//!
//! A double Refresh starts one task: the transforms start a step only when
//! none is running for it, and Refreshes are taken one at a time, so the
//! second sees the first's running.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

use polywright_backend::tools::DispatchArgs;
use polywright_context::transforms::{
    Completion, HeavyRequest, HeavyRunner, JobId, Output, OutputItem, Transforms,
};
use polywright_core::TaskId;
use polywright_core::capability::resolve::bare_id;
use polywright_core::capability::{CapabilityStatus, ContentNeed, Direction};
use polywright_core::task::{TaskRecord, TaskStatus};
use polywright_core::worker::SliceRequest;
use serde_json::{Value, json};

use super::lock;
use crate::service::Service;
use crate::tasks::Launch;

/// Why a heavy step's job ends when the host stops before its task.
pub(crate) const CLOSED: &str = "PolyWright closed before the task ended";

/// The heavy steps' tasks still going, each with its transform and the
/// answer its job waits for.
#[derive(Default)]
pub(crate) struct Waiting(Mutex<BTreeMap<TaskId, (String, Completion)>>);

impl std::fmt::Debug for Waiting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let tasks: Vec<TaskId> = lock(&self.0).keys().cloned().collect();
        f.debug_tuple("Waiting").field(&tasks).finish()
    }
}

/// What a heavy transform reads, what its task asks, and the shape of the
/// answer; `None` for a transform that isn't heavy.
pub(crate) fn ask(transform: &str) -> Option<(&'static str, &'static str, Value)> {
    let text = json!({
        "type": "object",
        "properties": {"text": {"type": "string"}},
        "required": ["text"]
    });
    match transform {
        "tf.image_regions" => Some((
            "image/*",
            "Find the distinct regions of the attached picture (objects, figures, panels, \
             labelled areas). Hand back {\"rows\": [{\"label\", \"x\", \"y\", \"w\", \"h\"}]}: \
             each region's label in a few words and its box in pixels from the top left.",
            json!({
                "type": "object",
                "properties": {"rows": {"type": "array", "items": {
                    "type": "object",
                    "properties": {
                        "label": {"type": "string"},
                        "x": {"type": "number"}, "y": {"type": "number"},
                        "w": {"type": "number"}, "h": {"type": "number"}
                    },
                    "required": ["label", "x", "y", "w", "h"]
                }}},
                "required": ["rows"]
            }),
        )),
        "tf.ocr" => Some((
            "image/*",
            "Read all the text in the attached picture, in reading order, lines as they are. \
             Hand back {\"text\"}: an empty text when it has none.",
            text,
        )),
        "tf.transcribe" => Some((
            "audio/*",
            "Transcribe the words spoken or sung in the attached recording, in order. Hand back \
             {\"text\"}: an empty text when there are none.",
            text,
        )),
        _ => None,
    }
}

/// `answer`, a media reader's, as the step's output: one item whose fields
/// are the answer, when it is the shape the step asks for.
pub(crate) fn output(transform: &str, answer: &str) -> Result<Output, String> {
    let value: Value = serde_json::from_str(answer.trim())
        .map_err(|error| format!("the media reader's answer isn't JSON: {error}"))?;
    let fits = match transform {
        "tf.image_regions" => value["rows"].is_array(),
        _ => value["text"].is_string(),
    };
    match (fits, value) {
        (true, Value::Object(fields)) => Ok(Output {
            items: vec![OutputItem {
                fields,
                files: Vec::new(),
            }],
        }),
        (_, value) => Err(format!(
            "the media reader's answer isn't what {transform} makes: {value}"
        )),
    }
}

/// Runs heavy transforms as media reader tasks.
pub(crate) struct LeviathRunner {
    /// The service the tasks run in.
    service: Weak<Service>,
    /// The last job's number.
    jobs: AtomicU64,
}

impl LeviathRunner {
    /// A runner for `service`.
    pub(crate) fn new(service: Weak<Service>) -> Self {
        Self {
            service,
            jobs: AtomicU64::new(0),
        }
    }
}

impl HeavyRunner for LeviathRunner {
    fn start(&self, request: HeavyRequest, done: Completion) -> Result<JobId, String> {
        let service = self
            .service
            .upgrade()
            .ok_or_else(|| "PolyWright is closing".to_owned())?;
        if ask(&request.transform).is_none() {
            return Err(format!("{} doesn't run as a task", request.transform));
        }
        let job = JobId(self.jobs.fetch_add(1, Ordering::SeqCst) + 1);
        service.spawn(Box::new(move |service| service.start_heavy(&request, done)));
        Ok(job)
    }
}

impl Service {
    /// The transforms panels resolve their bindings with: the six, the
    /// heavy ones run by a [`LeviathRunner`] once the panel host started.
    pub(crate) fn transforms(&self) -> &Transforms {
        self.panels.transforms.get_or_init(|| {
            let transforms = Transforms::default();
            match self.panels.service.get() {
                Some(weak) => transforms.with_runner(Arc::new(LeviathRunner::new(weak.clone()))),
                None => transforms,
            }
        })
    }

    /// Refresh: start the heavy steps of `panel`'s `requests` that are
    /// missing or stale, then send the slices again (pending until their
    /// tasks end). Only a person's gesture asks for it.
    pub(crate) fn refresh_heavy(&self, panel: &str, requests: Vec<SliceRequest>) {
        let named = self.named(panel);
        // One Refresh at a time: whether a step runs is looked at and its
        // job started together, so a double press starts one.
        let one_at_a_time = lock(&self.panels.refreshing);
        for request in &requests {
            let started =
                self.transforms()
                    .refresh(self.model(), &request.binding, &request.state, &named);
            if let Err(error) = started {
                self.warn(format!("That couldn't be refreshed: {}", error.message));
            }
        }
        drop(one_at_a_time);
        self.resolve_slices(panel, requests);
    }

    /// Start `request`, a heavy step, as a media reader task; `done` hears
    /// its answer when the task ends ([`Service::heavy_ended`]), or why it
    /// couldn't start.
    pub(crate) fn start_heavy(self: &Arc<Self>, request: &HeavyRequest, done: Completion) {
        let task = match self.launch_heavy(request) {
            Ok(task) => task,
            Err(why) => return done(Err(why)),
        };
        let waiting = (request.transform.clone(), done);
        lock(&self.panels.heavy.0).insert(task.clone(), waiting);
        // It may have ended before it was waited for, or the host stopped.
        let record = self.task_record(&task);
        record.iter().for_each(|record| self.heavy_ended(record));
        if self.panels.stopped() {
            self.heavy_closed();
        }
    }

    /// `record`'s task ended, if it did: the heavy step waiting for it
    /// hears its answer, once.
    pub(crate) fn heavy_ended(&self, record: &TaskRecord) {
        if !record.status.is_terminal() {
            return;
        }
        let Some((transform, done)) = lock(&self.panels.heavy.0).remove(&record.id) else {
            return;
        };
        let answer = match &record.status {
            TaskStatus::Succeeded => {
                let summary = record.result.as_ref().map(|result| result.summary.as_str());
                output(&transform, summary.unwrap_or_default())
            }
            status => Err(format!("its task ended without an answer ({status:?})")),
        };
        done(answer);
    }

    /// The host stopped: every heavy step still waiting fails.
    pub(crate) fn heavy_closed(&self) {
        let waiting = std::mem::take(&mut *lock(&self.panels.heavy.0));
        for (_, done) in waiting.into_values() {
            done(Err(CLOSED.to_owned()));
        }
    }

    /// Launch `request`, a heavy step, as a media reader task: its id.
    pub(crate) fn launch_heavy(self: &Arc<Self>, request: &HeavyRequest) -> Result<TaskId, String> {
        let (family, task, schema) =
            ask(&request.transform).ok_or_else(|| format!("{} isn't heavy", request.transform))?;
        let input = request
            .inputs
            .first()
            .ok_or_else(|| format!("{} has no item to read", request.transform))?;
        let mime = input
            .parts
            .iter()
            .filter(|part| request.slot.as_ref().is_none_or(|slot| part.slot == *slot))
            .map(|part| part.blob.mime_type.to_string())
            .find(|mime| polywright_core::capability::matches(family, mime))
            .unwrap_or_else(|| family.to_owned());
        let need = ContentNeed {
            mime,
            direction: Direction::Read,
            why: format!("{} reads it", request.transform),
            purpose: None,
        };
        let model = match self.capability_status(std::slice::from_ref(&need))? {
            CapabilityStatus::Available { route } => bare_id(&route.model).to_owned(),
            _ => {
                return Err(format!(
                    "No model you set up reads {family} files, so {} can't run. Connect one in \
                     Leviath, then refresh.",
                    request.transform
                ));
            }
        };
        let conversation = self.state().current.clone();
        let conversation = conversation.unwrap_or_else(|| self.open_conversation());
        let key = input.key().to_string();
        let args = DispatchArgs {
            copy: Vec::new(),
            repairing: None,
            specialist: polywright_agents::MEDIA_READER_ID.to_owned(),
            title: format!("{} on {key}", request.transform),
            task: task.to_owned(),
            constraints: Vec::new(),
            acceptance: Vec::new(),
            live_view: false,
            items: vec![key],
            target: None,
            new_panels: Vec::new(),
            focus: None,
            ambiguous: false,
            animation: None,
            slot: None,
            count: None,
            missing: false,
            file: None,
            inputs: Default::default(),
        };
        let models = self.reader_models(model, &need);
        let definition = polywright_agents::media_reader::media_reader(&models, schema);
        let launched = self.launch_task(Launch {
            args,
            definition,
            conversation,
            caller: None,
            scout: None,
            context: Vec::new(),
            allow: Vec::new(),
            filing: false,
            resolving: None,
        })?;
        Ok(launched)
    }
}

#[cfg(test)]
mod tests;
