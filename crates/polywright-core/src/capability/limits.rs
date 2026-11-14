//! What the media models PolyWright ran were seen to make at most.
//!
//! Leviath's catalog says what a model puts out, not how much of it: no
//! model carries a length. Live run 16's model designer asked for 60 s of
//! level music, the composer passed `duration: 60` to its music model, and
//! the model answered with 30.8 s, twice; landing refused it each time,
//! correctly, and the user paid for a track nothing could make. PolyWright
//! learns such a limit the one way it can: by observing it.
//!
//! - **Learning.** When a sound or clip lands shorter than its spec asked,
//!   from a stage whose model is known, the shortfall is kept in the
//!   user's settings ([`Limits`], by the bare model name, never a
//!   provider), for every project on this machine; a longer shortfall
//!   replaces a shorter one: the record is the most the model was seen to
//!   make. One that lands longer than asked is kept the same way, as an
//!   [`Overrun`], replaced by a later one only when it did not predict
//!   that miss: what the model made the last time it overran an ask its
//!   record said it could reach (live run 10: a music model answered a 45 s
//!   ask with 55 to 63 s on twelve paid takes). Too short and too long
//!   are the part's contract's own judgment ([`within`]). A take that
//!   lands is kept too, as a [`Landed`], once per length asked, and drops
//!   a record it shows wrong ([`note_landed`]); a miss a kept landed take
//!   shows wrong is variance, not a limit, and is not kept ([`note_take`]):
//!   the same two questions ([`belies_short`], [`belies_long`]) either
//!   way, so the record is the same whichever came first (live run 11: a
//!   music model made 48.2 s of 45 s, then 62.7 s of the same 45 s, and
//!   every repair after was refused). A take that agrees with the records
//!   never writes.
//! - **Reaching.** A model reaches a length asked when it is not over
//!   the most it is known to make, landed takes counted
//!   ([`Observed::ceiling`]), nor under the least, unless it landed a take
//!   at that length ([`reach`]): the one question every place that picks
//!   or refuses a model asks.
//! - **Refusing.** For each media family and purpose, the models set up
//!   that could make it ([`makers_of`]) have a [`Ceiling`] once every one
//!   of them has a record of a limit: the longest any made, landed takes
//!   included ([`Observed::ceiling`]). A spec asking for more
//!   is refused with the one finding ([`over_limit`]) by the design
//!   check, the gap review and a dispatch, before anything is spent. A
//!   candidate with no record means no ceiling: the spec passes, and the
//!   first shortfall teaches it.
//!
//! Nothing is measured ahead: setting a project up never spends on a
//! sample to learn a limit, so the user never waits on one. A record an
//! older PolyWright kept from such a sample is dropped when the settings
//! are read ([`read_kept`]).
//!
//! - **Documented.** A model's own documentation often says the most it
//!   makes per request; the limit scout reads it ([`documented`]) and the
//!   finding is kept with its source, as a user's correction of it is. A
//!   correction wins over everything; a documented limit counts as the
//!   most the model makes until a later shortfall shows less
//!   ([`Observed::limit`]).
//! - **Forgetting.** The user can drop what takes taught of a model from
//!   Models & media, keeping what its documentation or they said
//!   ([`forget_seen`]): it is learned again from the next take.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};

use panel_spec::contract::media::within;
use polywright_context::kind::{KindDef, PartSlot};
use serde::{Deserialize, Serialize};

pub use polywright_context::kind::contracts::{
    Ceiling, Ceilings, between_models, exceeds, falls_below, no_ceiling, over_limit, under_least,
};

use super::purposes;
use super::resolve::{Catalog, StageNeed, bare_id};
use super::routing::{UnfitMarks, makers_of};
use super::{ModelInfo, overlaps};

pub mod documented;
pub use documented::{Documented, LimitSource, Lookup, LookupState, MediaLimit};

/// A sound or clip a model made shorter than it was asked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shortfall {
    /// The length its spec asked, in seconds.
    pub asked: f64,
    /// The length it made, in seconds.
    pub made: f64,
    /// When it landed.
    pub at: DateTime<Utc>,
}

