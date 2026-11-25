//! What the media models were seen to make at most, learned as a piece
//! lands and held to before the next is paid for
//! ([`polywright_core::capability::limits`]).
//!
//! Live run 16's model designer asked for 60 s of level music; the music
//! model made 30.8 s, twice, and landing refused both. Nothing in Leviath's
//! catalog says how long a model's clip can be, so PolyWright learns it
//! from what lands:
//!
//! - **Learning** ([`Service::note_take`]): a sound or clip landing
//!   refuses for its length, shorter or longer than its spec asked, is
//!   kept in the user's settings by the bare name of the model that made
//!   it: the one the stage making that family certainly ran on
//!   ([`Service::made_on`]), by the run's own record, which follows a call
//!   moved to the next model when the one it started on failed
//!   ([`crate::answered`]). When that is not certain, nothing is learned.
//!   A take that lands is kept too, once per length asked, and drops a
//!   record it shows wrong: a later miss at a length the model landed is
//!   variance, not its limit ([`limits::reach`]).
//! - **Holding to** ([`Service::ceilings`]): the models set up that could
//!   make each media type for each purpose have a ceiling once every one
//!   was seen to fall short. The design check refuses a kind's spec over
//!   it (the proposal's, the model designer's through its desk), and a
//!   dispatch of a part over it is
//!   refused before it starts ([`Service::length_refusal`]): the Project
//!   Agent's and a panel button's. Each says the one finding
//!   ([`over_limit`]), whose fix is segments and a join: a part an agent
//!   makes in segments and joins ([`crate::segments`]) is never refused
//!   for its length. The media editor's repair of a part whose length
//!   fell short is not started when every model the change runs on is
//!   known to miss that length ([`Service::edit_length_refusal`]).
//! - **Between models**: a length every model that could make a part is
//!   known to miss, some making less and some more ([`limits::reach`]),
//!   is no ceiling, so only a dispatch refuses it, with what each model
//!   makes ([`between_models`], or [`under_least`] when every one makes
//!   more). The design check holds to the ceiling alone.

use panel_spec::contract::media::{AudioSpec, VideoSpec};
use polywright_core::capability::limits::{
    self, Ceiling, Reach, between_models, makers_for, over_limit, under_least,
};
use polywright_core::capability::resolve::{Catalog, bare_id};
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::contracts::feeds::{self, Reader};
use polywright_core::kind::{Contract, KindCatalog, KindDef, PartSlot};
use serde_json::{Value, json};

use crate::data_parts::said;
use crate::pass_over::{said_reach, timed_need};
use crate::service::Service;

/// Why a task on a sound or clip can't start, before anything is spent
/// ([`Service::length_refusal`]): what it asks against what the models
/// connected make, the spec values that is held to (`seconds`), and who
/// sets each for the item and how one is changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LengthRefusal {
    /// The refusal, in a sentence or two.
    pub(crate) said: String,
    /// The spec values it is held to.
    pub(crate) held: Vec<String>,
    /// Who sets each of them, and how one is changed
    /// ([`feeds::Reader::Asker`]).
    pub(crate) set_by: Vec<String>,
}

impl LengthRefusal {
    /// It whole, as a dispatch is refused with it: the refusal, then who
    /// sets the length.
    pub(crate) fn whole(self) -> String {
        std::iter::once(self.said)
            .chain(self.set_by)
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// The part of `def` a task filling its sound or clip makes: the one
/// named `slot`, else the first that holds a sound or clip.
pub(crate) fn timed_slot<'a>(def: &'a KindDef, slot: Option<&str>) -> Option<&'a PartSlot> {
    let timed = |contract: Contract| matches!(contract, Contract::Audio | Contract::Video);
    def.parts
        .iter()
        .filter(|part| slot.is_none_or(|named| named == part.name))
        .find(|part| part.contract.is_some_and(|c| timed(c.contract)))
}

