//! The pieces a dispatch is made from that must exist first, read from
//! the project's own model: what its agents consume and produce, and what
//! the item it fills links to.
//!
//! Tasks for several items run side by side, so a character or a place
//! that recurs stays the same only through a reference picture every
//! frame is drawn from. That used to be a sentence to the Project Agent,
//! and nothing stopped four frames being drawn while the character's
//! reference was still empty. Now code knows, with no "reference" mark on
//! any kind: the storyboard artist consumes `character`, the frame links
//! to `character/nia`, her `reference` piece is empty, and an agent of the
//! project produces `character.reference`. That piece is a prerequisite
//! ([`missing`]).
//!
//! For each kind the dispatched agent consumes, the candidates are one hop
//! from the item it fills: that item itself (another piece of it, as a
//! sprite is animated from its own reference), the items it links to (a
//! frame's character), and the items of that kind that link to it (a
//! beat's frames). A candidate's piece is a prerequisite when it is empty
//! and another agent of the project makes it. A piece nobody makes is the
//! user's to supply, and blocks nothing.
//!
//! Two agents may consume each other's kinds (the storyboard artist reads
//! the beat a frame belongs to; the clip maker films the beat's frames).
//! The item graph says which way the work flows: the item that links (the
//! frame) is a part of the item it links to (the beat), so the frame's
//! picture comes before the beat's clip, never the clip before the frame.
//!
//! A dispatch missing a prerequisite is refused before anything is asked
//! or spent ([`refusal`]), naming each piece and the agent that makes it,
//! unless an earlier step of the same plan makes it ([`crate::chains`]).
//! From the chat, the Project Agent then dispatches the makers with the
//! refused dispatch in their `then`; a panel's button puts the makers in
//! front itself ([`Service::press_plan`]). There is no way round it: a
//! picture wanted without its reference is asked for with the link
//! cleared, or the piece filled by hand.

use polywright_backend::tools::DispatchArgs;
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::{KindCatalog, KindId};
use polywright_core::specialist::ProjectSpecialist;

use crate::service::Service;

/// A piece a dispatch is made from that is empty, and who makes it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Missing {
    /// The item.
    pub(crate) item: ItemKey,
    /// Its empty piece.
    pub(crate) slot: String,
    /// The agent of the project that makes it.
    pub(crate) maker: String,
}

impl Missing {
    /// It in words: "character/nia's reference".
    fn words(&self) -> String {
        format!("{}'s {}", self.item, self.slot)
    }
}

/// A piece an earlier step of the same plan makes: the item it fills, and
/// the one piece when it names one.
pub(crate) type Made = (ItemKey, Option<String>);

/// How a candidate item stands to the item a dispatch fills.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Near {
    /// It is that item, or an item it links to.
    At,
    /// It links to that item: a part of it.
    Part,
}

/// The project as [`missing`] reads it.
pub(crate) struct Model<'a> {
    /// Its kinds.
    pub(crate) catalog: &'a KindCatalog,
    /// Its agents.
    pub(crate) agents: &'a [ProjectSpecialist],
    /// The item with a key, when it has a record.
    pub(crate) item: &'a dyn Fn(&ItemKey) -> Option<ItemRecord>,
    /// The items of a kind.
    pub(crate) items: &'a dyn Fn(&KindId) -> Vec<ItemRecord>,
}

/// Whether `agent` makes `kind`'s piece `slot`.
fn makes(agent: &ProjectSpecialist, kind: &KindId, slot: &str, catalog: &KindCatalog) -> bool {
    let mut named = agent.produces.iter().filter(|named| named.kind == *kind);
    named.any(|named| {
        let slots = named.slots(catalog);
        slots.iter().any(|part| part.name == slot)
    })
}

/// Whether `agent` works from `kind`'s piece `slot`, or from any piece of
/// it when either names none.
fn reads(agent: &ProjectSpecialist, kind: &KindId, slot: Option<&str>) -> bool {
    let mut named = agent.consumes.iter().filter(|named| named.kind == *kind);
    named.any(|named| named.slot.is_none() || slot.is_none() || named.slot.as_deref() == slot)
}

