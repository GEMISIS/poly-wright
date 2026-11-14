//! What a media model's own documentation says it makes at most, looked
//! up by the limit scout, and the user's correction of it.
//!
//! No provider catalog carries a length, but a model card or an API
//! reference usually says the most a model makes per request ("up to 30
//! seconds"). The limit scout reads it for the models a design is routed
//! to ([`routed_makers`]). Which of them to look up is decided and stamped
//! in one settings write ([`begin_lookups`]), so two designs at once never
//! look the same model up twice; the outcome is stamped when the run ends:
//! a finding is kept with its source ([`note_documented`]), "unknown"
//! waits [`LOOK_AGAIN_DAYS`] and a failed run [`RETRY_DAYS`]
//! ([`note_lookup`], [`to_look_up`]). The user can correct the number
//! ([`correct`]), and a correction wins over everything.
//!
//! A documented limit is the most the model makes, the way a shortfall
//! is, until a later shortfall shows it makes less
//! ([`Observed::limit`]): the model made less than its documentation
//! says, and what it made is what counts.

use std::collections::BTreeSet;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use super::{Landed, Limits, Observed, TIMED, exceeds, makers_for};
use crate::capability::purposes;
use crate::capability::resolve::{Catalog, Scope, StageNeed, StagePick, bare_id};
use crate::capability::routing::{UnfitMarks, resolve_routed};

/// How long a model whose documentation said nothing is left before it
/// is looked up again, in days.
pub const LOOK_AGAIN_DAYS: i64 = 30;

/// How long a model whose look-up failed, or never came back, is left
/// before it is looked up again, in days.
pub const RETRY_DAYS: i64 = 1;

/// Whether `seconds` is a length a model can be held to: a finite number
/// above zero.
pub fn is_length(seconds: f64) -> bool {
    seconds.is_finite() && seconds > 0.0
}

/// The most a model makes per request, as its documentation says, or as
/// the user corrected it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Documented {
    /// The length, in seconds.
    pub seconds: f64,
    /// The page that says so; empty for a correction of nothing found.
    #[serde(default)]
    pub source_url: String,
    /// When it was found, or corrected.
    pub at: DateTime<Utc>,
    /// Whether the user set it: it then wins over everything.
    #[serde(default)]
    pub corrected_by_user: bool,
}

/// Where looking a model's limit up stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LookupState {
    /// The limit scout is looking.
    Looking,
    /// It looked, and no page said.
    Unknown,
    /// Its run failed, or could not start.
    Failed,
}

/// A look-up of a model's limit: where it stands, and since when.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lookup {
    /// Where it stands.
    pub state: LookupState,
    /// When it started, or ended.
    pub at: DateTime<Utc>,
}

impl Lookup {
    /// When the model may be looked up again: a look-up that found
    /// nothing after [`LOOK_AGAIN_DAYS`], one that failed (or was lost to
    /// a restart while looking) after [`RETRY_DAYS`].
    pub fn again_at(&self) -> DateTime<Utc> {
        let wait = match self.state {
            LookupState::Unknown => LOOK_AGAIN_DAYS,
            LookupState::Looking | LookupState::Failed => RETRY_DAYS,
        };
        self.at + Duration::days(wait)
    }
}

impl Observed {
    /// The most the model is known to make, in seconds: the user's
    /// correction when there is one; else its documented limit, or the
    /// most it was seen to make when that is more, unless a shortfall
    /// later than the documentation showed it makes less, when what it
    /// made counts ([`Observed::made`]). `None` when nothing is known.
    pub fn limit(&self) -> Option<f64> {
        let made = self.made();
        match &self.documented {
            None => made,
            Some(doc) if doc.corrected_by_user => Some(doc.seconds),
            Some(_) if self.superseded() => made,
            Some(doc) => Some(made.map_or(doc.seconds, |made| made.max(doc.seconds))),
        }
    }

    /// Whether a shortfall later than the documented limit made less than
    /// it says: the model makes less than its documentation.
    fn superseded(&self) -> bool {
        let (Some(doc), Some(short)) = (&self.documented, &self.seconds) else {
            return false;
        };
        !doc.corrected_by_user && short.at > doc.at && exceeds(doc.seconds, short.made)
    }