/// A sound or clip a model made longer than it was asked, the last time it
/// overran an ask its record said it could reach ([`note_take`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Overrun {
    /// The length its spec asked, in seconds.
    pub asked: f64,
    /// The length it made, in seconds.
    pub made: f64,
    /// When it landed.
    pub at: DateTime<Utc>,
}

/// A sound or clip a model made within what it was asked: a take that
/// landed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Landed {
    /// The length its spec asked, in seconds.
    pub asked: f64,
    /// The length it made, in seconds.
    pub made: f64,
    /// When it landed.
    pub at: DateTime<Utc>,
}

/// The most landed takes one model's record keeps: one per length asked
/// ([`Observed::reached`]), the first that landed at it, never replaced
/// (a take that agrees with the records never writes). A user's projects
/// ask a model for a few lengths; past this many, the take kept longest
/// goes, so the settings stay small.
pub const LANDED_KEPT: usize = 8;

/// What one model was seen to make at most, and at least.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Observed {
    /// The takes it landed, one per length asked, the one kept longest
    /// first, at most [`LANDED_KEPT`]. A record kept before these were has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub landed: Vec<Landed>,
    /// The longest sound or clip it made when asked for more, when it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<Shortfall>,
    /// What it made the last time it overran an ask its record said it
    /// could reach, when it did: asks it reaches no more than that are out
    /// of its reach. A record with only one side is whole: the other is not
    /// known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overrun: Option<Overrun>,
    /// What its documentation says it makes at most, or what the user
    /// corrected that to, when either is known ([`documented`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub documented: Option<Documented>,
    /// Where looking its limit up stands, when it was looked up and found
    /// nothing, failed, or is under way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lookup: Option<Lookup>,
}

impl Observed {
    /// The most it was seen to make, in seconds: its shortfall's length.
    /// `None` when nothing shows one.
    pub fn made(&self) -> Option<f64> {
        self.seconds.as_ref().map(|short| short.made)
    }

    /// The least it is taken to make when asked for less, in seconds: what
    /// it made the last time it overran an ask its record said it could
    /// reach ([`Observed::overrun`]). `None` when nothing shows one.
    pub fn least(&self) -> Option<f64> {
        self.overrun.as_ref().map(|over| over.made)
    }

    /// The take it landed at `asked` seconds, when one is kept: one whose
    /// asked length is `asked` or within the band the part's contract
    /// admits of it ([`within`]). The one rule for a length the model is
    /// known to have reached: a miss there is variance, not a limit.
    pub fn reached(&self, asked: f64) -> Option<&Landed> {
        self.landed
            .iter()
            .find(|landed| within(asked, landed.asked))
    }

    /// The lengths asked it landed a take at that its record still reaches
    /// ([`Observed::reach`]), shortest first: what an agent is told it made
    /// as asked. A length the user's correction puts out of reach is left
    /// out.
    pub fn reached_lengths(&self) -> impl Iterator<Item = f64> + '_ {
        let mut asked: Vec<f64> = self.landed.iter().map(|take| take.asked).collect();
        asked.sort_by(f64::total_cmp);
        asked
            .into_iter()
            .filter(|asked| self.reach(*asked).reaches())
    }

    /// Whether the user corrected its limit: the correction then wins over
    /// everything takes showed.
    fn corrected(&self) -> bool {
        self.documented
            .as_ref()
            .is_some_and(|doc| doc.corrected_by_user)
    }

    /// The most it is known to make, as a ceiling counts it ([`ceiling`])
    /// and the short side of [`Observed::reach`] asks: its limit
    /// ([`Observed::limit`]), raised to the longest take it landed unless
    /// the user corrected it. A landed take counts as the longer of what was
    /// asked and what it made: a file the contract admits for a spec makes
    /// that spec's length. `None` with no limit: landed takes alone say
    /// nothing is short.
    pub fn ceiling(&self) -> Option<f64> {
        let limit = self.limit()?;
        if self.corrected() {
            return Some(limit);
        }
        let landed = self.landed.iter().map(|take| take.asked.max(take.made));
        Some(landed.fold(limit, f64::max))
    }

    /// How what it is known to make stands to `asked` seconds ([`Reach`]):
    /// short when `asked` is over the most it makes as a ceiling counts it
    /// ([`Observed::ceiling`], [`exceeds`]), the one number the design
    /// check asks too; long when under the least it is taken to make
    /// ([`falls_below`]) and it landed no take at that length
    /// ([`Observed::reached`]); else it reaches it.
    pub fn reach(&self, asked: f64) -> Reach {
        let landed = self.reached(asked).is_some();
        let short = (self.ceiling()).filter(|most| exceeds(asked, *most));
        let long = (self.least())
            .filter(|least| falls_below(asked, *least))
            .filter(|_| !landed);
        match (short, long) {
            (Some(most), _) => Reach::Short(most),
            (None, Some(least)) => Reach::Long(least),
            (None, None) => Reach::Reaches,
        }
    }
}

