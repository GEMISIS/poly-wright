//! A media task whose every model was gone.
//!
//! A provider can stop serving a model Leviath still lists: OpenAI retired
//! `sora-2` and `sora-2-pro`, and the Campaign Video Maker's run failed
//! with Leviath's `[every route failed: openai/sora-2 (model-unavailable),
//! openai/sora-2-pro (model-unavailable)]`. When a project agent's task
//! fails that way, every route gone ([`gone_routes`]), PolyWright:
//!
//! - marks each of those models unfit for the stage's purpose in the
//!   project's `.polywright/unfit.toml`: for good when its provider
//!   **retired** it ([`RETIRED_TAGS`], [`RETIRED_WORDS`]); for a day
//!   ([`UNAVAILABLE_HOURS`]) when it was only **unavailable**, which is
//!   also how Leviath reports a short outage, so one blip never bans a
//!   model for good;
//! - makes the agent ready again ([`Service::ready`]), so the stage runs on
//!   what is left: its other declared models, and the fallbacks from other
//!   providers ([`crate::fallbacks`]);
//! - starts the task again, once, with what it was first asked; the first
//!   task's failure, and the second's notes, say plainly what happened and
//!   which it was ("sora-2 was retired by OpenAI; retried with
//!   grok-imagine-video-1.5", or "sora-2 isn't being served by OpenAI right
//!   now (tried again in a day); retried with ...");
//! - when nothing connected is left, raises a capability request instead,
//!   so the provider scout can look for one.
//!
//! A task started again is never started again a second time.

use std::sync::Arc;

use polywright_backend::SpecialistDefinition;
use polywright_backend::tools::DispatchArgs;
use polywright_core::TaskId;
use polywright_core::capability::resolve::StageNeed;
use polywright_core::capability::routing::UNFIT_FILE;
use polywright_core::capability::{CapabilityStatus, ModelRoute};
use polywright_core::clock::{Duration, Timestamp};
use polywright_core::specialist::stage_models;
use polywright_core::task::{TaskRecord, TaskResult, TaskStatus};

use crate::designing::Ready;
use crate::repair;
use crate::service::Service;
use crate::tasks::{Caller, Launch, LiveTask, failed};

/// What Leviath's error says before the routes it tried.
const EVERY_ROUTE: &str = "every route failed:";

/// The tags Leviath gives a route whose model its provider retired: kept
/// apart so they are easy to adjust. Leviath #1066 (open as this was
/// written) tags such a route `model-retired`.
pub(crate) const RETIRED_TAGS: [&str; 2] = ["model-retired", "retired"];

/// What Leviath #1066 says of a retired model, after its route
/// ("openai/sora-2 was retired by OpenAI on 2026-09-24"). A route that
/// failed otherwise but whose model the error says this of is retired too.
pub(crate) const RETIRED_WORDS: &str = "was retired by";

/// The tags Leviath gives a route whose model its provider couldn't serve
/// now: a model gone, or a short outage.
pub(crate) const UNAVAILABLE_TAGS: [&str; 2] = ["model-unavailable", "model-not-found"];

/// How long a model its provider couldn't serve is passed over.
pub(crate) const UNAVAILABLE_HOURS: i64 = 24;

/// What a note of a task started again says between what went and what it
/// was started with: how "What it made" finds it.
pub(crate) const RETRIED_WITH: &str = "; retried with ";

/// Whether a task can be started again when its models are gone.
#[derive(Debug, Clone, Default)]
pub(crate) enum Retry {
    /// It can't: it is not a project agent's, or nothing kept how it began.
    #[default]
    Never,
    /// It can, once, as it began.
    Once(Box<Again>),
    /// It is the second try; what happened to the first, in a sentence.
    Was(String),
}