/// The empty pieces `agent`'s task filling `target` (its `slot`, when it
/// names one) is made from that another agent of the project makes, less
/// those `made` by earlier steps of the same plan; each once, in the order
/// the agent's consumed kinds and the item's links give.
pub(crate) fn missing(
    model: &Model<'_>,
    agent: &ProjectSpecialist,
    (target, slot): (&ItemRecord, Option<&str>),
    made: &[Made],
) -> Vec<Missing> {
    let key = target.key();
    let mut found: Vec<Missing> = Vec::new();
    for consumed in &agent.consumes {
        let mut candidates: Vec<(ItemRecord, Near)> = Vec::new();
        if consumed.kind == target.kind {
            candidates.push((target.clone(), Near::At));
        }
        let linked = target.refs.iter().filter(|link| link.kind == consumed.kind);
        let linked = linked.filter_map(|link| (model.item)(&link.key()));
        candidates.extend(linked.map(|item| (item, Near::At)));
        let parts = (model.items)(&consumed.kind).into_iter();
        let parts = parts.filter(|item| item.refs.iter().any(|link| link.key() == key));
        candidates.extend(parts.map(|item| (item, Near::Part)));
        for (item, near) in candidates {
            for part in consumed.slots(model.catalog) {
                let name = part.name.as_str();
                let item_key = item.key();
                let filled = item.parts.iter().any(|held| held.slot == name);
                let planned = made.iter().any(|(made, piece)| {
                    *made == item_key && piece.as_deref().is_none_or(|piece| piece == name)
                });
                let known = found
                    .iter()
                    .any(|known| known.item == item_key && known.slot == name);
                if filled || planned || known {
                    continue;
                }
                // An agent is no prerequisite of itself.
                let others = model.agents.iter().filter(|other| other.id != agent.id);
                let maker = others
                    .filter(|other| makes(other, &item.kind, name, model.catalog))
                    // One that works from what this dispatch makes comes
                    // after it, unless the item is a part of the target.
                    .find(|other| near == Near::Part || !reads(other, &target.kind, slot));
                if let Some(maker) = maker {
                    found.push(Missing {
                        item: item_key,
                        slot: name.to_owned(),
                        maker: maker.id.clone(),
                    });
                }
            }
        }
    }
    found
}

/// `words` as a list in a sentence: "a", "a and b", "a, b and c".
fn listed(words: &[String]) -> String {
    match words {
        [] => String::new(),
        [one] => one.clone(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

/// What `missing` are, in a clause: "character/nia's reference, which is
/// empty".
pub(crate) fn pieces(missing: &[Missing]) -> String {
    let words: Vec<String> = missing.iter().map(Missing::words).collect();
    let is = match words.len() {
        1 => "is",
        _ => "are",
    };
    format!("{}, which {is} empty", listed(&words))
}

/// What a dispatch filling `target` (its `slot`, when it names one) is
/// refused with when `missing` must exist first: each piece, the agent
/// that makes it, and the one call that carries the work through.
pub(crate) fn refusal(target: &ItemKey, slot: Option<&str>, missing: &[Missing]) -> String {
    let what = match slot {
        Some(slot) => format!("{target}'s {slot}"),
        None => target.to_string(),
    };
    let makers: Vec<String> = missing
        .iter()
        .map(|piece| format!("{} makes {}", piece.maker, piece.words()))
        .collect();
    format!(
        "{what} is made from {}, so nothing was started. {}. Dispatch what makes each first, \
         with that item as its target and that piece as its slot, and put this dispatch in \
         `then` of the same call: it starts by itself once they have landed.",
        pieces(missing),
        makers.join("; ")
    )
}

impl Service {
    /// The pieces the dispatch `args` is made from that must exist first
    /// ([`missing`]), less those `made` by earlier steps of its plan: none
    /// for a built-in agent, for a dispatch that fills no saved item, and
    /// when the project's kinds can't be read.
    pub(crate) fn missing_for(&self, args: &DispatchArgs, made: &[Made]) -> Vec<Missing> {
        let lacking = self.lacking(args, made);
        lacking.map(|(_, _, missing)| missing).unwrap_or_default()
    }

    /// The saved item the dispatch `args` fills, the piece of it when it
    /// names one, and what [`Service::missing_for`] says it lacks.
    fn lacking(
        &self,
        args: &DispatchArgs,
        made: &[Made],
    ) -> Option<(ItemKey, Option<String>, Vec<Missing>)> {
        // The project's own agents, saved whole or hooked up ([`crate::run`]).
        let agents = self.makers();
        let agent = agents.iter().find(|agent| agent.id == args.specialist)?;
        let agent = agent.clone();
        let plan = crate::items::plan(&agent, args).ok()?;
        let record = self.item(plan.target.as_ref()?).ok().flatten()?;
        let (catalog, _) = self.kinds().ok()?;
        let item = |key: &ItemKey| self.item(key).ok().flatten();
        let items = |kind: &KindId| self.store.load_items(kind).unwrap_or_default();
        let model = Model {
            catalog: &catalog,
            agents: &agents,
            item: &item,
            items: &items,
        };
        let missing = missing(&model, &agent, (&record, plan.slot.as_deref()), made);
        Some((record.key(), plan.slot, missing))
    }

    /// Why the dispatch `args` can't start for a piece that must exist
    /// first ([`refusal`]); `None` when it lacks none, `made` by earlier
    /// steps of its plan counted as there.
    pub(crate) fn prerequisite_problem(
        &self,
        args: &DispatchArgs,
        made: &[Made],
    ) -> Option<String> {
        let (target, slot, missing) = self.lacking(args, made)?;
        (!missing.is_empty()).then(|| refusal(&target, slot.as_deref(), &missing))
    }
}

/// What a dispatch of `args` makes for the steps after it: the item it
/// fills, and the one piece when it names one.
pub(crate) fn made_by(args: &DispatchArgs) -> Option<Made> {
    let target = args.target.as_deref().map(ItemKey::parse)?.ok()?;
    Some((target, args.slot.clone()))
}

#[cfg(test)]
mod tests;