/// How a model's records stand to a length asked of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reach {
    /// Nothing known says it misses: it is tried.
    Reaches,
    /// It is known to make at most these seconds, less than asked.
    Short(f64),
    /// It is taken to make at least these seconds ([`Observed::least`]),
    /// more than asked.
    Long(f64),
}

impl Reach {
    /// Whether nothing known says it misses.
    pub fn reaches(self) -> bool {
        self == Self::Reaches
    }
}

/// How `model` (by any name a route gives it) stands to `asked` seconds,
/// as `limits` record it ([`Observed::reach`]); a model with no record
/// reaches it.
pub fn reach(limits: &Limits, model: &str, asked: f64) -> Reach {
    limits
        .get(bare_id(model))
        .map_or(Reach::Reaches, |seen| seen.reach(asked))
}

/// What every model was seen to make at most, by its bare name.
pub type Limits = BTreeMap<String, Observed>;

/// Read the kept [`Limits`], leaving out a record that says nothing: an
/// older PolyWright kept what a model made of a measuring sample in a
/// `probe` table, which is no longer read, so a model with only that has
/// no record.
pub fn read_kept<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Limits, D::Error> {
    let mut limits = Limits::deserialize(deserializer)?;
    limits.retain(|_, observed| *observed != Observed::default());
    Ok(limits)
}

/// The media families a length applies to.
const TIMED: [&str; 2] = ["audio/*", "video/*"];

/// The timed media family (`audio/*` or `video/*`) a part taking `accepts`
/// makes: the first family any type it takes falls under. `None` for a part
/// that takes neither.
pub fn timed_family(accepts: &[String]) -> Option<&'static str> {
    TIMED
        .into_iter()
        .find(|family| accepts.iter().any(|kind| overlaps(family, kind)))
}

/// Whether a take that landed at `asked` seconds shows wrong a shortfall
/// that made `made` seconds: `asked` is past what the shortfall says the
/// model makes ([`exceeds`]). One of the two questions a landed take and a
/// miss are weighed by, whichever came first ([`note_take`],
/// [`note_landed`]).
pub fn belies_short(asked: f64, made: f64) -> bool {
    exceeds(asked, made)
}

/// Whether a take that landed at `asked` seconds shows wrong an overrun
/// that made `made` seconds: the overrun says the model makes more than a
/// spec of `asked` admits ([`falls_below`]). The other of the two
/// questions ([`belies_short`]).
pub fn belies_long(asked: f64, made: f64) -> bool {
    falls_below(asked, made)
}

