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
//! enabled for this model") is such a refusal too: a media stage names
//! `submit_output`, so that model can't run one here ([`no_tools`]).

use polywright_core::capability::resolve::{Scope, StageNeed, bare_id};
use polywright_core::capability::routing;
use polywright_core::specialist::stage_models;
use polywright_core::task::{TaskRecord, TaskStatus};

use crate::designing::{Ready, waits};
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
/// Google answered "Function calling is not enabled for this model").
const NO_TOOLS: [&str; 7] = [
    "function calling is not enabled",
    "function calling is not supported",
    "tool calling is not supported",
    "tool use is not supported",
    "tools are not supported",
    "tools not supported",
    "does not support tools",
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

/// Whether `message` says the provider refused the request as unsupported.
pub(crate) fn unsupported(message: &str) -> bool {
    let lower = message.to_lowercase();
    !OTHER_REASONS.iter().any(|words| lower.contains(words))
        && (UNSUPPORTED.iter().any(|words| lower.contains(words)) || no_tools(&lower))
}

/// Whether `message` says the provider won't take tools for the model.
pub(crate) fn no_tools(message: &str) -> bool {
    let lower = message.to_lowercase();
    NO_TOOLS.iter().any(|words| lower.contains(words))
}

impl Service {
    /// `status` of the finished task `record`, after learning from it: a
    /// failure that says the provider refused a request for media of some
    /// purpose marks the model its stage ran on unfit for that purpose and
    /// says what happens next. Any other status is returned as it is.
    pub(crate) fn media_refusal(
        &self,
        (record, stage): (&TaskRecord, Option<&str>),
        status: TaskStatus,
    ) -> TaskStatus {
        let TaskStatus::Failed { message } = &status else {
            return status;
        };
        if !unsupported(message) {
            return status;
        }
        match self.refused_stage(record, stage) {
            Some((stage, model)) => self.learn_from_refusal(record, &stage, &model, message),
            None => status,
        }
    }

    /// The stage `record`'s project agent was last in, when it makes media
    /// for a purpose, and the model that stage ran on: the one its graph
    /// names as it runs now.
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
        // The graph a dispatch runs, which may re-route what the saved one
        // names. One that would wait ran on nothing, so nothing is to blame.
        let Ok(Ready::Run(definition)) = self.ready(&specialist) else {
            return None;
        };
        // A dispatch that runs has a model on every stage that makes media:
        // the one the graph named and set up covers, or the one routed.
        let model = stage_models(&definition.graph)
            .into_iter()
            .filter(|named| named.stage == stage.stage)
            .flat_map(|named| named.models)
            .next()
            .expect("a stage that runs on a model names it");
        Some((stage, model))
    }

    /// Mark `model` unfit for `stage`'s purpose, route the stage again, and
    /// word what comes next; a provider to connect is offered to the user.
    fn learn_from_refusal(
        &self,
        record: &TaskRecord,
        stage: &StageNeed,
        model: &str,
        message: &str,
    ) -> TaskStatus {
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
        let why = match no_tools(message) {
            true => {
                "its provider doesn't enable function calling for it, which a media stage needs"
            }
            false => "its provider refused the request",
        };
        let lead = format!(
            "{name} can't make {purpose}: {why}. PolyWright won't use it for {purpose} again \
             (see {} in your project's .polywright folder).",
            routing::UNFIT_FILE
        );
        let Ok(snapshot) = self.snapshot() else {
            return failed(format!("{lead} Run the task again."));
        };
        let routed = self.route_stages(std::slice::from_ref(stage), Scope::Agent, &snapshot);
        let next = routed.first().expect("one stage routes to one pick");
        match (waits(&next.pick), &record.conversation) {
            (Some(waiting), Some(conversation)) => {
                let for_what = format!("{} ({} stage)", record.title, stage.stage);
                self.raise(conversation, for_what, stage.content(), waiting, None);
                failed(format!("{lead} {}", next.reason))
            }
            (Some(_), None) => failed(format!("{lead} {}", next.reason)),
            (None, _) => failed(format!(
                "{lead} Run the task again: it will use {}.",
                next.pick.name().as_deref().map(bare_id).unwrap_or_default()
            )),
        }
    }
}
