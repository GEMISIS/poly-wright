//! Running a task without the models recorded as too short, or too long,
//! for it.
//!
//! What PolyWright learned of how long a model's sound or clip runs
//! ([`polywright_core::capability::limits`]) is held to when a task
//! starts: the models its agent's stage lists that are recorded as making
//! less or more than the length its part asks ([`limits::reach`]) are
//! left out of that run's graph, so the next one set up runs, never the
//! one that came back short (or long) again ([`Service::pass_over_short`]).
//! When no listed model is left that is set up, the run goes to other
//! models set up for the stage's purpose that reach it, picked as a
//! fallback is. The saved agent
//! is not changed.
//!
//! What was done is kept with the task ([`PassedOver`]), so a refusal the
//! run met is laid to the model it started on ([`started_on`]), and its
//! notes say it when it ends, after a reopen as before
//! ([`note_passed_over`]). What a take it made teaches is laid to the model
//! the run's record says answered ([`crate::answered`]), which a move at
//! run time may have changed.

use polywright_backend::tools::DispatchArgs;
use polywright_core::capability::limits::{self, Reach, makers_for};
use polywright_core::capability::lookup::Query;
use polywright_core::capability::resolve::{Catalog, StageNeed, bare_id};
use polywright_core::capability::routing::makers_of;
use polywright_core::capability::{Direction, overlaps};
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::{KindDef, PartSlot};
use polywright_core::task::{ItemPlan, PassedOver, TaskRecord, TaskResult, TaskStatus};
use serde_json::Value;

use crate::fallbacks::{dropped_short, other_makers};
use crate::limits::{asked_length, timed_slot};
use crate::repair;
use crate::service::Service;

/// `seconds` in words: whole when it is, else to a tenth.
pub(crate) fn said_seconds(seconds: f64) -> String {
    let text = format!("{seconds:.1}");
    text.strip_suffix(".0").unwrap_or(&text).to_string()
}

/// The stage that makes a timed part and what it makes it for.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Timed {
    /// The stage of the agent's graph that writes the part's type, when
    /// one does.
    pub(crate) stage: Option<String>,
    /// The type it writes.
    pub(crate) mime: String,
    /// What it is for: the stage's purpose, else the slot's.
    pub(crate) purpose: Option<String>,
}

/// The type and purpose `part` of `def` is made for, as the stage of
/// `needs` that writes it says: the stage's purpose, else the slot's. A
/// refusal up front and a pass-over name their models from this one
/// answer.
pub(crate) fn timed_need(needs: &[StageNeed], (def, part): (&KindDef, &PartSlot)) -> Timed {
    let takes = |mime: &&String| part.accepts.iter().any(|kind| overlaps(mime, kind));
    let written = needs
        .iter()
        .find_map(|need| Some((need, need.writes.iter().find(takes)?)));
    let (stage, mime, purpose) = match written {
        Some((need, mime)) => (Some(need.stage.clone()), mime.clone(), need.purpose.clone()),
        None => {
            let family = limits::timed_family(&part.accepts).unwrap_or_default();
            (None, family.to_string(), None)
        }
    };
    let purpose = purpose.or_else(|| limits::slot_purpose(def, part, &mime));
    Timed {
        stage,
        mime,
        purpose,
    }
}

/// The bare name of the model the stage `stage` of `task`'s run started
/// on, when the run was started without models recorded too short.
pub(crate) fn started_on(task: &TaskRecord, stage: &str) -> Option<String> {
    let plan = task.landing.as_ref()?.items.as_ref()?;
    let passed = plan
        .passed_over
        .as_ref()
        .filter(|passed| passed.stage == stage);
    passed.map(|passed| passed.started.clone())
}

/// `milliseconds` in words ([`said_seconds`]).
fn said_millis(milliseconds: u64) -> String {
    said_seconds(milliseconds as f64 / 1000.0)
}

/// What `model` makes, as `reach` stands to a length asked of it: "up to
/// N s" for the most it makes (seen, documented or corrected), or "N s or
/// more" for one that makes more. The one way a refusal up front, a
/// pass-over and the models and media section say it.
pub(crate) fn said_reach(model: &str, reach: Reach) -> String {
    match reach {
        Reach::Short(most) => format!("{model} makes up to {} s", said_seconds(most)),
        Reach::Long(least) => format!("{model} makes {} s or more", said_seconds(least)),
        Reach::Reaches => format!("{model} may make it"),
    }
}

