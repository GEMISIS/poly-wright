//! Which model a task's stage ran on, as far as that is certain.
//!
//! A stage lists its models in order, and Leviath moves a call to the next
//! one when the one it was on fails at run time (a rate limit, a provider
//! that is down, a refusal). So the model a stage started on, or the first
//! it lists, need not be the one that made what it wrote. What a take
//! teaches of a model ([`crate::limits`]) is laid only to a model that
//! certainly made it ([`Service::ran_on`]):
//!
//! - the run's own record, when every answer the stage got in that run
//!   came from one model ([`Service::answered_on`]). Nothing in the record
//!   ties a file to the try that made it, so a stage that answered on two
//!   models in one run names none: that is an answer, and nothing is
//!   learned from its takes;
//! - when the record can't say (a task with no run, a read that fails, a
//!   Leviath that keeps no such record, a stage no try of which answered),
//!   the one model the stage could have run on, when its list holds
//!   exactly one ([`Service::only_listed`]).
//!
//! Anything else is `None`, and nothing is learned: a guess recorded
//! against a model is the very mistake this avoids. Names are folded to
//! the bare name the records are kept by; no provider is read from them.
//!
//! A finished run's record does not change, so what it said for a stage
//! is kept ([`Answers`]) and asked once however many of its takes land;
//! every caller asks once the task's run has ended (as it lands, or after).
//! A read that failed is not kept.

use std::collections::VecDeque;
use std::sync::Mutex;

use polywright_core::capability::resolve::bare_id;
use polywright_core::specialist::stage_models;
use polywright_core::task::TaskRecord;

use crate::designing::Ready;
use crate::service::Service;

/// How many runs' stages' answers are kept: the oldest goes first.
pub(crate) const KEPT_ANSWERS: usize = 64;

/// What a run's record says of the models that answered one stage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Said {
    /// Every answer came from this model, by its bare name.
    Named(String),
    /// Answers came from more than one model, so which made what can't be
    /// told.
    Several,
    /// The record says nothing of it: no answered try, or more than is
    /// read.
    Silent,
}

/// What finished runs' records said, by run and stage, the newest last.
#[derive(Debug, Default)]
pub(crate) struct Answers {
    /// The answers, at most [`KEPT_ANSWERS`].
    kept: Mutex<VecDeque<((String, String), Said)>>,
}

impl Answers {
    /// What was kept for `key`.
    fn get(&self, key: &(String, String)) -> Option<Said> {
        let kept = self.kept.lock().expect("the kept answers");
        kept.iter()
            .find(|(held, _)| held == key)
            .map(|(_, said)| said.clone())
    }

    /// Keep `said` for `key`, dropping the oldest when full.
    fn keep(&self, key: (String, String), said: Said) {
        let mut kept = self.kept.lock().expect("the kept answers");
        kept.push_back((key, said));
        while kept.len() > KEPT_ANSWERS {
            kept.pop_front();
        }
    }
}

impl Service {
    /// The bare name of the model `task`'s stage `stage` ran on, for
    /// certain: the run's record when it names one ([`Self::answered_on`]);
    /// when it says nothing, the one model the stage's list holds
    /// ([`Self::only_listed`]). `None` when the record says several models
    /// answered, or neither can say.
    pub(crate) fn ran_on(&self, task: &TaskRecord, stage: &str) -> Option<String> {
        if let Some(model) = self.answered_on(task, stage) {
            return Some(model);
        }
        // What the record said was kept as it was read, unless the read
        // failed or there was no run: then it said nothing.
        let run = task.run_id.clone().unwrap_or_default();
        match self.answers.get(&(run, stage.to_owned())) {
            Some(Said::Several) => None,
            _ => self.only_listed(task, stage),
        }
    }

    /// The bare name of the model that answered every call of `task`'s
    /// stage `stage` in its run, as the run's record says; `None` when it
    /// names none or several.
    pub(crate) fn answered_on(&self, task: &TaskRecord, stage: &str) -> Option<String> {
        match self.record_says(task, stage) {
            Said::Named(model) => Some(model),
            Said::Several | Said::Silent => None,
        }
    }