/// The length the part `slot` of `record` is made at, as `catalog`
/// resolves its spec for the item, with its contract; `None` for a part
/// whose spec can't be resolved or says no length. `slot` is a sound or
/// clip ([`timed_slot`]).
pub(crate) fn asked_length(
    catalog: &KindCatalog,
    record: &ItemRecord,
    slot: &str,
) -> Option<(Contract, f64)> {
    let kind = record.kind.as_str();
    let spec = catalog
        .part_spec(kind, slot, &record.fields)
        .and_then(Result::ok)?;
    let seconds = match spec.contract.contract {
        Contract::Audio => AudioSpec::of(&spec.spec).and_then(|audio| audio.seconds),
        _ => VideoSpec::of(&spec.spec).and_then(|video| video.seconds),
    }?;
    Some((spec.contract.contract, seconds))
}

impl Service {
    /// The most the models set up were seen to make of each media type
    /// for each purpose ([`limits::ceilings`]); none, and no model read,
    /// when nothing was ever seen to be short.
    pub(crate) fn ceilings(&self) -> Vec<Ceiling> {
        let limits = self.user_settings().limits;
        if limits.is_empty() {
            return Vec::new();
        }
        let Ok(snapshot) = self.snapshot() else {
            return Vec::new();
        };
        let catalog = Catalog {
            models: &snapshot.0,
            providers: &snapshot.1,
            order: &snapshot.2,
        };
        limits::ceilings(&catalog, &self.unfit_marks(), &limits)
    }

    /// The known limits as the model designer is told them:
    /// `{"<model>": {"seconds": <the most it is known to make>, "least":
    /// <the least it is taken to make>}}`, each side only when it is
    /// known: the most as the design check counts it, landed takes and a
    /// documented limit or a correction included
    /// ([`limits::Observed::ceiling`]), the least from what it made when
    /// asked for less ([`limits::Observed::least`]); and `"made"`, the
    /// lengths asked it landed a take at that its record still reaches
    /// ([`limits::Observed::reached_lengths`]).
    pub(crate) fn known_limits(&self) -> Value {
        let limits = self.user_settings().limits;
        let known = limits.iter().filter_map(|(model, seen)| {
            let sides = [("seconds", seen.ceiling()), ("least", seen.least())];
            let mut said: serde_json::Map<String, Value> = sides
                .into_iter()
                .filter_map(|(side, seconds)| Some((side.to_string(), json!(seconds?))))
                .collect();
            let made: Vec<f64> = seen.reached_lengths().collect();
            if !made.is_empty() {
                said.insert("made".to_string(), json!(made));
            }
            (!said.is_empty()).then(|| (model.clone(), Value::Object(said)))
        });
        Value::Object(known.collect())
    }

    /// Why a task of the project agent `agent` filling `target`'s part
    /// `slot` (else its first sound or clip) can't start, in a sentence:
    /// every model that could make it is known to miss the length its
    /// spec asks ([`limits::reach`]), so the run would be refused at
    /// landing. When every one makes less, the ceiling's finding
    /// ([`over_limit`]); when some make less and some more,
    /// [`between_models`]; when every one makes more, [`under_least`];
    /// each followed by what each model makes. `None` with no such part, when a
    /// model may well make it, or when `agent` makes it in segments and
    /// joins them.
    pub(crate) fn length_refusal(
        &self,
        target: &str,
        (slot, agent): (Option<&str>, &str),
    ) -> Option<LengthRefusal> {
        let key = ItemKey::parse(target).ok()?;
        let limits = Some(self.user_settings().limits).filter(|seen| !seen.is_empty())?;
        let (catalog, _) = self.kinds().ok()?;
        let def = catalog.get(key.kind.as_str())?;
        let part = timed_slot(def, slot).filter(|part| !self.joins_for(agent, &part.name))?;
        // The models that make it are those that make its type for its
        // purpose ([`crate::pass_over`]).
        let timed = timed_need((def, part));
        let snapshot = self.snapshot().ok()?;
        let cast = Catalog {
            models: &snapshot.0,
            providers: &snapshot.1,
            order: &snapshot.2,
        };
        let makers = makers_for(&cast, &self.unfit_marks(), &timed.mime, timed.purpose);
        let models = makers.iter().map(|maker| bare_id(&maker.model).to_string());
        self.missed_length((&key, &catalog, part), &limits, models.collect())
    }