/// Keep in `limits` what `model` made, `made` seconds when asked for
/// `asked`, at `at`, as the part's contract judges it ([`within`]):
///
/// - shorter than asked, as its [`Shortfall`] when it is the first, longer
///   than the one kept, or shows the model makes less than its
///   documentation says;
/// - longer than asked, as its [`Overrun`] when it is the first, or the one
///   kept said the model reaches `asked` (a miss it predicted is no news);
/// - within what was asked, as a [`Landed`] take, dropping a record it
///   contradicts ([`note_landed`]).
///
/// A miss a kept landed take contradicts ([`belies_short`],
/// [`belies_long`]) is variance, not a limit, and is not kept: the record
/// is the same whether the landing or the miss came first.
///
/// Whether anything changed. A take that agrees with the records never
/// writes.
pub fn note_take(
    limits: &mut Limits,
    model: &str,
    (asked, made): (f64, f64),
    at: DateTime<Utc>,
) -> bool {
    let name = bare_id(model).to_string();
    if within(asked, made) {
        return note_landed(limits, &name, (asked, Some(made)), at);
    }
    let entry = limits.entry(name).or_default();
    if made > asked {
        let predicted = |kept: &Overrun| falls_below(asked, kept.made);
        let belied = entry
            .landed
            .iter()
            .any(|take| belies_long(take.asked, made));
        if belied || entry.overrun.as_ref().is_some_and(predicted) {
            return false;
        }
        entry.overrun = Some(Overrun { asked, made, at });
        return true;
    }
    if entry
        .landed
        .iter()
        .any(|take| belies_short(take.asked, made))
    {
        return false;
    }
    let longer_kept = entry.seconds.as_ref().is_some_and(|kept| kept.made >= made);
    if longer_kept && !entry.belies_docs(made, at) {
        return false;
    }
    entry.seconds = Some(Shortfall { asked, made, at });
    true
}

/// Whether a take of `model` (by any name a route gives it) that lands at
/// `asked` seconds would change its record in `limits`: no take is kept
/// at that length ([`Observed::reached`]), or the record says the model
/// misses it ([`belies_short`], [`belies_long`]). A landing that is no
/// news need not be measured.
pub fn landing_is_news(limits: &Limits, model: &str, asked: f64) -> bool {
    limits.get(bare_id(model)).is_none_or(|seen| {
        let short = (seen.seconds.as_ref()).is_some_and(|kept| belies_short(asked, kept.made));
        let long = (seen.overrun.as_ref()).is_some_and(|kept| belies_long(asked, kept.made));
        seen.reached(asked).is_none() || short || long
    })
}

/// Keep in `model`'s record in `limits` (by any name a route gives it) a
/// take of it that landed at `at`, asked for `asked` seconds, of `made`
/// seconds when it could be measured, unless one at that length is kept
/// already ([`Observed::reached`]): the first at a length is kept, and
/// past [`LANDED_KEPT`] lengths the one kept longest goes. And drop what it
/// shows wrong, measured or not: a shortfall that says `asked` is more
/// than the model makes ([`belies_short`]), an overrun that says it is
/// less ([`belies_long`]). A documented limit, or the user's correction of
/// it, is left as it is; a record left saying nothing goes. Whether
/// anything changed.
///
/// A take that lands where a record says the model misses comes only when
/// the model ran on such an ask, which the pass-over and the refusal up
/// front keep from happening on most paths: when the record was written
/// while the run was out (another task, or another project on this
/// machine, learned it), or when a task started without the refusal up
/// front found no other model that reaches the length and so ran on the
/// one listed. Otherwise a record stays until the user clears it in
/// Models & media ([`forget_seen`]). A miss after a take landed that the
/// take contradicts is not kept ([`note_take`]).
pub fn note_landed(
    limits: &mut Limits,
    model: &str,
    (asked, made): (f64, Option<f64>),
    at: DateTime<Utc>,
) -> bool {
    let name = bare_id(model).to_string();
    if made.is_some() {
        limits.entry(name.clone()).or_default();
    }
    let Some(entry) = limits.get_mut(&name) else {
        return false;
    };
    let fresh = made.filter(|_| entry.reached(asked).is_none());
    if let Some(made) = fresh {
        entry.landed.push(Landed { asked, made, at });
        if entry.landed.len() > LANDED_KEPT {
            entry.landed.remove(0);
        }
    }
    let short = (entry.seconds.as_ref()).is_some_and(|kept| belies_short(asked, kept.made));
    let long = (entry.overrun.as_ref()).is_some_and(|kept| belies_long(asked, kept.made));
    if short {
        entry.seconds = None;
    }
    if long {
        entry.overrun = None;
    }
    if *entry == Observed::default() {
        limits.remove(&name);
    }
    fresh.is_some() || short || long
}

