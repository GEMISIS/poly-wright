//! Which items of a kind something takes: a ref's `where`, and a panel
//! list's item filter (`items: [kind, {field: value}]`), matched the same
//! way by [`ItemFilter`].
//!
//! A filter maps field names to a value, or to a list of values. A field
//! matches when its value and the wanted ones share one: `{role: monster}`
//! takes the items whose role is monster, `{role: [monster, boss]}` the
//! ones whose role is either, and on a list field `{tags: [boss,
//! flying]}` the ones whose tags include either. Numbers match by value
//! (`1` is `1.0`), and a wanted `null` matches an item with no value. An
//! item matches when every field the filter names does; a field it
//! leaves out has its kind's default, as its form shows it.
//!
//! ```yaml
//! refs:
//!   - name: reviewers
//!     kind: person
//!     many: true
//!     where: {role: [reviewer, lead]}
//! ```
//!
//! A `where` that names a field its kind doesn't have, or a value the
//! field can't hold, is refused when the kind is saved. One that stops
//! fitting because the kind it links to changed keeps its kind: the
//! catalog lists it ([`KindCatalog::where_problems`]), its picker says so,
//! and it takes what it still can.

use std::collections::BTreeMap;

use panel_spec::schema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{KindCatalog, KindDef, KindId, KindProblem, RefDef};
use crate::item::ItemRecord;

pub use panel_spec::schema::WHERE_PROBLEM_MARK;

/// A schema any value fits: a list field's entries when it says nothing
/// of them.
static ANY: Value = Value::Bool(true);

/// The schema that says which values a field takes: the property's own, or
/// for a list field (`type: array`) its entries' (`items`), whatever they
/// may be when it says nothing of them.
pub(super) fn values_schema(property: &Value) -> &Value {
    match property.get("type").and_then(Value::as_str) {
        Some("array") => property.get("items").unwrap_or(&ANY),
        _ => property,
    }
}

/// Which items of a kind are taken: field name to the value it must have,
/// or to a list of the values it may have. Empty takes every item.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ItemFilter(pub BTreeMap<String, Value>);

/// Where an item fails a filter: the first field it names that the item
/// doesn't match, and what the item has for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Misfit {
    /// The field.
    pub field: String,
    /// The item's value for it; `None` when it has none.
    pub got: Option<Value>,
}

impl From<&Map<String, Value>> for ItemFilter {
    fn from(map: &Map<String, Value>) -> Self {
        Self(map.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
    }
}

/// The values `value` stands for: a list's entries, or the value alone.
fn values(value: &Value) -> &[Value] {
    match value {
        Value::Array(list) => list,
        one => std::slice::from_ref(one),
    }
}

/// Whether `a` and `b` are the same value: numbers by value (`1` is
/// `1.0`), anything else as it is.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        _ => a == b,
    }
}

impl ItemFilter {
    /// Whether it names no field, and so takes every item.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether an item whose value is `got` (`None` or an empty list for
    /// none) is one `want` asks for: the values `want` stands for and the ones `got` holds
    /// share one. A list stands for its entries, so `[monster, boss]` is
    /// "one of", and a list field "holds one of".
    pub fn takes(want: &Value, got: Option<&Value>) -> bool {
        // An empty list is no value, as a missing one is.
        let empty = |got: &&Value| got.as_array().is_some_and(Vec::is_empty);
        let got = got.filter(|got| !empty(got)).unwrap_or(&Value::Null);
        let held = values(got);
        values(want)
            .iter()
            .any(|wanted| held.iter().any(|value| same(wanted, value)))
    }