/// How a task began, to start it again: before PolyWright adds the inputs
/// every task gets.
#[derive(Debug, Clone)]
pub(crate) struct Again {
    /// What it was asked.
    pub(crate) args: DispatchArgs,
    /// The named context it was given.
    pub(crate) context: Vec<(String, String)>,
    /// The tools it may call without asking.
    pub(crate) allow: Vec<String>,
}

/// How `launch` was asked, before PolyWright adds the inputs every task
/// gets.
pub(crate) fn began(launch: &Launch) -> Again {
    Again {
        args: launch.args.clone(),
        context: launch.context.clone(),
        allow: launch.allow.clone(),
    }
}

/// A route whose model its provider didn't serve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Gone {
    /// The route.
    pub(crate) route: ModelRoute,
    /// Whether its provider retired the model, rather than couldn't serve
    /// it now.
    pub(crate) retired: bool,
}

/// The routes `message` (a failed task's error) says were tried, when every
/// one of them failed because its provider retired the model or couldn't
/// serve it; empty for any other failure.
pub(crate) fn gone_routes(message: &str) -> Vec<Gone> {
    let Some((_, tried)) = message.split_once(EVERY_ROUTE) else {
        return Vec::new();
    };
    let tried = tried.split(']').next().unwrap_or_default();
    let mut routes = Vec::new();
    for route in tried.split(", ") {
        let Some((route, tag)) = route.trim().rsplit_once(" (") else {
            return Vec::new();
        };
        let tag = tag.trim_end_matches(')').trim();
        let said = |name: &str| message.contains(&format!("{name} {RETIRED_WORDS}"));
        let retired = RETIRED_TAGS.contains(&tag) || said(route);
        if !retired && !UNAVAILABLE_TAGS.contains(&tag) {
            return Vec::new();
        }
        let (provider, model) = route.split_once('/').unwrap_or(("", route));
        routes.push(Gone {
            route: ModelRoute {
                provider: provider.to_string(),
                model: model.to_string(),
            },
            retired,
        });
    }
    routes
}

/// `words` joined as a sentence lists them: `a`, `a and b`, `a, b and c`.
fn listed(words: &[String]) -> String {
    match words.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        Some((last, _)) => last.clone(),
        None => String::new(),
    }
}

/// What went, in words: each of `gone` (a model, its provider's name, and
/// whether it was retired), the retired first: "sora-2 was retired by
/// OpenAI", "sora-2 and sora-2-pro aren't being served by OpenAI right now
/// (tried again in a day)".
fn said(gone: &[(String, String, bool)]) -> String {
    let group = |retired: bool| {
        let mut models: Vec<String> = Vec::new();
        let mut providers: Vec<String> = Vec::new();
        for (model, provider, _) in gone.iter().filter(|(_, _, was)| *was == retired) {
            if !models.contains(model) {
                models.push(model.clone());
            }
            if !provider.is_empty() && !providers.contains(provider) {
                providers.push(provider.clone());
            }
        }
        let by = match providers.is_empty() {
            true => "its provider".to_string(),
            false => providers.join(" or "),
        };
        let one = models.len() == 1;
        match (models.is_empty(), retired, one) {
            (true, _, _) => None,
            (false, true, true) => Some(format!("{} was retired by {by}", listed(&models))),
            (false, true, false) => Some(format!("{} were retired by {by}", listed(&models))),
            (false, false, one) => Some(format!(
                "{} {} being served by {by} right now (tried again in a day)",
                listed(&models),
                if one { "isn't" } else { "aren't" }
            )),
        }
    };
    let parts: Vec<String> = [group(true), group(false)].into_iter().flatten().collect();
    parts.join(", and ")
}

/// How long PolyWright passes `gone` over for `purpose`, in words, and
/// where it keeps that.
fn passed_over(gone: &[Gone], purpose: &str) -> String {
    let them = match gone.len() {
        1 => "it",
        _ => "them",
    };
    let how = match (
        gone.iter().all(|gone| gone.retired),
        gone.iter().any(|gone| gone.retired),
    ) {
        (true, _) => format!("won't use {them} for {purpose} again"),
        (false, true) => {
            format!("won't use the retired ones for {purpose} again, nor the others for a day")
        }
        (false, false) => format!("will pass {them} over for {purpose} for a day"),
    };
    format!("PolyWright {how} (see {UNFIT_FILE} in your project's .polywright folder)")
}

