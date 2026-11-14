//! Which models set up make a media type, as the models and media section
//! says them: every one, PolyWright's first pick first, and what each is
//! known to make of a sound or clip.
//!
//! Live run 10's composer read only the first music model and wrote "the
//! only music model Leviath offers" while two were set up; the run had left
//! that one out and its takes came from the other. The line now names the
//! models a stage could run on ([`makers_for`], the same ones the refusal up
//! front and the pass-over weigh), the resolver's pick first, so no run
//! reads one as the only one. Where a run's stage starts is the run's own
//! note ([`crate::pass_over::left_out`]): an agent with its own list may
//! start elsewhere.

use polywright_core::capability::ModelInfo;
use polywright_core::capability::limits::{Limits, Observed, Reach};
use polywright_core::capability::resolve::{StagePick, bare_id};

use super::pick_words;
use crate::pass_over::{said_reach, said_seconds};

/// How many models a type's line names before it says how many more
/// there are: enough for the few a user sets up for one type, few enough
/// to keep the line one line.
pub(crate) const NAMED: usize = 3;

/// What `model` is known to make, as `seen` records it, in the words a
/// refusal up front uses ([`said_reach`]): the most it makes ("up to N
/// s"), the least it makes when asked for less ("N s or more"), or both
/// as a span ("N to M s"). Records that disagree (a least over the most)
/// are each said as known, never as a span. The lengths it landed a take
/// at follow ("made 45 s as asked"), those its record still reaches
/// ([`Observed::reached_lengths`]). The most is the one the design check
/// holds to ([`Observed::ceiling`]). `None` with none of these.
pub(crate) fn said_known(model: &str, seen: &Observed) -> Option<String> {
    let lengths: Vec<String> = seen.reached_lengths().map(said_seconds).collect();
    let made = match lengths.split_last() {
        Some((last, [])) => Some(format!("made {last} s as asked")),
        Some((last, rest)) => Some(format!("made {} and {last} s as asked", rest.join(", "))),
        None => None,
    };
    match (said_limits(model, seen), made) {
        (Some(limits), Some(made)) => Some(format!("{limits}, though it {made}")),
        (Some(limits), None) => Some(limits),
        (None, Some(made)) => Some(format!("{model} {made}")),
        (None, None) => None,
    }
}

/// What `model`'s limits say it makes, as [`said_known`] begins.
fn said_limits(model: &str, seen: &Observed) -> Option<String> {
    match (seen.ceiling(), seen.least()) {
        (Some(most), None) => Some(said_reach(model, Reach::Short(most))),
        (None, Some(least)) => Some(said_reach(model, Reach::Long(least))),
        (Some(most), Some(least)) if least <= most => Some(format!(
            "{model} makes {} to {} s",
            said_seconds(least),
            said_seconds(most)
        )),
        (Some(most), Some(least)) => Some(format!(
            "{model} is known to make up to {} s, yet made {} s or more when asked for less",
            said_seconds(most),
            said_seconds(least)
        )),
        (None, None) => None,
    }
}

/// Where a stage making a type runs, in words: on `pick` (the resolver's
/// pick) when it is the one model set up of `makers`; else on each of
/// them, the pick first and marked as PolyWright's first pick, at most
/// [`NAMED`] then how many more. `limits`, for a sound or clip, adds what
/// each named model is known to make ([`said_known`]). A pick that is no
/// model set up (a provider to connect, nothing offered) reads as
/// [`pick_words`] says.
pub(crate) fn made_words(
    pick: &StagePick,
    makers: &[ModelInfo],
    limits: Option<&Limits>,
) -> String {
    let StagePick::Model { route } = pick else {
        return pick_words(pick);
    };
    let mut named: Vec<(String, String)> =
        vec![(bare_id(&route.model).to_string(), route.provider.clone())];
    for model in makers {
        let name = bare_id(&model.model);
        if !named.iter().any(|(known, _)| known == name) {
            named.push((name.to_string(), model.provider.clone()));
        }
    }
    let more = named.len().saturating_sub(NAMED);
    named.truncate(NAMED);
    let each: Vec<String> = named
        .iter()
        .map(|(name, provider)| format!("on {name} ({provider}, set up)"))
        .collect();
    let mut words = match each.split_first() {
        Some((first, rest)) if !rest.is_empty() => {
            format!(
                "{first}, PolyWright's first pick, or {}",
                rest.join(", or ")
            )
        }
        _ => each.concat(),
    };
    if more > 0 {
        words.push_str(&format!(", or on {more} more set up"));
    }
    let known: Vec<String> = named
        .iter()
        .filter_map(|(name, _)| said_known(name, limits?.get(name)?))
        .collect();
    if !known.is_empty() {
        words.push_str(&format!("; {}", known.join(" and ")));
    }
    words
}

#[cfg(test)]
mod tests;
