//! The fields of a kind that take a fixed set of values.
//!
//! A fields schema declares such a field with an `enum` listing its
//! values, on the property itself or, for a list field, on its entries
//! (`items`): the one rule [`values_schema`] gives. An `enum` reached
//! through `allOf`, `anyOf`, `oneOf` or `$ref` is not read.
//! [`KindCatalog::choice_fields`] lists them, and
//! [`KindCatalog::choices_left_empty`] says which of them an item holds no
//! value for, so a tool that makes an item can tell its caller.

use serde_json::{Map, Value};

use super::filter::{text, values_schema};
use super::{KindCatalog, KindDef};

/// A field that takes a fixed set of values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoiceField {
    /// The field's name.
    pub name: String,
    /// Its values, as the schema lists them (a listed null left out), each
    /// as text.
    pub values: Vec<String>,
    /// Whether the field is a list that takes several of them.
    pub several: bool,
}

impl KindCatalog {
    /// The fields of `kind`, and of the kind it extends, whose schema lists
    /// the values the field takes. They come by name, the kind's own
    /// before those it only gets from the kind it extends, and a field both
    /// declare is the kind's own. A field with no values listed is not one.
    /// Empty when the catalog has no such kind.
    pub fn choice_fields(&self, kind: &str) -> Vec<ChoiceField> {
        let Some(def) = self.get(kind) else {
            return Vec::new();
        };
        let base = def.extends.as_ref().and_then(|id| self.get(id.as_str()));
        let mut found: Vec<ChoiceField> = Vec::new();
        for schema in [Some(def), base]
            .into_iter()
            .flatten()
            .filter_map(|k: &KindDef| k.fields.as_ref())
        {
            let listed = schema.get("properties").and_then(Value::as_object);
            for (name, property) in listed.into_iter().flatten() {
                let values: Vec<String> = values_schema(property)
                    .get("enum")
                    .and_then(Value::as_array)
                    .map(|values| {
                        let set = values.iter().filter(|value| !value.is_null());
                        set.map(text).collect()
                    })
                    .unwrap_or_default();
                if !values.is_empty() && found.iter().all(|have| &have.name != name) {
                    found.push(ChoiceField {
                        name: name.clone(),
                        values,
                        several: property.get("type").and_then(Value::as_str) == Some("array"),
                    });
                }
            }
        }
        found
    }

    /// Whether `fields`, an item of `kind`'s, hold a value for `field`: its
    /// own, or a default the kind gives. A null is none, and so is a list
    /// with no entries.
    pub fn holds_value(&self, kind: &str, fields: &Map<String, Value>, field: &str) -> bool {
        self.field_value(kind, fields, field)
            .is_some_and(|value| !value.is_null() && value.as_array().is_none_or(|v| !v.is_empty()))
    }

    /// The [`Self::choice_fields`] of `kind` that `fields` holds no value
    /// for ([`Self::holds_value`]), in the same order.
    pub fn choices_left_empty(&self, kind: &str, fields: &Map<String, Value>) -> Vec<ChoiceField> {
        self.choice_fields(kind)
            .into_iter()
            .filter(|choice| !self.holds_value(kind, fields, &choice.name))
            .collect()
    }
}