/// `result`, of a task started again as `retry` says, noting what
/// happened to its first try.
pub(crate) fn note_retry(result: Option<TaskResult>, retry: &Retry) -> Option<TaskResult> {
    let Retry::Was(note) = retry else {
        return result;
    };
    let mut result = result.unwrap_or_default();
    result.notes.push(note.clone());
    Some(result)
}

impl Service {
    /// What `launch` keeps to start again: a project agent's first try, or,
    /// with `note`, a second try that never starts again.
    pub(crate) fn retry_for(&self, launch: &Launch, note: Option<String>) -> Retry {
        if let Some(note) = note {
            return Retry::Was(note);
        }
        let plain = launch.scout.is_none() && !launch.filing && launch.resolving.is_none();
        match plain && self.project_specialist(&launch.args.specialist).is_some() {
            true => Retry::Once(Box::new(Again {
                args: launch.args.clone(),
                context: launch.context.clone(),
                allow: launch.allow.clone(),
            })),
            false => Retry::Never,
        }
    }

    /// `status` of the finished `live` task, after recovering from it: a
    /// project agent's media task whose every model is gone marks them
    /// unfit for its purpose and starts again on what is left, once, or
    /// asks for a model when nothing is. A task started again takes its
    /// caller along. Any other status is returned as it is.
    pub(crate) fn gone_models(
        self: &Arc<Self>,
        live: &mut LiveTask,
        status: TaskStatus,
    ) -> TaskStatus {
        let TaskStatus::Failed { message } = &status else {
            return status;
        };
        let routes = gone_routes(message);
        if routes.is_empty() || matches!(live.retry, Retry::Never) {
            return status;
        }
        let Some(stage) = self.gone_stage(&live.record, live.doing.stage.as_deref()) else {
            return status;
        };
        let purpose = stage.purpose.clone().unwrap_or_default();
        let gone = self.mark_gone(&routes, &purpose);
        let record = live.record.clone();
        match (self.next_model(&record, &stage, &routes), &live.retry) {
            // A task that is never tried again returned above.
            (Ok((next, _)), Retry::Was(_) | Retry::Never) => failed(format!(
                "{gone}. This was the task's second try; run it again to use {next}."
            )),
            (Ok((next, definition)), Retry::Once(again)) => {
                let note = format!("{gone}{RETRIED_WITH}{next}.");
                let again = (**again).clone();
                // A plan of an item's values takes its dispatch's call
                // and its count along ([`crate::spec_first`]).
                let caller = live.caller.take();
                let caller = self.spec_plans().restarting(&record.id, caller);
                match self.again((&record, definition), again, caller, &note) {
                    Ok(task) => {
                        // A panel button follows the task started again.
                        self.carry_on(&record.id, &task);
                        failed(format!(
                            "{gone}. {} and started the task again on {next}.",
                            passed_over(&routes, &purpose)
                        ))
                    }
                    Err(problem) => failed(format!(
                        "{gone}. Starting the task again on {next} failed: {problem}"
                    )),
                }
            }
            (Err(waiting), _) => {
                // The request's card speaks for the failure when it opens.
                if let Some(conversation) = &record.conversation {
                    let for_what = format!("{} ({} stage)", record.title, stage.stage);
                    live.asked =
                        self.raise(conversation, for_what, stage.content(), *waiting, None);
                }
                failed(format!(
                    "{gone}, and no other connected model makes {purpose}. PolyWright asked \
                     for one: connect a provider, or let the scout look for one, then run the \
                     task again."
                ))
            }
        }
    }

