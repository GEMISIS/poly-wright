//! The fields a kind names, and what to say of a field it does not.
//!
//! A fields schema says nothing against a property it does not list, so a
//! model that writes `title` for a kind that calls it `name` is never
//! stopped by the schema. [`KindCatalog::unknown_fields`] stops it, and
//! says which fields the kind does have. It judges only what is written
//! now: a field that was already there, with the same value, is left
//! alone, so a record that holds one (from older code, or written by hand)
//! still saves with its other fields changed.

use panel_spec::suggest;
use serde_json::{Map, Value};

use super::{KindCatalog, KindDef, contracts};

/// The fields that say what an item is called, in the order to look for
/// one: for an id made from a name, and for the field a title-like word
/// stands for.
pub const NAMING_FIELDS: [&str; 3] = ["name", "title", "label"];

/// Schema keywords that may declare fields somewhere other than the
/// top-level `properties`: a schema using one does not close its kind.
const COMPOSING: [&str; 4] = ["allOf", "anyOf", "oneOf", "$ref"];

/// A field a kind does not name, and why, in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldRefusal {
    /// The field.
    pub name: String,
    /// What is wrong with it, starting "is not a field of a ...", with the
    /// kind's fields and what it probably meant.
    pub said: String,
}

impl KindCatalog {
    /// The names of `kind`'s fields, in the order its schema lists them
    /// (those of the kind it extends after its own), or `None` when the
    /// kind does not close its fields: no fields schema, none listed that
    /// the kind did not get from its parts' specs, one that takes more
    /// (`additionalProperties` set to `true` or to a schema), one that
    /// composes others (`allOf`, `anyOf`, `oneOf`, `$ref`), or no such kind.
    pub fn field_names(&self, kind: &str) -> Option<Vec<String>> {
        let def = self.get(kind)?;
        let base = def.extends.as_ref().and_then(|id| self.get(id.as_str()));
        let chain: Vec<&KindDef> = [Some(def), base].into_iter().flatten().collect();
        let schemas: Vec<&Value> = chain.iter().filter_map(|k| k.fields.as_ref()).collect();
        let open = schemas.iter().any(|schema| {
            let more = schema
                .get("additionalProperties")
                .is_some_and(|more| more != &Value::Bool(false));
            more || COMPOSING.iter().any(|word| schema.get(*word).is_some())
        });
        let mut names: Vec<String> = Vec::new();
        for schema in &schemas {
            let listed = schema.get("properties").and_then(Value::as_object);
            for name in listed.into_iter().flat_map(Map::keys) {
                if !names.contains(name) {
                    names.push(name.clone());
                }
            }
        }
        // PolyWright adds a field for each spec value an item may give: the
        // kind did not name those itself.
        let from_specs: Vec<String> = chain
            .iter()
            .flat_map(|k| {
                k.parts.iter().flat_map(|slot| {
                    contracts::item_params(slot)
                        .into_iter()
                        .map(|param| contracts::spec_field(k, &slot.name, &param))
                })
            })
            .collect();
        let declared = names.iter().any(|name| !from_specs.contains(name));
        (!open && declared).then_some(names)
    }

    /// Each field in `fields` that `kind` does not name and that is new or
    /// changed against `before` (the fields the item held, if it existed),
    /// with why. A null over a field the item held is not judged: it
    /// clears it. Empty when the kind does not close its fields
    /// ([`Self::field_names`]).
    pub fn refused_fields(
        &self,
        kind: &str,
        fields: &Map<String, Value>,
        before: Option<&Map<String, Value>>,
    ) -> Vec<FieldRefusal> {
        let Some(names) = self.field_names(kind) else {
            return Vec::new();
        };
        let have = names.join(", ");
        fields
            .iter()
            .filter(|(name, _)| !names.contains(name))
            .filter(|(name, value)| {
                let held = before.and_then(|b| b.get(*name));
                held != Some(*value) && !(value.is_null() && held.is_some())
            })
            .map(|(name, _)| {
                let said = match likely(name, &names) {
                    Some(Likely::Calls(right)) => format!(
                        "is not a field of a {kind}, which calls it {right:?} (its fields are {have})"
                    ),
                    Some(Likely::Spelling(right)) => format!(
                        "is not a field of a {kind} (its fields are {have}; did you mean {right:?}?)"
                    ),
                    None => format!("is not a field of a {kind} (its fields are {have})"),
                };
                FieldRefusal {
                    name: name.clone(),
                    said,
                }
            })
            .collect()
    }

    /// One sentence for each field [`Self::refused_fields`] gives: which
    /// field, what is wrong, and the fields the kind has.
    pub fn unknown_fields(
        &self,
        kind: &str,
        fields: &Map<String, Value>,
        before: Option<&Map<String, Value>>,
    ) -> Vec<String> {
        self.refused_fields(kind, fields, before)
            .into_iter()
            .map(|refused| format!("its field {:?} {}", refused.name, refused.said))
            .collect()
    }
}

/// What a field the kind lacks was most likely meant as.
enum Likely<'a> {
    /// The kind's own name for what a title-like word stands for.
    Calls(&'a str),
    /// A field spelled nearly the same.
    Spelling(&'a str),
}

/// The field in `names` that `word` most likely meant: the kind's own
/// naming field for a naming word, else a close spelling.
fn likely<'a>(word: &str, names: &'a [String]) -> Option<Likely<'a>> {
    let lower = word.to_lowercase();
    if NAMING_FIELDS.contains(&lower.as_str())
        && let Some(own) = NAMING_FIELDS
            .iter()
            .find_map(|like| names.iter().find(|name| name.as_str() == *like))
    {
        return Some(Likely::Calls(own));
    }
    let candidates: Vec<&str> = names.iter().map(String::as_str).collect();
    suggest::closest(word, &candidates).map(Likely::Spelling)
}
