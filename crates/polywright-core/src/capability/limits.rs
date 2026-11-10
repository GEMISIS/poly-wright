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
//!   provider), for every project on this machine. A success never
//!   writes, and a longer shortfall replaces a shorter one: the record is
//!   the most the model was seen to make ([`note_shortfall`]).
//! - **Refusing.** For each media family and purpose, the models set up
//!   that could make it ([`makers_of`]) have a [`Ceiling`] once every one
//!   of them has a record: the longest any made. A spec asking for more
//!   is refused with the one finding ([`over_limit`]) by the design
//!   check, the gap review and a dispatch, before anything is spent. A
//!   candidate with no record means no ceiling: the spec passes, and the
//!   first shortfall teaches it.
//!
//! Nothing is measured ahead: setting a project up never spends on a
//! sample to learn a limit, so the user never waits on one. A record an
//! older PolyWright kept from such a sample is dropped when the settings
//! are read ([`read_kept`]).

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};

use polywright_context::kind::{KindDef, PartSlot};
use serde::{Deserialize, Serialize};

pub use polywright_context::kind::contracts::{Ceiling, Ceilings, exceeds, no_ceiling, over_limit};

use super::purposes;
use super::resolve::{Catalog, StageNeed, bare_id};
use super::routing::{UnfitMarks, makers_of};
use super::{ModelInfo, overlaps};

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

/// What one model was seen to make at most.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Observed {
    /// The longest sound or clip it made when asked for more, when it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<Shortfall>,
}

impl Observed {
    /// The most it was seen to make, in seconds: its shortfall's length.
    /// `None` when nothing shows one.
    pub fn made(&self) -> Option<f64> {
        self.seconds.as_ref().map(|short| short.made)
    }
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

/// Keep in `limits` that `model` made `made` seconds when asked for
/// `asked`, at `at`, when that is a shortfall and the most the model was
/// seen to make: a first record, or one longer than the one kept. Whether
/// anything changed. A length that met what was asked never writes.
pub fn note_shortfall(
    limits: &mut Limits,
    model: &str,
    (asked, made): (f64, f64),
    at: DateTime<Utc>,
) -> bool {
    if !exceeds(asked, made) {
        return false;
    }
    let entry = limits.entry(bare_id(model).to_string()).or_default();
    if entry.seconds.as_ref().is_some_and(|kept| kept.made >= made) {
        return false;
    }
    entry.seconds = Some(Shortfall { asked, made, at });
    true
}

/// The most the models `makers` were seen to make, in seconds: the
/// longest of their records in `limits`, when every one shows one. `None`
/// with no maker, or one with no record: nothing is known to be short.
pub fn ceiling(makers: &[ModelInfo], limits: &Limits) -> Option<f64> {
    let known = makers
        .iter()
        .map(|model| limits.get(bare_id(&model.model))?.made())
        .collect::<Option<Vec<_>>>()?;
    known.into_iter().reduce(f64::max)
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
            let need = StageNeed {
                stage: mime.to_string(),
                writes: vec![mime.to_string()],
                purpose: purpose.clone(),
                ..StageNeed::default()
            };
            let makers = makers_of(&need, catalog, unfit);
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
