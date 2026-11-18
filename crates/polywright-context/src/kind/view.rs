//! A kind as views see it: its fields' schema with its links in it, and
//! what is wrong with an item's fields as a person is told it.

use serde_json::Value;

use std::collections::BTreeSet;

use super::{KindCatalog, KindDef, KindId};
use panel_spec::schema;

impl KindDef {
    /// Its fields' schema as views are handed it: with each of its links
    /// a field of no name taken yet, marked
    /// [`schema::LINK_MARK`], an item picker of the kind it
    /// links to (a list of them for a link to many), so a form edits it;
    /// with its `where`, when it has one, as [`schema::WHERE_MARK`].
    /// `None` when it has neither fields nor links.
    pub fn view_schema(&self) -> Option<Value> {
        if self.refs.is_empty() {
            return self.fields.clone();
        }
        let mut schema = self
            .fields
            .clone()
            .unwrap_or_else(|| serde_json::json!({"type": "object"}));
        let Some(object) = schema.as_object_mut() else {
            return Some(schema);
        };
        let properties = object
            .entry("properties")
            .or_insert_with(|| serde_json::json!({}));
        let Some(properties) = properties.as_object_mut() else {
            return Some(schema);
        };
        for link in &self.refs {
            if properties.contains_key(&link.name) {
                continue;
            }
            let format = format!("ref:{}", link.kind.as_ref().map_or("", KindId::as_str));
            let one = serde_json::json!({"type": "string", "format": format});
            let mut property = match link.many {
                true => serde_json::json!({"type": "array", "items": one}),
                false => one,
            };
            property[schema::LINK_MARK] = Value::Bool(true);
            if !link.filter.is_empty() {
                property[schema::WHERE_MARK] = serde_json::json!(link.filter);
            }
            if !link.description.is_empty() {
                property["description"] = Value::String(link.description.clone());
            }
            properties.insert(link.name.clone(), property);
        }
        if let Some(Value::Array(order)) = object.get_mut("x-order") {
            for link in &self.refs {
                if !order.iter().any(|name| name.as_str() == Some(&link.name)) {
                    order.push(Value::String(link.name.clone()));
                }
            }
        }
        Some(schema)
    }
}

impl KindCatalog {
    /// Every way `fields` breaks `kind`'s fields schema ([`Self::field_errors`]),
    /// each once, as a person is told it: where it is by the names a form
    /// shows, and what to do, never a pointer or a pattern
    /// ([`schema::plain::said_at`]): "Tiles, row 2, Name: Use lowercase
    /// letters…".
    pub fn plain_field_errors(&self, kind: &str, fields: &Value) -> Vec<String> {
        let def = self.get(kind);
        let base = def
            .and_then(|def| def.extends.as_ref())
            .and_then(|id| self.get(id.as_str()));
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for rules in [base, def]
            .into_iter()
            .flatten()
            .filter_map(|kind| kind.fields.as_ref())
        {
            for error in schema::validate(rules, fields) {
                if !seen.insert(error.pointer.clone()) {
                    continue;
                }
                let (place, what) = schema::plain::said_at(rules, fields, &error.pointer);
                out.push(match place.is_empty() {
                    true => what,
                    false => format!("{place}: {what}"),
                });
            }
        }
        out
    }
}
