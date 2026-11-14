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
//!   it: the one the stage making that family runs on now, as the agent's
//!   graph names it once routed ([`Service::made_on`]), the way a
//!   provider's refusal is laid to one ([`crate::media_refusal`]). A
//!   success writes only to correct a record it shows wrong.
//! - **Holding to** ([`Service::ceilings`]): the models set up that could
//!   make each media type for each purpose have a ceiling once every one
//!   was seen to fall short. The design check refuses a kind's spec over
//!   it (the proposal's, the model designer's through its desk), the gap
//!   review says which unmade part is over it
//!   ([`Service::over_limit_parts_of`]), and a dispatch of such a part is
//!   refused before it starts ([`Service::length_refusal`]): the Project
//!   Agent's and a panel button's. Each says the one finding
//!   ([`over_limit`]), whose fix is segments and a join: a part an agent
//!   makes in segments and joins ([`crate::segments`]) is never refused
//!   for its length.
//! - **Between models**: a length every model that could make a part is
//!   known to miss, some making less and some more ([`limits::reach`]),
//!   is no ceiling, so only a dispatch refuses it, with what each model
//!   makes ([`between_models`], or [`under_least`] when every one makes
//!   more). The design check and the gap review hold
//!   to the ceiling alone.

use chrono::Utc;
use panel_spec::contract::ContractError;
use panel_spec::contract::media::{AudioSpec, VideoSpec};
use polywright_context::measure;
use polywright_core::capability::limits::{
    self, Ceiling, Reach, between_models, ceiling_of, exceeds, makers_for, over_limit, under_least,
};
use polywright_core::capability::overlaps;
use polywright_core::capability::resolve::{Catalog, bare_id};
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::contracts::feeds::{self, Reader};
use polywright_core::kind::{Contract, KindCatalog, KindDef, PartSlot};
use polywright_core::specialist::stage_models;
use polywright_core::task::TaskRecord;
use serde_json::{Value, json};

use crate::data_parts::said;
use crate::designing::Ready;
use crate::pass_over::{said_reach, started_on, timed_need};
use crate::repair;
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
/// that is no sound or clip, or whose spec says no length.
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
        Contract::Video => VideoSpec::of(&spec.spec).and_then(|video| video.seconds),
        _ => None,
    }?;
    Some((spec.contract.contract, seconds))
}

/// The length `bytes` (a file of the type `mime`) runs, in seconds, when
/// it is a sound or clip.
fn made_length(bytes: &[u8], mime: &str) -> Option<f64> {
    measure::facts(bytes, mime).ok()?.seconds()
}

