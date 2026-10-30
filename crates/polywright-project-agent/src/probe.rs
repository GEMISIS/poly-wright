//! Measuring what a media model makes, once per machine, before the
//! model is designed.
//!
//! No provider says how long a clip a model makes: a listing carries no
//! length, and a model that is asked for one (Lyria, asked for 60 s)
//! makes what it makes. PolyWright learns a limit when a landing falls
//! short ([`crate::limits`]), but then a first project holds a piece it
//! could never make. So the setup measures first, as its own step
//! ([`CreationStep::MeasureMedia`]) between saving the configuration and
//! designing the model:
//!
//! ```mermaid
//! flowchart LR
//!   save["Save the configuration"] --> measure["Measure the media models"]
//!   measure -->|"one sample per model with no record"| design["Design the model"]
//! ```
//!
//! Every model set up that a project would make a sound or clip with
//! and that has no record in the user's settings
//! ([`limits::unmeasured`]) is given one task: a graph of a single stage
//! on that model, asked for the shortest, cheapest sample (a two-second
//! tone, a two-second clip), its output routed to the `made` region as a
//! media stage's is ([`crate::made::route`]). The tasks run together. A
//! sample's bytes are measured and dropped: nothing lands them, and
//! nothing shows them. What it made is the model's record
//! ([`limits::note_probe`]): a model that made more than the sample asked
//! has shown the most it makes, and the model designer and the design
//! check hold to it.
//!
//! A sample that can't be made (no model, a refusal, a file that can't be
//! read) records nothing, and the step says so; setting up goes on. A
//! model is measured at most once in a session, whatever came of it.

use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::Utc;
use polywright_backend::{RunFile, SpecialistDefinition};
use polywright_context::measure;
use polywright_core::ConversationId;
use polywright_core::capability::limits::{self, Unmeasured};
use polywright_core::capability::overlaps;
use polywright_core::capability::resolve::{Catalog, bare_id};
use polywright_core::task::{RunOutput, TaskRecord, TaskStatus};
use polywright_core::worker::{CreationStep, StepState};
use serde_json::json;

use crate::model_design::PendingModel;
use crate::service::Service;
use crate::slice::setup_args;
use crate::tasks::{After, Caller, Launch};

/// The specialist id of a sample task.
pub(crate) const PROBE: &str = "media-probe";

/// A sample task's part in setting up, before its model's bare name.
pub(crate) const PROBE_PART: &str = "probe:";

/// The length the sample asks, in seconds: the shortest worth asking.
const SAMPLE_SECONDS: f64 = 2.0;

/// The setup waiting on its samples: the model designer's, which starts
/// when the last is in.
#[derive(Debug, Clone)]
pub(crate) struct Measuring {
    /// What the model designer is waiting to be asked.
    pub(crate) pending: PendingModel,
    /// The samples still out, by their part.
    pub(crate) waiting: BTreeMap<String, Unmeasured>,
    /// What each sample came to, one line a model, in the order they were
    /// settled.
    pub(crate) lines: Vec<String>,
}

/// What the sample of `mime` asks, in a few words: nothing but the
/// length, so the model's own limit shows.
fn sample_brief(mime: &str) -> &'static str {
    match mime.starts_with("video/") {
        true => "A two-second clip of a plain white square.",
        false => "A two-second test tone.",
    }
}

/// The sample task's agent, one stage on `model` making `mime`: a media
/// stage that routes what it makes to the `made` region
/// ([`crate::made::route`]) and takes the brief as its task alone.
pub(crate) fn definition(one: &Unmeasured) -> SpecialistDefinition {
    let model = bare_id(&one.model.model);
    let mut graph = json!({
        "title": "PolyWright media sample",
        "description": "Asks one media model for a short sample, to measure what it makes",
        "entry": "sample",
        "inputs": [{
            "name": "task",
            "type": {"kind": "text", "multiline": true},
            "required": true,
            "binds": [{"region": "task"}],
        }],
        "layout": {
            "total_budget_tokens": 0,
            "regions": [{"name": "task", "kind": "pinned", "budget": "2%", "required": true}],
        },
        "stages": [{
            "name": "sample",
            "mode": "output",
            "tools": ["submit_output"],
            "require_output": true,
            "allow_complete": true,
            "model": {"models": [{"model": model}]},
        }],
    });
    crate::made::route(
        &mut graph,
        std::slice::from_ref(&one.model),
        std::slice::from_ref(&one.mime),
    );
    SpecialistDefinition {
        id: PROBE.to_string(),
        name: "Media sample".to_string(),
        description: "Measures what a media model makes".to_string(),
        read_only: true,
        graph,
    }
}

impl Service {
    /// Measure the models `pending`'s design would make media with that
    /// have no record yet, before the model designer runs. `Some` gives
    /// `pending` back when there is nothing to measure; `None` means the
    /// samples are out, and the designer starts when the last is in
    /// ([`Self::probe_over`]).
    ///
    /// Measuring a model's limit once per machine is the one spend
    /// PolyWright makes without a user gesture, by the owner's decision
    /// on 2026-10-30: no provider API exposes the limit, a first project
    /// would otherwise hold a piece nothing can make, and each sample is
    /// the shortest, cheapest one the model makes. Nothing else is
    /// dispatched, created or run from a load or a refresh.
    pub(crate) fn measure_media(self: &Arc<Self>, pending: PendingModel) -> Option<PendingModel> {
        let wanted = self.unmeasured();
        if wanted.is_empty() {
            return Some(pending);
        }
        let names: Vec<String> = wanted
            .iter()
            .map(|one| bare_id(&one.model.model).to_string())
            .collect();
        self.progress(
            CreationStep::MeasureMedia,
            StepState::Running,
            Some(names.join(", ")),
        );
        let home = pending.conversation.clone();
        let waiting: BTreeMap<String, Unmeasured> = wanted
            .into_iter()
            .map(|one| (format!("{PROBE_PART}{}", bare_id(&one.model.model)), one))
            .collect();
        {
            let mut state = self.state();
            state.probed.extend(names);
            state.measuring = Some(Measuring {
                pending,
                waiting: waiting.clone(),
                lines: Vec::new(),
            });
        }
        for (part, one) in &waiting {
            if let Err(why) = self.launch_probe(&home, part, one) {
                self.probe_over(part, Err(why));
            }
        }
        None
    }