    /// Whether a shortfall of `made` seconds at `at` shows the model makes
    /// less than its documented limit, while the shortfall kept predates
    /// it: the new one replaces the kept one, however long that is.
    pub(super) fn belies_docs(&self, made: f64, at: DateTime<Utc>) -> bool {
        let Some(doc) = &self.documented else {
            return false;
        };
        let kept_before = self.seconds.as_ref().is_none_or(|kept| kept.at <= doc.at);
        !doc.corrected_by_user && at > doc.at && exceeds(doc.seconds, made) && kept_before
    }
}

/// Of `models`, those to look up at `now` ([`to_look_up`]), each once,
/// stamped in `limits` as being looked up: the caller saves `limits` in
/// the same write it read them in, then starts the look-ups.
pub fn begin_lookups(limits: &mut Limits, models: &[String], now: DateTime<Utc>) -> Vec<String> {
    let mut begun: Vec<String> = Vec::new();
    for model in models.iter().map(|model| bare_id(model).to_string()) {
        if begun.contains(&model) || !to_look_up(limits, &model, now) {
            continue;
        }
        note_lookup(limits, &model, LookupState::Looking, now);
        begun.push(model);
    }
    begun
}

/// Keep in `limits` where looking `model` up stands, as of `at`.
pub fn note_lookup(limits: &mut Limits, model: &str, state: LookupState, at: DateTime<Utc>) {
    let entry = limits.entry(bare_id(model).to_string()).or_default();
    entry.lookup = Some(Lookup { state, at });
}

/// Keep in `limits` that `model`'s documentation, at `source_url`, says it
/// makes at most `seconds`, found at `at`; the look-up is over. Whether
/// it was written: a length that is no length is kept as "unknown", and a
/// model the user corrected keeps its correction.
pub fn note_documented(
    limits: &mut Limits,
    model: &str,
    (seconds, source_url): (f64, &str),
    at: DateTime<Utc>,
) -> bool {
    if !is_length(seconds) {
        note_lookup(limits, model, LookupState::Unknown, at);
        return false;
    }
    let entry = limits.entry(bare_id(model).to_string()).or_default();
    entry.lookup = None;
    if entry
        .documented
        .as_ref()
        .is_some_and(|doc| doc.corrected_by_user)
    {
        return false;
    }
    entry.documented = Some(Documented {
        seconds,
        source_url: source_url.to_string(),
        at,
        corrected_by_user: false,
    });
    true
}

/// Keep in `limits` the user's correction: `model` makes at most
/// `seconds`, as of `at`, with the source it had kept. Whether it was
/// written: a length that is no length ([`is_length`]) is not.
pub fn correct(limits: &mut Limits, model: &str, seconds: f64, at: DateTime<Utc>) -> bool {
    if !is_length(seconds) {
        return false;
    }
    let entry = limits.entry(bare_id(model).to_string()).or_default();
    let source_url = entry
        .documented
        .take()
        .map(|doc| doc.source_url)
        .unwrap_or_default();
    entry.documented = Some(Documented {
        seconds,
        source_url,
        at,
        corrected_by_user: true,
    });
    entry.lookup = None;
    true
}

/// Whether `model` is to be looked up at `now`: it has no documented
/// limit nor a correction, and no look-up of it waits ([`Lookup::again_at`]).
pub fn to_look_up(limits: &Limits, model: &str, now: DateTime<Utc>) -> bool {
    let Some(entry) = limits.get(bare_id(model)) else {
        return true;
    };
    let waiting = entry.lookup.is_some_and(|lookup| now < lookup.again_at());
    entry.documented.is_none() && !waiting
}

/// The bare names of the models a design's sounds and clips are routed
/// to, each once: for each of `wants` (a timed family, `audio/*` or
/// `video/*`, and what it is for), the model an agent's stage making it
/// runs on ([`resolve_routed`]). A want for speech, or routed to a model
/// made for speech, is left out: how long it runs follows its text.
pub fn routed_makers(
    catalog: &Catalog<'_>,
    unfit: &UnfitMarks,
    wants: &[(String, Option<String>)],
) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for (mime, purpose) in wants {
        if !TIMED.contains(&mime.as_str()) || purpose.as_deref() == Some("speech") {
            continue;
        }
        let need = StageNeed {
            stage: mime.clone(),
            writes: vec![mime.clone()],
            purpose: purpose.clone(),
            ..StageNeed::default()
        };
        let StagePick::Model { route } = resolve_routed(&need, catalog, Scope::Agent, unfit).pick
        else {
            continue;
        };
        let name = bare_id(&route.model).to_string();
        if !spoken(&name) && !found.contains(&name) {
            found.push(name);
        }
    }
    found
}