/// The problem with the part `part` of `record`, of the kind `def`, when
/// its spec asks for a longer sound or clip than `ceilings` say any model
/// that could make it was seen to make ([`over_limit`]); `None` when it
/// asks within, asks no length, or nothing is known to be short.
pub(crate) fn over_limit_part(
    ceilings: &[Ceiling],
    catalog: &KindCatalog,
    record: &ItemRecord,
    (def, part): (&KindDef, &PartSlot),
) -> Option<ContractError> {
    let (contract, seconds) = asked_length(catalog, record, &part.name)?;
    let limit = ceiling_of(ceilings, def, part)?;
    exceeds(seconds, limit).then(|| over_limit(contract, seconds, limit))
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
    /// known: a documented limit or a correction counted as a shortfall
    /// is ([`limits::Observed::limit`]), the least from what it made when asked
    /// for less ([`limits::Observed::least`]).
    pub(crate) fn known_limits(&self) -> Value {
        let limits = self.user_settings().limits;
        let known = limits.iter().filter_map(|(model, seen)| {
            let sides = [("seconds", seen.limit()), ("least", seen.least())];
            let said: serde_json::Map<String, Value> = sides
                .into_iter()
                .filter_map(|(side, seconds)| Some((side.to_string(), json!(seconds?))))
                .collect();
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
        let (catalog, registry) = self.kinds().ok()?;
        let def = catalog.get(key.kind.as_str())?;
        let part = timed_slot(def, slot).filter(|part| !self.joins_for(agent, &part.name))?;
        let record = self
            .item(&key)
            .ok()
            .flatten()
            .unwrap_or_else(|| ItemRecord::new(key.kind.clone(), key.id.clone()));
        let (contract, asked) = asked_length(&catalog, &record, &part.name)?;
        // The models that make it are those the agent's stage makes it on,
        // as a task passes models over ([`crate::pass_over`]): from the graph
        // a dispatch of the agent would run, which routes a saved media
        // stage that routes nothing, else from the saved one.
        let needs = self.project_specialist(agent).map(|specialist| {
            let graph = match self.ready(&specialist) {
                Ok(Ready::Run(definition)) => definition.graph,
                _ => specialist.graph.clone(),
            };
            repair::stage_needs_for(&specialist, &graph, &catalog, &registry)
        });
        let timed = timed_need(&needs.unwrap_or_default(), (def, part));
        let snapshot = self.snapshot().ok()?;
        let cast = Catalog {
            models: &snapshot.0,
            providers: &snapshot.1,
            order: &snapshot.2,
        };
        let makers = makers_for(&cast, &self.unfit_marks(), &timed.mime, timed.purpose);
        // Each model that could make it, as its records stand to the ask:
        // refused only when every one is known to miss it.
        let mut each: Vec<(String, Reach)> = Vec::new();
        for maker in &makers {
            let model = bare_id(&maker.model).to_string();
            let reach = limits::reach(&limits, &model, asked);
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

    /// Each sound or clip of the items of `kind` not made yet whose spec
    /// asks for more than `ceilings` say can be made, a line each
    /// ([`over_limit_part`]), as the gap review says a part that breaks
    /// its contract.
    pub(crate) fn over_limit_parts_of(
        &self,
        ceilings: &[Ceiling],
        catalog: &KindCatalog,
        kind: &KindDef,
    ) -> Vec<String> {
        if ceilings.is_empty() {
            return Vec::new();
        }
        let items = self.model().backend().load_items(&kind.id);
        let items = items.unwrap_or_default().into_iter();
        let live = items.filter(|item| item.tombstone.is_none());
        let mut lines = Vec::new();
        for item in live {
            let unmade = kind
                .parts
                .iter()
                .filter(|part| !item.parts.iter().any(|held| held.slot == part.name))
                .filter(|part| !self.joined_by_any(&kind.id, &part.name));
            for part in unmade {
                if let Some(error) = over_limit_part(ceilings, catalog, &item, (kind, part)) {
                    let named = format!("{}'s {}", item.key(), part.name);
                    lines.push(said(&named, &[error]));
                }
            }
        }
        lines
    }

    /// Keep what landing learned of `task`'s model from `bytes` (a file of
    /// the type `mime`), refused for the part `slot` of `record`, when it
    /// is a sound or clip shorter or longer than the spec asked and the
    /// model that made it is known ([`Self::made_on`]): it goes in the
    /// user's settings ([`limits::note_take`]). Only a file `own` to the
    /// model (fetched from its run) teaches anything: a part joined from
    /// segments, or an edit's, is not one take of it. Anything else is no
    /// news.
    pub(crate) fn note_take(
        &self,
        task: &TaskRecord,
        (catalog, record, slot): (&KindCatalog, &ItemRecord, &str),
        (bytes, mime): (&[u8], &str),
        own: bool,
    ) {
        let asked = asked_length(catalog, record, slot).filter(|_| own);
        let Some((_, asked)) = asked else {
            return;
        };
        let Some(made) = made_length(bytes, mime) else {
            return;
        };
        let Some(model) = self.made_on(task, mime) else {
            return;
        };
        self.note_limits(|limits| limits::note_take(limits, &model, (asked, made), Utc::now()));
    }

    /// A sound or clip of the type `mime` that `task`'s model made, `own`
    /// to it as [`Self::note_take`] says, landed on the part `slot` of
    /// `record`, so within its spec's length by the check it passed: drop
    /// what the model's record says wrong of that length
    /// ([`limits::note_landed`]). Nothing is measured, and the model is
    /// looked up only when some record is kept.
    pub(crate) fn note_landed(
        &self,
        task: &TaskRecord,
        (catalog, record, slot): (&KindCatalog, &ItemRecord, &str),
        mime: &str,
        own: bool,
    ) {
        let asked = asked_length(catalog, record, slot).filter(|_| own);
        let Some((_, asked)) = asked else {
            return;
        };
        if self.user_settings().limits.is_empty() {
            return;
        }
        let Some(model) = self.made_on(task, mime) else {
            return;
        };
        self.note_limits(|limits| limits::note_landed(limits, &model, asked));
    }

    /// Apply `note` to the user's limits, and save them when it says they
    /// changed; settings that can't be saved are warned about.
    fn note_limits(&self, note: impl FnOnce(&mut limits::Limits) -> bool) {
        let mut settings = self.user_settings();
        if note(&mut settings.limits)
            && let Err(error) = self.settings.save(&settings)
        {
            self.warn(format!("Could not save your settings: {error}"));
        }
    }

    /// The bare name of the model `task`'s project agent makes files of
    /// the type `mime` on: the one its stage that writes that family runs
    /// on now, as its graph names it once routed (the graph a dispatch
    /// runs, where a saved agent's media stage is routed and so says what
    /// it writes). `None` for a task that is no project agent's, whose
    /// agent has no such stage, or whose agent waits for a model.
    pub(crate) fn made_on(&self, task: &TaskRecord, mime: &str) -> Option<String> {
        let specialist = self.project_specialist(&task.specialist)?;
        let (kinds, registry) = self.kinds().ok()?;
        let Ok(Ready::Run(definition)) = self.ready(&specialist) else {
            return None;
        };
        let stage = repair::stage_needs_for(&specialist, &definition.graph, &kinds, &registry)
            .into_iter()
            .find(|stage| stage.writes.iter().any(|family| overlaps(family, mime)))?;
        // A run started without models recorded too short for its part
        // was on the one it started on, not the first its agent lists.
        let listed = stage_models(&definition.graph)
            .into_iter()
            .filter(|named| named.stage == stage.stage)
            .flat_map(|named| named.models)
            .next();
        started_on(task, &stage.stage).or_else(|| listed.map(|model| bare_id(&model).to_string()))
    }
}

#[cfg(test)]
mod tests;