    /// The models set up that a project would make a sound or clip with,
    /// that have no record and weren't measured this session
    /// ([`limits::unmeasured`]).
    fn unmeasured(&self) -> Vec<Unmeasured> {
        let Ok(snapshot) = self.snapshot() else {
            return Vec::new();
        };
        let catalog = Catalog {
            models: &snapshot.0,
            providers: &snapshot.1,
            order: &snapshot.2,
        };
        let found = limits::unmeasured(&catalog, &self.unfit_marks(), &self.user_settings().limits);
        let state = self.state();
        let fresh = |one: &Unmeasured| !state.probed.contains(bare_id(&one.model.model));
        found.into_iter().filter(fresh).collect()
    }

    /// Start the sample task `part` for `one`, in `home`'s setup.
    fn launch_probe(
        self: &Arc<Self>,
        home: &ConversationId,
        part: &str,
        one: &Unmeasured,
    ) -> Result<(), String> {
        if let Some(problem) = self.run_problem() {
            return Err(problem);
        }
        // The brief is the title: it is the task a media model is sent.
        let args = setup_args(PROBE, sample_brief(&one.mime), String::new());
        self.launch_task(Launch {
            args,
            definition: definition(one),
            conversation: home.clone(),
            caller: Some(Caller {
                conversation: home.clone(),
                call: format!("setup-{part}"),
                after: After::Setup(part.to_string()),
            }),
            scout: None,
            context: Vec::new(),
            allow: Vec::new(),
            filing: false,
            resolving: None,
        })
        .map(drop)
    }

    /// The sample task `task`, playing `part`, ended: measure what it made.
    pub(crate) fn probe_ended(self: &Arc<Self>, part: &str, task: &TaskRecord) {
        let family = self
            .state()
            .measuring
            .as_ref()
            .and_then(|measuring| measuring.waiting.get(part))
            .map(|one| one.mime.clone());
        let Some(family) = family else {
            return;
        };
        let seconds = self.sample_seconds(task, &family);
        self.probe_over(part, seconds);
    }

    /// How long the sound or clip of `family` that `task` made runs, in
    /// seconds, or why that isn't known.
    fn sample_seconds(&self, task: &TaskRecord, family: &str) -> Result<f64, String> {
        if task.status != TaskStatus::Succeeded {
            return Err(crate::context::status_label(&task.status));
        }
        let outputs = task.result.iter().flat_map(|result| &result.outputs);
        let made: Option<&RunOutput> = outputs.into_iter().find(|out| overlaps(family, &out.mime));
        let (Some(output), Some(run)) = (made, &task.run_id) else {
            return Err("it made no file".to_string());
        };
        let file = match (&output.sha256, output.part) {
            (Some(sha256), true) => RunFile::Blob(sha256.clone()),
            _ => RunFile::Artifact(output.name.clone()),
        };
        let fetched = self.backend.run_file(run.clone(), file);
        let bytes = self
            .runtime
            .block_on(fetched)
            .map_err(|error| format!("its file couldn't be fetched: {error}"))?;
        let facts = measure::facts(&bytes, &output.mime);
        let facts = facts.map_err(|error| format!("its file couldn't be read: {error}"))?;
        facts
            .seconds()
            .ok_or_else(|| "its file has no length".to_string())
    }

    /// The sample `part` came to `seconds` (or why not): record what the
    /// model made, and start the model designer when it was the last one
    /// out.
    fn probe_over(self: &Arc<Self>, part: &str, seconds: Result<f64, String>) {
        let one = {
            let state = self.state();
            let waiting = state.measuring.as_ref().map(|measuring| &measuring.waiting);
            waiting.and_then(|waiting| waiting.get(part)).cloned()
        };
        let Some(one) = one else {
            return;
        };
        let name = bare_id(&one.model.model).to_string();
        let line = match seconds {
            Ok(made) => self.record_probe(&name, made),
            Err(why) => format!("{name}: not measured ({why})"),
        };
        let done = {
            let mut state = self.state();
            let Some(measuring) = state.measuring.as_mut() else {
                return;
            };
            measuring.waiting.remove(part);
            measuring.lines.push(line);
            match measuring.waiting.is_empty() {
                true => state.measuring.take(),
                false => None,
            }
        };
        if let Some(Measuring { pending, lines, .. }) = done {
            self.progress(
                CreationStep::MeasureMedia,
                StepState::Done,
                Some(lines.join("; ")),
            );
            self.start_design(pending);
        }
    }

    /// Keep that the model `name` made `made` seconds of the sample it was
    /// asked, in the user's settings; the line the step says of it.
    fn record_probe(&self, name: &str, made: f64) -> String {
        let mut settings = self.user_settings();
        let at = Utc::now();
        let noted = limits::note_probe(&mut settings.limits, name, (SAMPLE_SECONDS, made), at);
        if noted && let Err(error) = self.settings.save(&settings) {
            self.warn(format!("Could not save your settings: {error}"));
        }
        match noted {
            true => format!("{name}: {made:.1} s"),
            false => format!("{name}: not measured (it already has a record, or made no length)"),
        }
    }
}

#[cfg(test)]
mod tests;
