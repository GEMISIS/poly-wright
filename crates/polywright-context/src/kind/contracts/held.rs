//! What an item's parts are held to, and which changes of the item move
//! it (issue #331).
//!
//! A part's file is held to its spec ([`super::part_spec`]): the
//! contract's defaults, under the kind's values, under the item's own
//! fields ([`super::spec_values`], the same layering). A part whose
//! contract reads it through a link ([`Contract::links`]: a map's tiles
//! are its tile set's) is held to what that link points at too. A run's
//! change that moves either, on an item the run did not make, is refused
//! by the store; the values are the asker's to change ([`moved`],
//! [`refusal`]).
//!
//! Only a value the part already had counts. One nothing gave yet, or only
//! an empty one ([`empty`]), is a gap: filling it moves no bar anyone set,
//! as spec-first planning fills it. Numbers compare by value at every
//! depth ([`same`]): `[64, 64]` saved again as `[64.0, 64.0]` moves
//! nothing.
//!
//! ```mermaid
//! flowchart LR
//!   change["a run's change to an item it did not make"] --> spec["each part's spec values and links, before and after"]
//!   spec -->|a value it had, now different or gone| refused["refused: the asker's to change"]
//!   spec -->|the same, or filling a gap| kept["applied"]
//! ```

use panel_spec::contract::Contract;
use panel_spec::error::{ErrorCode, PanelError};
use serde_json::{Map, Value};

use super::feeds::in_words;
use super::{item_params, spec_field, spec_values};
use crate::item::{ItemKey, ItemRecord};
use crate::kind::KindDef;

/// Whether `value` gives nothing: null, or an empty list, text or object.
/// It is what counts as a gap in a part's spec, one a run may fill on an
/// item it did not make and a dispatch must have filled before the part
/// is made.
pub fn empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Array(list) => list.is_empty(),
        Value::String(text) => text.is_empty(),
        Value::Object(map) => map.is_empty(),
        _ => false,
    }
}

/// Whether `a` and `b` are the same value, numbers by their value at every
/// depth (`60` and `60.0` are one, and so are `[64, 64]` and
/// `[64.0, 64.0]`).
pub fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(name, value)| y.get(name).is_some_and(|other| same(value, other)))
        }
        _ => a == b,
    }
}

/// How an item sets what a part is held to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Via {
    /// Its field of this name ([`spec_field`]).
    Field(String),
    /// Its link of this name, which the spec reads through
    /// ([`Contract::links`]).
    Link(String),
}

/// A value a part of an item was held to that a change of the item moves
/// ([`moved`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Moved {
    /// How the item sets it.
    pub via: Via,
    /// The part whose spec it is.
    pub slot: String,
    /// The spec's parameter.
    pub param: String,
    /// What the part was held to; for a link, the item it pointed to.
    pub from: Value,
    /// What the change leaves it at; `None` when nothing gives it any more.
    pub to: Option<Value>,
    /// Whether the change took the field or link off the item, so that
    /// `to`, when any, is the kind's (or the contract's default).
    pub taken_off: bool,
    /// Whether the kind's spec gives the value, which stands when the item
    /// gives none.
    pub kinds: bool,
}

/// What each part of `def` that `before`, an item of it, was held to and
/// `after` moves off: each spec value an item sets ([`item_params`]),
/// layered as the part's spec is ([`spec_values`]), and each link a spec
/// reads through ([`Contract::links`]), decided from the kind's own parts.
/// A value or link that was missing or [`empty`] before is a gap, and
/// filling it moves nothing; one equal by [`same`] is not moved.
pub fn moved(def: &KindDef, before: &ItemRecord, after: &ItemRecord) -> Vec<Moved> {
    let mut found = Vec::new();
    for part in &def.parts {
        let Some(contract) = part.contract.map(|c| c.contract) else {
            continue;
        };
        found.extend(fields_moved(def, part, before, after));
        found.extend(links_moved(part, contract, before, after));
    }
    found
}

/// [`moved`] for the values `part` of `def` takes from the item's fields.
fn fields_moved(
    def: &KindDef,
    part: &crate::kind::PartSlot,
    before: &ItemRecord,
    after: &ItemRecord,
) -> Vec<Moved> {
    // The part names a contract ([`moved`]), so both are there.
    let was = spec_values(def, part, &before.fields).unwrap_or_default();
    let now = spec_values(def, part, &after.fields).unwrap_or_default();
    let mut found = Vec::new();
    for param in item_params(part) {
        let Some(from) = was.get(&param).filter(|value| !empty(value)) else {
            continue;
        };
        let to = now.get(&param);
        if to.is_some_and(|to| same(from, to)) {
            continue;
        }
        let field = spec_field(def, &part.name, &param);
        let own = |fields: &Map<String, Value>| fields.get(&field).is_some_and(|v| !v.is_null());
        let taken_off = own(&before.fields) && !own(&after.fields);
        found.push(Moved {
            via: Via::Field(field),
            slot: part.name.clone(),
            kinds: part.spec.contains_key(&param),
            param,
            from: from.clone(),
            to: to.cloned(),
            taken_off,
        });
    }
    found
}

