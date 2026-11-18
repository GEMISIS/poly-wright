//! A media task the provider refused as an unsupported request.
//!
//! Leviath's catalog says a model can put out `audio/*`; it does not say the
//! model can do what the task wants with it. A speech chat model puts out
//! audio but answers a request for a song with an HTTP 400. When a task that
//! makes media for a purpose fails that way, PolyWright learns from it:
//!
//! - the model that stage ran on is marked unfit for that purpose in the
//!   project's `.polywright/unfit.toml`, with the provider's words as the
//!   reason;
//! - the stage is routed again, so the next choice is a model that can, and
//!   when nothing set up can, the user is offered the provider to connect
//!   (the same card a dispatch holds on);
//! - the task's failure says so in plain words, instead of a raw 400.
//!
//! A provider that won't take tools for the model ("Function calling is not
//! enabled for this model", [`Refusal::Tools`]) refused the stage's shape
//! (it names `submit_output`), not what the model makes, and Leviath may
//! change that shape: the project's unfit table is left alone, and the
//! model is kept aside on this machine for a week instead
//! ([`tools_refused`]), which a dispatch orders the stage's models by
//! ([`Service::dispatch_unfit`]).

use polywright_core::capability::resolve::{Scope, StageNeed, bare_id};
use polywright_core::capability::{routing, tools_refused};
use polywright_core::clock::Timestamp;
use polywright_core::task::{TaskRecord, TaskStatus};

use crate::designing::waits;
use crate::repair;
use crate::service::Service;
use crate::tasks::failed;

/// Words in a failed task's error that say the provider can't do what the
/// request asks of this model, in lowercase. Leviath tags many refusals
/// `[bad-request]`; only wording about what the model supports counts.
const UNSUPPORTED: [&str; 9] = [
    "modalities",
    "modality",
    "does not support",
    "doesn't support",
    "do not support",
    "not supported for this model",
    "not supported by this model",
    "unsupported parameter",
    "unsupported value",
];

/// Words in a failed task's error that say the provider won't take tools
/// (function calling) for this model, in lowercase: a media stage names
/// `submit_output`, so such a model can't run one (live setup 2026-11-10:
/// Google answered "Function calling is not enabled for this model"). None
/// holds a phrase of [`UNSUPPORTED`], and they are read first, so a
/// refusal is one kind or the other ([`refusal`]).
const NO_TOOLS: [&str; 6] = [
    "function calling is not enabled",
    "function calling is not supported",
    "tool calling is not supported",
    "tool use is not supported",
    "tools are not supported",
    "tools not supported",
];

/// Words that say the request was refused for another reason: what it said,
/// its size, or the account, however the error is tagged.
const OTHER_REASONS: [&str; 15] = [
    "policy",
    "safety",
    "moderation",
    "content filter",
    "quota",
    "billing",
    "payment",
    "credit",
    "rate limit",
    "too long",
    "too large",
    "context length",
    "token limit",
    "413",
    "422",
];

/// How much of the provider's words the reason keeps.
const REASON_CHARS: usize = 160;

/// What a provider refused a media request as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// The tools the media stage sends ([`NO_TOOLS`]): the stage's shape,
    /// not what the model makes.
    Tools,
    /// What the request asks of the model ([`UNSUPPORTED`]).
    Unsupported,
}

/// What `message` says the provider refused the request as, if it says it
/// refused it as something the model doesn't support; `None` for any other
/// failure ([`OTHER_REASONS`] included).
pub(crate) fn refusal(message: &str) -> Option<Refusal> {
    let lower = message.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|said| lower.contains(said));
    if has(&OTHER_REASONS) {
        return None;
    }
    match (has(&NO_TOOLS), has(&UNSUPPORTED)) {
        (true, _) => Some(Refusal::Tools),
        (false, true) => Some(Refusal::Unsupported),
        (false, false) => None,
    }
}

impl Service {
    /// `status` of the finished task `record`, after learning from it: a
    /// failure that says the provider refused a request for media of some
    /// purpose marks the model its stage ran on unfit for that purpose and
    /// says what happens next. Any other status is returned as it is. With
    /// it, whether it opened a request to the user for a model, whose card
    /// then speaks for the failure.
    pub(crate) fn media_refusal(
        &self,
        (record, stage): (&TaskRecord, Option<&str>),
        status: TaskStatus,
    ) -> (TaskStatus, bool) {
        let TaskStatus::Failed { message } = &status else {
            return (status, false);
        };
        let Some(kind) = refusal(message) else {
            return (status, false);
        };
        match (self.refused_stage(record, stage), kind) {
            (Some((_, model)), Refusal::Tools) => (self.tools_refused(&model, message), false),
            (Some((stage, model)), Refusal::Unsupported) => {
                self.learn_from_refusal(record, &stage, &model, message)
            }
            (None, _) => (status, false),
        }
    }