/// The take `model` (by any name a route gives it) landed at `asked`
/// seconds, as `limits` keep it ([`Observed::reached`]), when one is.
pub fn landed_at<'a>(limits: &'a Limits, model: &str, asked: f64) -> Option<&'a Landed> {
    limits.get(bare_id(model))?.reached(asked)
}

/// Drop from `model`'s record in `limits` (by any name a route gives it)
/// what takes of it taught: its shortfall, its overrun and the takes it
/// landed. Its documented
/// limit, the user's correction of it and where looking it up stands are
/// left as they are; a record left saying nothing goes. Whether anything
/// changed: a model with nothing learned from takes is left alone.
pub fn forget_seen(limits: &mut Limits, model: &str) -> bool {
    let model = bare_id(model);
    let Some(entry) = limits.get_mut(model) else {
        return false;
    };
    let landed = !std::mem::take(&mut entry.landed).is_empty();
    let learned = entry.seconds.take().is_some() | entry.overrun.take().is_some() | landed;
    if *entry == Observed::default() {
        limits.remove(model);
    }
    learned
}

/// The most the models `makers` were seen to make, in seconds: the
/// longest of their records in `limits` ([`Observed::ceiling`]), when
/// every one shows one. `None` with no maker, or one with no record of a
/// limit: nothing is known to be short.
pub fn ceiling(makers: &[ModelInfo], limits: &Limits) -> Option<f64> {
    let known = makers
        .iter()
        .map(|model| limits.get(bare_id(&model.model))?.ceiling())
        .collect::<Option<Vec<_>>>()?;
    known.into_iter().reduce(f64::max)
}

/// The models set up that could make a sound or clip of the family `mime`
/// for `purpose` ([`makers_of`]), in the catalog's order.
pub fn makers_for(
    catalog: &Catalog<'_>,
    unfit: &UnfitMarks,
    mime: &str,
    purpose: Option<String>,
) -> Vec<ModelInfo> {
    let need = StageNeed {
        stage: mime.to_string(),
        writes: vec![mime.to_string()],
        purpose,
        ..StageNeed::default()
    };
    makers_of(&need, catalog, unfit)
}

/// The ceiling of every timed media family for every purpose PolyWright
/// knows, and for none ([`Ceiling`]), as `catalog` and `unfit` say which
/// models could make each and `limits` what they were seen to make: only
/// those with one. Empty when nothing was seen to be short.
pub fn ceilings(catalog: &Catalog<'_>, unfit: &UnfitMarks, limits: &Limits) -> Vec<Ceiling> {
    if limits.is_empty() {
        return Vec::new();
    }
    let purposes = std::iter::once(None).chain(purposes::known().into_iter().map(Some));
    let mut found = Vec::new();
    for purpose in purposes {
        for mime in TIMED {
            let makers = makers_for(catalog, unfit, mime, purpose.clone());
            if let Some(seconds) = ceiling(&makers, limits) {
                found.push(Ceiling {
                    mime: mime.to_string(),
                    purpose: purpose.clone(),
                    seconds,
                });
            }
        }
    }
    found
}

/// What the media `mime` of `slot` of `kind` is for: the slot's purpose,
/// else the one the kind's and the slot's words say
/// ([`purposes::infer`]), as the models and media section reads them.
pub fn slot_purpose(kind: &KindDef, slot: &PartSlot, mime: &str) -> Option<String> {
    let words = format!("{} {} {}", kind.name, kind.description, slot.description);
    slot.purpose
        .clone()
        .or_else(|| purposes::infer(mime, &words))
}

/// The most the media `slot` of `kind` takes can be made, in seconds, as
/// `ceilings` say ([`ceilings`]): the ceiling of the first type the slot
/// takes that one covers, for the slot's purpose ([`slot_purpose`]).
pub fn ceiling_of(ceilings: &[Ceiling], kind: &KindDef, slot: &PartSlot) -> Option<f64> {
    slot.accepts.iter().find_map(|mime| {
        let purpose = slot_purpose(kind, slot, mime);
        ceilings
            .iter()
            .find(|known| overlaps(&known.mime, mime) && known.purpose == purpose)
            .map(|known| known.seconds)
    })
}

#[cfg(test)]
mod tests;
