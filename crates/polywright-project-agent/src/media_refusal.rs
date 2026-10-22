//! A media task the provider refused as an unsupported request.
//!
//! Leviath's catalog says a model can put out `audio/*`; it does not say the
//! model can do what the task wants with it. A speech chat model puts out
//! audio but answers a request for a song with an HTTP 400. When a task that
//! makes media for a purpose fails that way, PolyWright learns from it:
//!
//! - the model that stage ran on is marked unfit for that purpose in the
//!   project's `models.toml`, with the provider's words as the reason;
//! - the stage is routed again, so the next choice is a model that can, and
//!   when nothing set up can, the user is offered the provider to connect
//!   (the same card a dispatch holds on);
//! - the task's failure says so in plain words, instead of a raw 400.

use polywright_core::capability::resolve::{Scope, StageNeed, bare_id};
use polywright_core::capability::routing;
use polywright_core::task::{TaskRecord, TaskStatus};

use crate::designing::waits;
use crate::repair;
use crate::service::Service;
use crate::tasks::failed;

/// Words in a failed task's error that say the provider refused the request
/// as one it doesn't support or can't read, in lowercase. A key or
/// connection trouble is not one of these.
const UNSUPPORTED: [&str; 8] = [
    "unsupported",
    "not supported",
    "invalid request",
    "invalid_request",
    "bad-request",
    "bad request",
    "rejected the request",
    "status 400",
];

/// How much of the provider's words the reason keeps.
const REASON_CHARS: usize = 160;

/// Whether `message` says the provider refused the request as unsupported.
pub(crate) fn unsupported(message: &str) -> bool {
    let lower = message.to_lowercase();
    UNSUPPORTED.iter().any(|words| lower.contains(words))
}

impl Service {
    /// `status` of the finished task `record`, after learning from it: a
    /// failure that says the provider refused a request for media of some
    /// purpose marks the model its stage ran on unfit for that purpose and
    /// says what happens next. Any other status is returned as it is.
    pub(crate) fn media_refusal(&self, record: &TaskRecord, status: TaskStatus) -> TaskStatus {
        let TaskStatus::Failed { message } = &status else {
            return status;
        };
        if !unsupported(message) {
            return status;
        }
        match self.refused_stage(record) {
            Some((stage, model)) => self.learn_from_refusal(record, &stage, &model, message),
            None => status,
        }
    }

    /// The stage of the project agent `record` ran that makes media for a
    /// purpose, and the model it ran on, as the routing tables say.
    fn refused_stage(&self, record: &TaskRecord) -> Option<(StageNeed, String)> {
        let specialist = self.project_specialist(&record.specialist)?;
        let (kinds, registry) = self.kinds().ok()?;
        let stage = repair::stage_needs_for(&specialist, &specialist.graph, &kinds, &registry)
            .into_iter()
            .find(|stage| !stage.writes.is_empty() && stage.purpose.is_some())?;
        let snapshot = self.snapshot().ok()?;
        let routed = self.route_stages(std::slice::from_ref(&stage), Scope::Agent, &snapshot);
        let model = routed.first()?.pick.route()?.model.clone();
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
        if self.store.exists() {
            let marked = self.change_project_table(&mut |table| {
                table.mark_unfit(model, &purpose, &reason);
            });
            if let Err(problem) = marked {
                self.warn(problem);
            }
        }
        let name = bare_id(model);
        let lead = format!(
            "{name} can't make {purpose}: its provider refused the request. PolyWright won't \
             use it for {purpose} again (see {} in your project's .polywright folder).",
            routing::ROUTING_FILE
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
                next.pick.name().unwrap_or_default()
            )),
        }
    }
}