    /// The stage `record`'s project agent was last in, when it makes media
    /// for a purpose, and the model whose refusal ended it
    /// ([`Self::refused_by`]).
    fn refused_stage(
        &self,
        record: &TaskRecord,
        last: Option<&str>,
    ) -> Option<(StageNeed, String)> {
        let last = last?;
        let specialist = self.project_specialist(&record.specialist)?;
        let (kinds, registry) = self.kinds().ok()?;
        let stage = repair::stage_needs_for(&specialist, &specialist.graph, &kinds, &registry)
            .into_iter()
            .find(|stage| stage.stage == last)
            .filter(|stage| !stage.writes.is_empty() && stage.purpose.is_some())?;
        let model = self.refused_by(record, &stage.stage)?;
        Some((stage, model))
    }

    /// The bare name of the model whose refusal ended `record`'s stage
    /// `stage`: the stage's newest try in the run's record, when it failed
    /// (Leviath may have moved the stage off the model it started on before
    /// it). When the record can't say (no run, a read that fails, no try,
    /// or the newest answered), the one model the stage could have run on
    /// ([`Service::only_listed`]). `None` otherwise: nothing is blamed.
    fn refused_by(&self, record: &TaskRecord, stage: &str) -> Option<String> {
        let task = &record.id.0;
        if let Some(run) = record.run_id.clone() {
            let read = self.backend.failed_on(run.clone(), stage.to_owned());
            match self.runtime.block_on(read) {
                Ok(Some(model)) => return Some(bare_id(&model).to_owned()),
                Ok(None) => {
                    tracing::debug!(%task, %run, stage, "the run's record names no failed try ending the stage");
                }
                Err(error) => {
                    tracing::warn!(%task, %run, stage, %error, "which model refused the stage could not be read");
                }
            }
        }
        self.only_listed(record, stage)
    }

    /// Mark `model` unfit for `stage`'s purpose, route the stage again, and
    /// word what comes next; a provider to connect is offered to the user,
    /// and whether that request opened is returned with the words.
    fn learn_from_refusal(
        &self,
        record: &TaskRecord,
        stage: &StageNeed,
        model: &str,
        message: &str,
    ) -> (TaskStatus, bool) {
        let purpose = stage.purpose.clone().unwrap_or_default();
        let said: String = message.chars().take(REASON_CHARS).collect();
        let reason = format!("the provider refused its request for {purpose}: {said}");
        // The agent was read from the project's state, so there is a table.
        let marked = self.change_unfit(&mut |marks| {
            marks.mark_unfit(model, &purpose, &reason);
        });
        if let Err(problem) = marked {
            self.warn(problem);
        }
        let name = bare_id(model);
        let lead = format!(
            "{name} can't make {purpose}: its provider refused the request. PolyWright won't \
             use it for {purpose} again (see {} in your project's .polywright folder).",
            routing::UNFIT_FILE
        );
        let Ok(snapshot) = self.snapshot() else {
            return (failed(format!("{lead} Run the task again.")), false);
        };
        let routed = self.route_stages(std::slice::from_ref(stage), Scope::Agent, &snapshot);
        let next = routed.first().expect("one stage routes to one pick");
        match (waits(&next.pick), &record.conversation) {
            (Some(waiting), Some(conversation)) => {
                let for_what = format!("{} ({} stage)", record.title, stage.stage);
                let asked = self.raise(conversation, for_what, stage.content(), waiting, None);
                (failed(format!("{lead} {}", next.reason)), asked)
            }
            (Some(_), None) => (failed(format!("{lead} {}", next.reason)), false),
            (None, _) => (
                failed(format!(
                    "{lead} Run the task again: it will use {}.",
                    next.pick.name().as_deref().map(bare_id).unwrap_or_default()
                )),
                false,
            ),
        }
    }

    /// `model`'s provider refused the tools a media stage sends, saying
    /// `message`: keep that on this machine for a while
    /// ([`tools_refused`]), never as the project's unfit mark (it is the
    /// stage's shape, not what the model makes), and say so.
    fn tools_refused(&self, model: &str, message: &str) -> TaskStatus {
        let said: String = message.chars().take(REASON_CHARS).collect();
        let mut settings = self.user_settings();
        let until =
            tools_refused::note(&mut settings.tools_refused, model, &said, Timestamp::now());
        if let Err(error) = self.settings.save(&settings) {
            self.warn(format!("Could not save your settings: {error}"));
        }
        failed(format!(
            "{} refused the tools PolyWright's media stage sends; retried after {}. Until \
             then PolyWright tries the stage's other models first. Run the task again.",
            bare_id(model),
            polywright_core::clock::date(until.utc().date())
        ))
    }
}