    /// The stage of `record`'s project agent that makes media for a
    /// purpose: the one it was last in, else its first.
    fn gone_stage(&self, record: &TaskRecord, last: Option<&str>) -> Option<StageNeed> {
        self.project_specialist(&record.specialist)
            .and_then(|specialist| {
                let (kinds, registry) = self.kinds().ok()?;
                let makers: Vec<StageNeed> =
                    repair::stage_needs_for(&specialist, &specialist.graph, &kinds, &registry)
                        .into_iter()
                        .filter(|stage| !stage.writes.is_empty() && stage.purpose.is_some())
                        .collect();
                let found = makers
                    .iter()
                    .find(|stage| Some(stage.stage.as_str()) == last);
                found.or(makers.first()).cloned()
            })
    }

    /// Mark each of `routes` unfit for `purpose`: for good when its
    /// provider retired it, for [`UNAVAILABLE_HOURS`] when it couldn't serve
    /// it. What went, in words ([`said`]).
    fn mark_gone(&self, routes: &[Gone], purpose: &str) -> String {
        let shown = self.snapshot().map(|(_, providers, _)| providers);
        let name_of = |id: &str| {
            let known = shown.iter().flatten().find(|known| known.id == id);
            known.map_or(id, |known| known.name.as_str()).to_string()
        };
        let mut gone = Vec::new();
        for Gone { route, retired } in routes {
            let provider = name_of(&route.provider);
            let by = match provider.is_empty() {
                true => "Its provider".to_string(),
                false => provider.clone(),
            };
            let (reason, until) = match retired {
                true => (format!("{by} retired it"), None),
                false => (
                    format!("{by} couldn't serve it: every route failed as unavailable"),
                    Some(Timestamp::now() + Duration::hours(UNAVAILABLE_HOURS)),
                ),
            };
            let marked = self.change_unfit(&mut |marks| {
                marks.mark_unfit_until(&route.model, purpose, &reason, until);
            });
            if let Err(problem) = marked {
                self.warn(problem);
            }
            gone.push((route.model.clone(), provider, *retired));
        }
        said(&gone)
    }

    /// The model `stage` of `record`'s agent runs on now, with the graph
    /// it runs; or, when nothing connected but the `gone` models is left
    /// for it, what it waits for.
    fn next_model(
        &self,
        record: &TaskRecord,
        stage: &StageNeed,
        gone: &[Gone],
    ) -> Result<(String, SpecialistDefinition), Box<CapabilityStatus>> {
        let specialist = self.project_specialist(&record.specialist);
        let ready = specialist.map(|specialist| self.ready(&specialist));
        let definition = match ready {
            Some(Ok(Ready::Run(definition))) => *definition,
            Some(Ok(Ready::Hold(waiting))) => return Err(Box::new(waiting.1)),
            _ => return Err(Box::new(CapabilityStatus::Unknown)),
        };
        let next = stage_models(&definition.graph)
            .into_iter()
            .find(|named| named.stage == stage.stage)
            .and_then(|named| named.models.into_iter().next())
            .filter(|next| !gone.iter().any(|gone| gone.route.model == *next));
        next.map(|next| (next, definition))
            .ok_or_else(|| Box::new(CapabilityStatus::Unknown))
    }

    /// Start `record`'s task again on `definition`, as `again` says it
    /// began, for `caller`, with `note` saying why: the task started.
    fn again(
        self: &Arc<Self>,
        (record, definition): (&TaskRecord, SpecialistDefinition),
        again: Again,
        caller: Option<Caller>,
        note: &str,
    ) -> Result<TaskId, String> {
        let conversation = record
            .conversation
            .clone()
            .ok_or_else(|| "its task belongs to no conversation".to_string())?;
        let launch = Launch {
            args: again.args,
            definition,
            conversation,
            caller,
            scout: None,
            context: again.context,
            allow: again.allow,
            filing: false,
            resolving: None,
        };
        self.launch_again(launch, note.to_string())
    }
}

#[cfg(test)]
pub(crate) mod tests;