/// What a task says of the models its run was started without, and what
/// it started on: each model's name and what it makes ("or more" for one
/// left out as making too much), what was asked once.
pub(crate) fn passed_over_words(passed: &PassedOver) -> String {
    let seconds = |made: &u64| *made as f64 / 1000.0;
    let short = (passed.gone.iter()).map(|(model, made)| (model, Reach::Short(seconds(made))));
    let long = (passed.long.iter()).map(|(model, made)| (model, Reach::Long(seconds(made))));
    let each: Vec<String> = short
        .chain(long)
        .map(|(model, reach)| said_reach(model, reach))
        .collect();
    let (them, list) = match each.split_last() {
        Some((last, rest)) if !rest.is_empty() => {
            ("them", format!("{} and {last}", rest.join(", ")))
        }
        _ => ("it", each.join("")),
    };
    format!(
        "{list}; {} s was asked, so the run left {them} out and started on {}.",
        said_millis(passed.asked_ms),
        passed.started
    )
}

/// The input a run started without some models reads that in
/// ([`left_out`]).
pub(crate) const LEFT_OUT: &str = "left_out";

/// The bare names of the models set up for a stage, as `served` reads them
/// for its need: empty when none is, or when that cannot be read.
pub(crate) type Served<'a> = &'a dyn Fn(&StageNeed) -> Vec<String>;

/// What the stages of `graph` that make media start on: one line for each
/// of `needs` that writes something beyond text, naming the model it
/// starts on and the ones after it. Only the listed models that are set up
/// (`served`) are named, in the order the graph lists them (so after any
/// pass-over): Leviath skips one no connected provider serves, so the
/// first of these is where the stage really starts. A stage with none, or
/// none that can be read, gets no line. Bare names only. Empty when no
/// stage makes media or lists models.
fn starting_lines(graph: &Value, needs: &[StageNeed], served: Served<'_>) -> Vec<String> {
    let stages = graph["stages"].as_array().into_iter().flatten();
    let mut lines = Vec::new();
    for need in needs.iter().filter(|need| !need.writes.is_empty()) {
        let stage = stages.clone().find(|stage| stage["name"] == need.stage);
        let listed = stage.and_then(|stage| stage["model"]["models"].as_array());
        let listed: Vec<&str> = (listed.into_iter().flatten())
            .filter_map(|entry| entry["model"].as_str())
            .map(bare_id)
            .collect();
        // What is set up is read only for a stage that lists models.
        let set_up = match listed.is_empty() {
            true => Vec::new(),
            false => served(need),
        };
        let names: Vec<&str> = (listed.into_iter())
            .filter(|name| set_up.iter().any(|up| bare_id(up) == *name))
            .collect();
        let Some((first, rest)) = names.split_first() else {
            continue;
        };
        let after = match rest.is_empty() {
            true => "no model after it".to_string(),
            false => format!("then, in order, {}", rest.join(", ")),
        };
        lines.push(format!(
            "The {} stage starts on {first}, {after}.",
            need.stage
        ));
    }
    lines
}

/// What a run reads before it works of the models its media stages make
/// things on: when it started without some, what [`passed_over_words`]
/// says and that a model left out made nothing; then each media stage's
/// starting model and the rest ([`starting_lines`]); then that a stage
/// moves on to a later model only when an earlier one cannot make the
/// thing, and that PolyWright's record of the take, not the run, knows
/// which model made a file. `None` when there is nothing to say.
pub(crate) fn told_words(
    passed: Option<&PassedOver>,
    (graph, needs): (&Value, &[StageNeed]),
    served: Served<'_>,
) -> Option<String> {
    let lines = starting_lines(graph, needs, served);
    if passed.is_none() && lines.is_empty() {
        return None;
    }
    let mut words = Vec::new();
    if let Some(passed) = passed {
        words.push(passed_over_words(passed));
        words.push(
            "A model the run left out made nothing in it: never credit one with a take."
                .to_string(),
        );
    }
    words.extend(lines);
    words.push(
        "A stage moves to a later model only if an earlier one cannot make the thing. \
         PolyWright's record of the take, not this run, knows which model made a file: when \
         you name a model, say the stage starts on it, and never guess."
            .to_string(),
    );
    Some(words.join(" "))
}

/// The `left_out` input of a run whose plan is `plan` and graph `graph`:
/// which models it left out of a stage and which its media stages start on
/// ([`told_words`]), declared at launch on a graph that lacks it
/// ([`crate::declared::declare_context`]). `None` for a run with no media
/// stage and nothing left out.
pub(crate) fn left_out(
    plan: Option<&ItemPlan>,
    (graph, needs): (&Value, &[StageNeed]),
    served: Served<'_>,
) -> Option<(String, String)> {
    let passed = plan.and_then(|plan| plan.passed_over.as_ref());
    let told = told_words(passed, (graph, needs), served)?;
    Some((LEFT_OUT.to_string(), told))
}