/// [`moved`] for the links `part`, held to `contract`, is read through:
/// the link its spec names, re-pointed or taken off.
fn links_moved(
    part: &crate::kind::PartSlot,
    contract: Contract,
    before: &ItemRecord,
    after: &ItemRecord,
) -> Vec<Moved> {
    let linked = |record: &ItemRecord, name: &str| -> Vec<ItemKey> {
        let mut keys: Vec<ItemKey> = record
            .refs
            .iter()
            .filter(|link| link.name == name)
            .map(crate::item::ItemRef::key)
            .collect();
        keys.sort();
        keys.dedup();
        keys
    };
    let as_value = |keys: &[ItemKey]| {
        let names: Vec<String> = keys.iter().map(ToString::to_string).collect();
        Value::String(in_words(&names))
    };
    let mut found = Vec::new();
    for param in contract.links() {
        let Some(name) = part.spec.get(*param).and_then(Value::as_str) else {
            continue;
        };
        let (was, now) = (linked(before, name), linked(after, name));
        if was.is_empty() || was == now {
            continue;
        }
        found.push(Moved {
            via: Via::Link(name.to_owned()),
            slot: part.name.clone(),
            param: (*param).to_owned(),
            from: as_value(&was),
            to: (!now.is_empty()).then(|| as_value(&now)),
            taken_off: now.is_empty(),
            kinds: false,
        });
    }
    found
}

/// The refusal of a run's change to `item` that moves what its parts are
/// held to, `moved` (never empty): which field or link sets what for which
/// part, that it is the asker's to change, and the two ways out, making
/// the part to what the item has or saying it can't be.
pub fn refusal(item: &ItemKey, moved: &[Moved]) -> PanelError {
    let said: Vec<String> = moved.iter().map(|one| sets(item, one)).collect();
    let fixes: Vec<String> = moved.iter().map(fix).collect();
    let fixes = in_words(&fixes);
    let mut first = fixes.chars();
    let fixes: String = first
        .next()
        .map(|c| c.to_uppercase().chain(first).collect())
        .unwrap_or_default();
    let message = format!(
        "{}: that is the asker's to change, not this run's. {fixes}, as the item has it, or \
         say in your result that it can't be made so and what can.",
        said.join("; ")
    );
    let expected: Vec<String> = moved.iter().map(kept).collect();
    let actual: Vec<String> = moved.iter().map(done).collect();
    PanelError::new(ErrorCode::OutOfScope, message)
        .expected(expected.join("; "))
        .actual(actual.join("; "))
}

/// What sets `one` for `item`'s part, and what it was.
fn sets(item: &ItemKey, one: &Moved) -> String {
    let by = match &one.via {
        Via::Field(field) => format!("`{field}`"),
        Via::Link(link) => format!("its link `{link}`"),
    };
    format!(
        "{by} sets what {item}'s {} part is held to (its {}, {})",
        one.slot,
        one.param,
        plain(&one.from)
    )
}

/// How the run makes the part as `one` was held.
fn fix(one: &Moved) -> String {
    let (slot, param, from) = (&one.slot, &one.param, plain(&one.from));
    match (&one.via, one.taken_off) {
        (Via::Field(_), false) => format!("make the {slot} at {param} {from}"),
        (Via::Field(field), true) => format!("keep `{field}` at {from} and make the {slot} at it"),
        (Via::Link(link), _) => {
            format!("keep `{link}` linked to {from} and make the {slot} from it")
        }
    }
}

/// What the item keeps, as the refusal expects it.
fn kept(one: &Moved) -> String {
    let from = plain(&one.from);
    match &one.via {
        Via::Field(field) => format!("`{field}` left at {from}"),
        Via::Link(link) => format!("`{link}` left linked to {from}"),
    }
}

/// What the run's change did to `one`.
fn done(one: &Moved) -> String {
    let to = one.to.as_ref().map(plain);
    let from = plain(&one.from);
    // A value the item stops giving falls back to the kind's, or else to
    // the contract's default.
    let whose = ["the default", "the kind's"][usize::from(one.kinds)];
    match (&one.via, one.taken_off, to) {
        (Via::Field(field), false, to) => {
            format!("`{field}` set to {}", to.unwrap_or_default())
        }
        (Via::Field(field), true, Some(to)) => format!(
            "`{field}` taken off, so {whose} {to} would stand in place of the item's {from}"
        ),
        (Via::Field(field), true, None) => format!("`{field}` taken off"),
        (Via::Link(link), _, Some(to)) => format!("`{link}` linked to {to}"),
        (Via::Link(link), _, None) => format!("`{link}` unlinked"),
    }
}

/// `value` as words: text as it is, anything else as JSON.
fn plain(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests;