    /// What `task`'s run's record says of the models that answered its
    /// stage `stage`, read from the backend once per run and stage
    /// ([`Answers`]). Blocks on the backend, so it is asked only where a
    /// task has ended.
    fn record_says(&self, task: &TaskRecord, stage: &str) -> Said {
        let task_id = &task.id.0;
        let Some(run) = task.run_id.clone() else {
            tracing::debug!(task = %task_id, stage, "no run to say which model made a take");
            return Said::Silent;
        };
        let key = (run.clone(), stage.to_owned());
        if let Some(said) = self.answers.get(&key) {
            return said;
        }
        let read = self
            .runtime
            .block_on(self.backend.answered_models(run.clone(), stage.to_owned()));
        let models = match read {
            Ok(models) => models,
            Err(error) => {
                tracing::warn!(task = %task_id, %run, stage, %error, "which model answered the stage could not be read");
                return Said::Silent;
            }
        };
        let mut bare: Vec<String> = Vec::new();
        for model in models.iter().flatten() {
            let name = bare_id(model).to_owned();
            if !bare.contains(&name) {
                bare.push(name);
            }
        }
        let said = match bare.as_slice() {
            [one] => Said::Named(one.clone()),
            [] => Said::Silent,
            _ => Said::Several,
        };
        if !matches!(said, Said::Named(_)) {
            tracing::debug!(task = %task_id, %run, stage, ?models, "the run's record names no one model that answered the stage");
        }
        self.answers.keep(key, said.clone());
        said
    }

    /// The one model `task`'s stage `stage` could have run on, by its bare
    /// name, when its list holds exactly one: the list the run was started
    /// with when PolyWright knows it (one started without models recorded
    /// short or long, [`crate::pass_over`]: what was left of the stage's
    /// list, when that is the one it started on), else the stage's list as
    /// the agent's graph has it routed now ([`Self::listed`]).
    pub(crate) fn only_listed(&self, task: &TaskRecord, stage: &str) -> Option<String> {
        let listed = self.listed(task, stage);
        let plan = task
            .landing
            .as_ref()
            .and_then(|landing| landing.items.as_ref());
        let passed = plan.and_then(|plan| plan.passed_over.as_ref());
        let only = match passed.filter(|passed| passed.stage == stage) {
            // What was left once the models recorded short or long were
            // dropped; one that ran on models from outside the list left
            // none, and which it had is not known.
            Some(passed) => {
                let dropped = |model: &String| {
                    let mut out = passed.gone.iter().chain(&passed.long);
                    out.any(|(name, _)| name == model)
                };
                let left: Vec<String> = listed.into_iter().filter(|m| !dropped(m)).collect();
                (left == [passed.started.clone()]).then_some(left)
            }
            None => Some(listed),
        };
        match only.as_deref() {
            Some([one]) => Some(one.clone()),
            _ => None,
        }
    }

    /// The bare names `task`'s stage `stage` lists, each once, in the order
    /// of the graph its run is made from now ([`Self::run_graph`]). None for
    /// a task that is neither a project agent's nor the Media editor's, or
    /// whose agent waits for a model.
    pub(crate) fn listed(&self, task: &TaskRecord, stage: &str) -> Vec<String> {
        let Some(graph) = self.run_graph(task) else {
            return Vec::new();
        };
        let named = stage_models(&graph).into_iter();
        let models = named
            .filter(|named| named.stage == stage)
            .flat_map(|named| named.models);
        let mut listed: Vec<String> = models.map(|model| bare_id(&model).to_owned()).collect();
        let mut seen = std::collections::BTreeSet::new();
        listed.retain(|name| seen.insert(name.clone()));
        listed
    }

    /// The graph `task`'s run is made from, as it would be made now: the
    /// Media editor's for the file it changes, or a project agent's as a
    /// dispatch routes it. `None` for any other agent, or one that waits
    /// for a model.
    fn run_graph(&self, task: &TaskRecord) -> Option<serde_json::Value> {
        let edit = task
            .landing
            .as_ref()
            .and_then(|landing| landing.edit.as_ref());
        if let Some(edit) = edit {
            return self.edit_definition(&edit.path).ok().map(|made| made.graph);
        }
        let specialist = self.project_specialist(&task.specialist)?;
        match self.ready(&specialist) {
            Ok(Ready::Run(definition)) => Some(definition.graph),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