/// `result`, of the finished task `record` that ended as `status`, with
/// its notes saying what its run was started without ([`PassedOver`]).
/// Nothing is said of a run that was not started or was stopped, which
/// may never have reached the stage.
pub(crate) fn note_passed_over(
    result: Option<TaskResult>,
    (record, status): (&TaskRecord, &TaskStatus),
) -> Option<TaskResult> {
    let kept = record
        .landing
        .as_ref()
        .and_then(|landing| landing.items.as_ref());
    let passed = kept.and_then(|plan| plan.passed_over.as_ref());
    let ran = record.run_id.is_some() && !record.never_launched;
    let Some(passed) = passed.filter(|_| ran && *status != TaskStatus::Cancelled) else {
        return result;
    };
    let mut result = result.unwrap_or_default();
    result.notes.push(passed_over_words(passed));
    Some(result)
}

impl Service {
    /// The `left_out` input of the run of `args` over `graph` and `plan`
    /// ([`left_out`]), its stages worked out from the agent as the run
    /// is launched.
    pub(crate) fn told_models(
        &self,
        args: &DispatchArgs,
        graph: &Value,
        plan: Option<&ItemPlan>,
    ) -> Option<(String, String)> {
        let needs = match (self.project_specialist(&args.specialist), self.kinds()) {
            (Some(specialist), Ok((kinds, registry))) => {
                repair::stage_needs_for(&specialist, graph, &kinds, &registry)
            }
            _ => Vec::new(),
        };
        // The models set up are read once, and only when some media stage
        // lists models: a run with none costs no read.
        let read = std::cell::OnceCell::new();
        let served = |need: &StageNeed| -> Vec<String> {
            let snapshot = read.get_or_init(|| self.snapshot().ok());
            let Some(snapshot) = snapshot else {
                return Vec::new();
            };
            let catalog = Catalog {
                models: &snapshot.0,
                providers: &snapshot.1,
                order: &snapshot.2,
            };
            let makers = makers_of(need, &catalog, &self.unfit_marks());
            makers.into_iter().map(|maker| maker.model).collect()
        };
        left_out(plan, (graph, &needs), &served)
    }

    /// Start the task of `args`, whose graph is `graph` and plan `plan`,
    /// without the models recorded as unable to make as long a sound or
    /// clip as the spec of the part it fills asks for, or as making a
    /// longer one ([`dropped_short`]), and keep in `plan` what was done. Nothing
    /// changes for a task with no such part or plan, one whose agent makes
    /// the part in segments, or one with no model set up able to run it
    /// (the refusal up front, [`Service::length_refusal`], is for that).
    pub(crate) fn pass_over_short(
        &self,
        args: &DispatchArgs,
        graph: &mut Value,
        plan: &mut Option<ItemPlan>,
    ) {
        let limits = self.user_settings().limits;
        let (Some(plan), Some(target), Some(specialist), false) = (
            plan.as_mut(),
            args.target.as_deref(),
            self.project_specialist(&args.specialist),
            limits.is_empty(),
        ) else {
            return;
        };
        let (Ok(key), Ok((kinds, registry)), Ok(snapshot)) =
            (ItemKey::parse(target), self.kinds(), self.snapshot())
        else {
            return;
        };
        let def = kinds.get(key.kind.as_str());
        let part = def.and_then(|def| Some((def, timed_slot(def, args.slot.as_deref())?)));
        let part = part.filter(|(_, part)| !self.joins_for(&args.specialist, &part.name));
        let record = self.item(&key).ok().flatten();
        let record = record.unwrap_or_else(|| ItemRecord::new(key.kind.clone(), key.id.clone()));
        let asked = part.and_then(|(_, part)| asked_length(&kinds, &record, &part.name));
        let (Some((def, part)), Some((_, asked))) = (part, asked) else {
            return;
        };
        let needs = repair::stage_needs_for(&specialist, graph, &kinds, &registry);
        let timed = timed_need(&needs, (def, part));
        let Some(stage) = timed.stage.clone() else {
            return;
        };
        let catalog = Catalog {
            models: &snapshot.0,
            providers: &snapshot.1,
            order: &snapshot.2,
        };
        let unfit = self.unfit_marks();
        let makers = makers_for(&catalog, &unfit, &timed.mime, timed.purpose.clone());
        let query = Query {
            mime: timed.mime,
            direction: Direction::Write,
            purpose: timed.purpose,
            needs_tools: false,
            family: None,
        };
        let reaches = |name: &str| limits::reach(&limits, name, asked).reaches();
        let others = other_makers(&query, (&catalog, &unfit, &registry), &reaches);
        plan.passed_over = dropped_short(graph, &stage, (&makers, &limits, &others), asked);
    }
}

#[cfg(test)]
mod tests;