/// Whether `model` is made for speech.
fn spoken(model: &str) -> bool {
    purposes::fitness(model, "speech") == purposes::Fitness::Verified
}

/// Where a model's limit comes from, for its row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LimitSource {
    /// The user set it, over the page it came from when there was one.
    Corrected {
        /// The page the documented limit came from, if any.
        source_url: Option<String>,
    },
    /// Its documentation, at this page.
    Documented {
        /// The page.
        source_url: String,
    },
    /// What it was seen to make when asked for more, which is more than
    /// its documentation says, or what a later shortfall showed.
    Seen,
    /// The limit scout is looking it up.
    Looking,
    /// The limit scout looked, and no page said; looked up again at the
    /// time given.
    NotSaid {
        /// When it may be looked up again.
        again: DateTime<Utc>,
    },
    /// The last look-up failed; tried again at the time given.
    Failed {
        /// When it may be looked up again.
        again: DateTime<Utc>,
    },
    /// Nothing says it, and it was never looked up.
    Unknown,
}

/// One media model's limit, as Models & media shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaLimit {
    /// The model's bare name.
    pub model: String,
    /// The most it is known to make, in seconds ([`Observed::limit`]).
    pub seconds: Option<f64>,
    /// Where that comes from.
    pub source: LimitSource,
    /// The least it makes when asked for less, in seconds, when a take
    /// showed it ([`Observed::least`]).
    pub least: Option<f64>,
    /// The takes it landed ([`Observed::landed`]), shortest asked first.
    pub landed: Vec<Landed>,
    /// Whether the row shows something takes taught, which forgetting
    /// removes ([`super::forget_seen`]): an overrun, a landed take, or a
    /// shortfall that is the number it shows. A shortfall under a correction or a documented
    /// limit shows nothing, so forgetting it would change nothing seen.
    pub learned: bool,
}

impl MediaLimit {
    /// `model`'s row, from its record `seen`. A documented limit is shown
    /// as such only while it is the number shown: one the model was seen
    /// to beat, or a later shortfall belied, shows as seen.
    pub fn of(model: &str, seen: &Observed) -> Self {
        let made = seen.made();
        let source = match (&seen.documented, seen.lookup) {
            (Some(doc), _) if doc.corrected_by_user => LimitSource::Corrected {
                source_url: Some(doc.source_url.clone()).filter(|url| !url.is_empty()),
            },
            (Some(doc), _) if !seen.superseded() && made.is_none_or(|m| m <= doc.seconds) => {
                LimitSource::Documented {
                    source_url: doc.source_url.clone(),
                }
            }
            _ if made.is_some() => LimitSource::Seen,
            (_, Some(lookup)) => match lookup.state {
                LookupState::Looking => LimitSource::Looking,
                LookupState::Unknown => LimitSource::NotSaid {
                    again: lookup.again_at(),
                },
                LookupState::Failed => LimitSource::Failed {
                    again: lookup.again_at(),
                },
            },
            _ => LimitSource::Unknown,
        };
        let learned =
            seen.overrun.is_some() || !seen.landed.is_empty() || source == LimitSource::Seen;
        let mut landed = seen.landed.clone();
        landed.sort_by(|a, b| a.asked.total_cmp(&b.asked));
        Self {
            model: model.to_string(),
            seconds: seen.limit(),
            source,
            least: seen.least(),
            landed,
            learned,
        }
    }
}

/// A row for every model set up that makes a sound or clip (speech models
/// left out), and every model `limits` holds a record of, by name.
pub fn rows(catalog: &Catalog<'_>, unfit: &UnfitMarks, limits: &Limits) -> Vec<MediaLimit> {
    let mut names: BTreeSet<String> = TIMED
        .iter()
        .flat_map(|mime| makers_for(catalog, unfit, mime, None))
        .map(|model| bare_id(&model.model).to_string())
        .filter(|name| !spoken(name))
        .collect();
    names.extend(limits.keys().cloned());
    let blank = Observed::default();
    names
        .iter()
        .map(|name| MediaLimit::of(name, limits.get(name).unwrap_or(&blank)))
        .collect()
}

#[cfg(test)]
mod tests;