    /// Why the media editor's repair of `repair`'s part, on the models of
    /// `graph` (the editor as it would run), can't start: its last
    /// shortfall was the part's length, and every one of those models is
    /// known to miss the length its spec asks, so changing the file again
    /// would be refused at landing as the last change was. `None` when the
    /// shortfall was something else, or a model may well reach it.
    pub(crate) fn edit_length_refusal(
        &self,
        repair: &crate::mend::Repair,
        graph: &Value,
    ) -> Option<LengthRefusal> {
        let diffs = repair.last_diffs();
        let held = |param: &String| param == "seconds";
        if !diffs.iter().any(|diff| diff.params.iter().any(held)) {
            return None;
        }
        let limits = Some(self.user_settings().limits).filter(|seen| !seen.is_empty())?;
        let (catalog, _) = self.kinds().ok()?;
        let def = catalog.get(repair.item.kind.as_str())?;
        let part = timed_slot(def, Some(&repair.slot))?;
        let models = crate::capabilities::named_models(graph);
        self.missed_length((&repair.item, &catalog, part), &limits, models)
    }

    /// Why a run on `key`'s part `part` (of a kind in `catalog`) can't
    /// start when it would run on `models`: every one is known to miss the
    /// length the part's spec asks for the item ([`limits::reach`]). `None`
    /// when its spec asks no length, or a model may well make it.
    fn missed_length(
        &self,
        (key, catalog, part): (&ItemKey, &KindCatalog, &PartSlot),
        limits: &limits::Limits,
        models: Vec<String>,
    ) -> Option<LengthRefusal> {
        let def = catalog.get(key.kind.as_str())?;
        let record = self
            .item(key)
            .ok()
            .flatten()
            .unwrap_or_else(|| ItemRecord::new(key.kind.clone(), key.id.clone()));
        let (contract, asked) = asked_length(catalog, &record, &part.name)?;
        // Each model that could make it, as its records stand to the ask:
        // refused only when every one is known to miss it.
        let mut each: Vec<(String, Reach)> = Vec::new();
        for model in models {
            let reach = limits::reach(limits, &model, asked);
            if reach.reaches() {
                return None;
            }
            each.push((model, reach));
        }
        // The most any that makes less makes, and the least any that makes
        // more does: segments of the first join to the length, the second
        // reaches nothing shorter.
        let side = |long: bool| {
            let seconds = each
                .iter()
                .filter_map(move |(_, reach)| match (reach, long) {
                    (Reach::Short(seconds), false) | (Reach::Long(seconds), true) => Some(*seconds),
                    _ => None,
                });
            seconds.reduce(if long { f64::min } else { f64::max })
        };
        let error = match (side(false), side(true)) {
            (Some(limit), None) => over_limit(contract, asked, limit),
            (Some(limit), Some(least)) => between_models(contract, asked, (limit, least)),
            (None, Some(least)) => under_least(contract, asked, least),
            (None, None) => return None,
        };
        let named = format!("{key}'s {}", part.name);
        let reached: Vec<String> = each
            .iter()
            .map(|(model, reach)| said_reach(model, *reach))
            .collect();
        let item = key.to_string();
        let errors = [error];
        Some(LengthRefusal {
            said: format!(
                "Not started, so nothing was spent: {}. {}.",
                said(&named, &errors),
                reached.join("; ")
            ),
            held: feeds::held_params(errors.iter().map(|error| error.params.as_slice())),
            set_by: feeds::told(def, (&item, &part.name), &errors, Reader::Asker),
        })
    }
}

#[cfg(test)]
mod tests;