    /// The first field the item whose values `value_of` gives doesn't
    /// match; `None` when it matches every one.
    pub fn misfit<'v>(&self, value_of: impl Fn(&str) -> Option<&'v Value>) -> Option<Misfit> {
        self.0.iter().find_map(|(field, want)| {
            let got = value_of(field);
            match Self::takes(want, got) {
                true => None,
                false => Some(Misfit {
                    field: field.clone(),
                    got: got.cloned(),
                }),
            }
        })
    }

    /// Whether the item whose values `value_of` gives matches every field.
    pub fn matches<'v>(&self, value_of: impl Fn(&str) -> Option<&'v Value>) -> bool {
        self.misfit(value_of).is_none()
    }

    /// The filter in words, each field called what `word` calls it, and
    /// said of a list when `list` says the field is one: "role is monster
    /// or boss and tags include flying".
    pub fn describe(&self, word: &dyn Fn(&str) -> String, list: &dyn Fn(&str) -> bool) -> String {
        let parts: Vec<String> = self
            .0
            .iter()
            .map(|(field, want)| {
                let verb = if list(field) { "include" } else { "is" };
                format!("{} {verb} {}", word(field), options(want))
            })
            .collect();
        parts.join(" and ")
    }

    /// `Err` saying, after "its ref" or "this link", why it can't pick by
    /// it among items of the kind called `kind`, whose fields are
    /// `properties` (a fields schema's properties): a field they don't
    /// have, an empty list, or a value the field (each of a list field's
    /// entries) can't hold.
    pub fn check(&self, kind: &str, properties: &Map<String, Value>) -> Result<(), String> {
        for (field, want) in &self.0 {
            let Some(property) = properties.get(field) else {
                let names: Vec<&str> = properties.keys().map(String::as_str).collect();
                let has = match names.is_empty() {
                    true => "it has no fields".to_owned(),
                    false => format!("its fields are {}", names.join(", ")),
                };
                return Err(format!(
                    "picks by {field:?}, which {} {kind} doesn't have ({has})",
                    article(kind)
                ));
            };
            if want.as_array().is_some_and(Vec::is_empty) {
                return Err(format!("lists no values of {field:?} to pick by"));
            }
            let each = values_schema(property);
            // A wanted null takes the items with no value.
            let wanted = values(want).iter().filter(|value| !value.is_null());
            for value in wanted {
                if let Some(error) = schema::validate(each, value).first() {
                    let why = match each.get("enum") {
                        Some(choices) => format!("it is {}", options(choices)),
                        None => error.message.clone(),
                    };
                    return Err(format!(
                        "picks by {field} {}, which {} {kind}'s {field} can't be ({why})",
                        text(value),
                        article(kind),
                    ));
                }
            }
        }
        Ok(())
    }
}

impl Misfit {
    /// What the item called `item` has, in words: "Shelly's role is
    /// player", "Shelly's tags are fast, small", or "Shelly has no role".
    pub fn clause(&self, item: &str, word: &str) -> String {
        match &self.got {
            Some(Value::Array(list)) if !list.is_empty() => {
                let words: Vec<String> = list.iter().map(text).collect();
                format!("{item}'s {word} are {}", words.join(", "))
            }
            Some(Value::Array(_)) | None => format!("{item} has no {word}"),
            Some(got) => format!("{item}'s {word} is {}", text(got)),
        }
    }

    /// The note on a held item that doesn't match `filter`: "Shelly's role
    /// is player, not monster or boss", or for a list "Shelly's tags are
    /// fast, small, none of them boss".
    pub fn note(&self, filter: &ItemFilter, item: &str, word: &str) -> String {
        let want = filter.0.get(&self.field).map(options).unwrap_or_default();
        let clause = self.clause(item, word);
        match &self.got {
            Some(Value::Array(list)) if !list.is_empty() => {
                format!("{clause}, none of them {want}")
            }
            Some(Value::Array(_)) | None => format!("{clause}; it takes {want}"),
            Some(_) => format!("{clause}, not {want}"),
        }
    }
}

/// A value, or the values of a list, in words: "monster", "monster or
/// boss", "a, b or c".
fn options(want: &Value) -> String {
    let words: Vec<String> = values(want).iter().map(text).collect();
    match words.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
        _ => words.join(""),
    }
}

/// A value as a person reads it: a string as it is, null as "not set",
/// else its JSON.
pub(super) fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "not set".to_owned(),
        other => other.to_string(),
    }
}

