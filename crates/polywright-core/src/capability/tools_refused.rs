//! The media models whose provider refused the tools PolyWright's media
//! stage sends, on this machine, for a while.
//!
//! A media stage names `submit_output`, so Leviath sends its model a tool
//! definition. Some providers refuse that for some models (Google, live
//! setup 2026-11-10: "Function calling is not enabled for this model").
//! That says nothing about what the model can make: it is the stage's
//! shape, which Leviath may change (GEMISIS/leviath#1100). So it is not a
//! project's unfit mark for a purpose
//! ([`super::routing::UnfitMarks`], kept for good): it is kept in the
//! user's settings ([`ToolsRefused`], by the bare model name), for every
//! project on this machine, and lapses after [`HOLDS_DAYS`] days, when
//! the model is tried again.
//!
//! While it holds, a dispatch treats the model as unfit for every media
//! stage's purpose ([`as_marks`]), so another model the stage names comes
//! first.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use super::resolve::{StageNeed, bare_id};
use super::routing::UnfitMarks;

/// How long a refusal holds, in days.
pub const HOLDS_DAYS: i64 = 7;

/// A model's provider refused the tools a media stage sends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refused {
    /// What the provider said, in a sentence.
    pub reason: String,
    /// When the model is tried again.
    pub until: DateTime<Utc>,
}

/// Every model refused so, by its bare name.
pub type ToolsRefused = BTreeMap<String, Refused>;

/// Keep in `refused` that `model`'s provider refused the tools, for
/// `reason`, at `now`: it holds [`HOLDS_DAYS`] days. When it is tried again.
pub fn note(
    refused: &mut ToolsRefused,
    model: &str,
    reason: &str,
    now: DateTime<Utc>,
) -> DateTime<Utc> {
    let until = now + Duration::days(HOLDS_DAYS);
    let kept = Refused {
        reason: reason.to_string(),
        until,
    };
    refused.insert(bare_id(model).to_string(), kept);
    until
}

/// Whether `refused` holds for `model` at `now`.
pub fn holds(refused: &ToolsRefused, model: &str, now: DateTime<Utc>) -> bool {
    refused
        .get(bare_id(model))
        .is_some_and(|kept| now < kept.until)
}

/// `marks`, with each model `refused` still holds for at `now` marked unfit,
/// until its refusal lapses, for the purpose of every one of `needs` that
/// has one: what a dispatch orders a stage's models by.
pub fn as_marks(
    refused: &ToolsRefused,
    needs: &[StageNeed],
    mut marks: UnfitMarks,
    now: DateTime<Utc>,
) -> UnfitMarks {
    let holding = refused
        .iter()
        .filter(|(model, _)| holds(refused, model, now));
    for (model, kept) in holding {
        for purpose in needs.iter().filter_map(|need| need.purpose.as_deref()) {
            marks.mark_unfit_until(model, purpose, &kept.reason, Some(kept.until));
        }
    }
    marks
}

#[cfg(test)]
mod tests;