/// "a" or "an" before `word`, by its first letter.
fn article(word: &str) -> &'static str {
    match word.chars().next().map(|c| c.to_ascii_lowercase()) {
        Some('a' | 'e' | 'i' | 'o' | 'u') => "an",
        _ => "a",
    }
}

impl KindCatalog {
    /// What `fields`, an item of `kind`'s, hold for `field`: its own value,
    /// else its kind's default (or the default of the kind it extends).
    pub fn field_value<'a>(
        &'a self,
        kind: &str,
        fields: &'a Map<String, Value>,
        field: &str,
    ) -> Option<&'a Value> {
        if let Some(own) = fields.get(field).filter(|value| !value.is_null()) {
            return Some(own);
        }
        self.property(kind, field)?.get("default")
    }

    /// The schema of `kind`'s field `field`, its own or the kind it
    /// extends'.
    fn property(&self, kind: &str, field: &str) -> Option<&Value> {
        let def = self.get(kind)?;
        let base = def.extends.as_ref().and_then(|id| self.get(id.as_str()));
        [Some(def), base]
            .into_iter()
            .flatten()
            .filter_map(|k| k.fields.as_ref())
            .find_map(|schema| schema.get("properties")?.get(field))
    }

    /// Whether `kind`'s field `field` holds a list.
    fn is_list(&self, kind: &str, field: &str) -> bool {
        self.property(kind, field)
            .and_then(|property| property.get("type"))
            .is_some_and(|kind| kind == "array")
    }

    /// `filter` in words, its fields called as items of `kind` call them:
    /// "role is reviewer or lead".
    pub fn describe_filter(&self, kind: &str, filter: &ItemFilter) -> String {
        let word = |field: &str| self.field_label(kind, field).to_lowercase();
        let list = |field: &str| self.is_list(kind, field);
        filter.describe(&word, &list)
    }

    /// Where an item of `kind` called `name`, whose fields are `fields`,
    /// fails `filter`, as the note a picker shows on it ("Shelly's role is
    /// player, not monster or boss"); `None` when it matches.
    pub fn misfit_note(
        &self,
        kind: &str,
        filter: &ItemFilter,
        name: &str,
        fields: &Map<String, Value>,
    ) -> Option<String> {
        let misfit = filter.misfit(|field| self.field_value(kind, fields, field))?;
        let word = self.field_label(kind, &misfit.field).to_lowercase();
        Some(misfit.note(filter, name, &word))
    }

    /// Why `owner`'s link `link` doesn't take `target`, as a sentence:
    /// "Monsters takes a character whose role is monster or boss; Shelly's
    /// role is player". `None` when it takes it: the link says nothing of
    /// which items it takes, or `target` matches.
    pub fn misfit(&self, owner: &str, link: &str, target: &ItemRecord) -> Option<String> {
        let def = self.reference(owner, link)?;
        let kind = target.kind.as_str();
        let misfit = def
            .filter
            .misfit(|field| self.field_value(kind, &target.fields, field))?;
        let declared = def.kind.as_ref().map_or(kind, KindId::as_str);
        // A ref's kind is one the catalog has: it checked it on load.
        let called = self
            .get(declared)
            .map(|k| k.name.to_lowercase())
            .unwrap_or_default();
        let name = crate::registry::name_of(target).unwrap_or_else(|| target.id.0.clone());
        let word = self.field_label(kind, &misfit.field).to_lowercase();
        Some(format!(
            "{} takes {} {called} whose {}; {}",
            schema::humanize(link),
            article(&called),
            self.describe_filter(kind, &def.filter),
            misfit.clause(&name, &word),
        ))
    }

    /// Every way `items`' links hold an item their ref doesn't take (its
    /// fields changed since it was linked), as sentences naming the item,
    /// the link and why: the links are kept, and reported.
    pub fn link_misfits(&self, items: &[ItemRecord]) -> Vec<String> {
        let live: BTreeMap<String, &ItemRecord> = items
            .iter()
            .filter(|item| item.tombstone.is_none())
            .map(|item| (item.key().to_string(), item))
            .collect();
        let mut out = Vec::new();
        for item in live.values() {
            for link in &item.refs {
                let Some(target) = live.get(&link.key().to_string()) else {
                    continue;
                };
                if let Some(why) = self.misfit(item.kind.as_str(), &link.name, target) {
                    out.push(format!(
                        "{}'s {} holds {}, which it doesn't take: {why}",
                        item.key(),
                        link.name,
                        target.key()
                    ));
                }
            }
        }
        out
    }

    /// Check every ref's `where` against the kind it links to, now that
    /// every kind is resolved: each that doesn't fit is remembered as
    /// stale, and said as a problem that keeps its kind.
    pub(super) fn check_wheres(&mut self) -> Vec<KindProblem> {
        let mut stale = Vec::new();
        for def in self.kinds.values() {
            for link in def.refs.iter().filter(|link| !link.filter.is_empty()) {
                let target = link.kind.as_ref().and_then(|id| self.kinds.get(id));
                let base = target
                    .and_then(|target| target.extends.as_ref())
                    .and_then(|id| self.kinds.get(id));
                if let Err(why) = check_where(link, target.map(|target| (target, base))) {
                    stale.push((def.id.clone(), link.name.clone(), why));
                }
            }
        }
        stale
            .into_iter()
            .map(|(kind, link, why)| {
                let message = format!("its ref {link:?} {why}");
                self.stale.insert((kind.clone(), link), why);
                KindProblem {
                    kind: kind.to_string(),
                    message,
                    kept: true,
                }
            })
            .collect()
    }

    /// What is wrong with `kind`'s ref `link`'s `where`, when it no longer
    /// fits the kind it links to: "picks by role boss, which a character's
    /// role can't be (it is player, monster or npc)".
    pub fn stale_where(&self, kind: &str, link: &str) -> Option<&str> {
        self.stale
            .iter()
            .find(|((id, name), _)| id.as_str() == kind && name == link)
            .map(|(_, why)| why.as_str())
    }

    /// Every ref whose `where` no longer fits the kind it links to, a
    /// sentence each naming its kind and ref.
    pub fn where_problems(&self) -> Vec<String> {
        self.stale
            .iter()
            .map(|((kind, link), why)| format!("{kind}'s {link}: this link {why}"))
            .collect()
    }

    /// `kind`'s view schema ([`KindDef::view_schema`]), each link whose
    /// `where` no longer fits marked [`WHERE_PROBLEM_MARK`] with what is
    /// wrong, so its picker says so.
    pub fn view_schema(&self, kind: &str) -> Option<Value> {
        let mut schema = self.get(kind)?.view_schema()?;
        for ((id, link), why) in &self.stale {
            if id.as_str() == kind
                && let Some(property) = schema
                    .get_mut("properties")
                    .and_then(|properties| properties.get_mut(link))
            {
                property[WHERE_PROBLEM_MARK] = Value::String(format!("This link {why}"));
            }
        }
        Some(schema)
    }
}

/// `Err` saying, after "its ref" or "this link", why `link` can't take
/// items of `target` (and the kind it extends, `base`) by its `where`.
pub(super) fn check_where(
    link: &RefDef,
    target: Option<(&KindDef, Option<&KindDef>)>,
) -> Result<(), String> {
    let Some((target, base)) = target else {
        return Err("says which items it takes, but names no kind they are".to_owned());
    };
    let mut properties = Map::new();
    for def in [base, Some(target)].into_iter().flatten() {
        let own = def
            .fields
            .as_ref()
            .and_then(|fields| fields.get("properties"))
            .and_then(Value::as_object);
        properties.extend(
            own.into_iter()
                .flatten()
                .map(|(k, v)| (k.clone(), v.clone())),
        );
    }
    link.filter.check(&target.name.to_lowercase(), &properties)
}

#[cfg(test)]
mod tests;
