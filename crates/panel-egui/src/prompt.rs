//! What an agent button's prompt template renders against: the context a
//! press builds from the panel, as [`panel_spec::template`] reads it.
//!
//! ```text
//! item:      { key, kind, id, <every field of the kind's schema> } | null
//! items:     [ <item>, … ]                 the button's items, 0..n
//! selection: { <declared>: item | [items] | region | null, … }
//! slot:      { <component slot>: item | [items] | value | null, … }
//! input:     "what the user typed"         only for a button with a request box
//! ```
//!
//! Every name the spec can refer to is there, as `null` when it has no
//! value now: a declared selection nothing is picked in, a slot whose
//! component shows nothing yet, a field the item never set. So the
//! renderer's strict rule is deterministic: a name that isn't in this
//! context is one the panel hasn't, and the press says so. A field comes
//! from the kind's schema (`null` when the item hasn't set it) and from
//! the item's own values; `key`, `kind` and `id` are every item's.

use std::collections::BTreeMap;

use panel_spec::slice::{ModelSlice, SliceItem, ViewState};
use panel_spec::spec::Cardinality;
use panel_spec::{Binding, ItemRef, PackRef, SelectionDecl, Source};
use serde_json::{Map, Value, json};

use crate::pack::{Scope, bound_items};
use crate::view::ViewHost;

/// The item `item` as the context has it: its key, kind and id, then its
/// kind's fields (`null` when unset) and its own values.
pub fn item_object(host: &dyn ViewHost, item: &SliceItem) -> Value {
    let mut object = Map::new();
    let schema = host.kind_schema(&item.kind);
    let declared = schema
        .as_ref()
        .and_then(|schema| schema.get("properties"))
        .and_then(Value::as_object);
    for field in declared.into_iter().flat_map(Map::keys) {
        object.insert(field.clone(), Value::Null);
    }
    for (field, value) in &item.fields {
        object.insert(field.clone(), value.clone());
    }
    let id = item.key.split_once('/').map_or("", |(_, id)| id);
    object.insert("key".to_owned(), json!(item.key));
    object.insert("kind".to_owned(), json!(item.kind));
    object.insert("id".to_owned(), json!(id));
    Value::Object(object)
}

/// A slice as the context has it: one item, a list of items, a field's
/// value, or `null` when it shows none of those.
fn slice_value(host: &dyn ViewHost, slice: &ModelSlice) -> Value {
    match slice {
        ModelSlice::Item { item } | ModelSlice::Asset { item, .. } => item_object(host, item),
        ModelSlice::Collection { items } => {
            Value::Array(items.iter().map(|item| item_object(host, item)).collect())
        }
        ModelSlice::Field { value, .. } => value.clone(),
        ModelSlice::Empty { .. }
        | ModelSlice::Pending
        | ModelSlice::Log { .. }
        | ModelSlice::Value { .. } => Value::Null,
    }
}

/// The one item `cx`'s component is bound to, when it is bound to one (by
/// key or by a selection): its key, or the selection's name as `$name`.
fn bound_one(binding: Option<&Binding>) -> Option<&ItemRef> {
    match &binding?.source {
        Source::Item(item) => Some(item),
        _ => None,
    }
}

/// The items an agent button works on, and whether its context is fixed:
/// its `item` (a key, or what its `$selection` holds); else, on a
/// component bound to one item, that item, so a button in the view and
/// one in the header naming the same item and `slot` do the same work;
/// else what its component is bound to and its `slice` selection's items.
pub fn subject(
    attached: &PackRef,
    binding: Option<&Binding>,
    state: &ViewState,
    slice: &ModelSlice,
) -> (Vec<String>, bool) {
    if let Some(item) = attached.param_str("item") {
        let items = match item.strip_prefix('$') {
            Some(name) => state.selected(name).to_vec(),
            None => vec![item.to_owned()],
        };
        return (items, true);
    }
    if bound_one(binding).is_some() {
        return (bound_items(slice), true);
    }
    let named = attached
        .param_str("slice")
        .and_then(|name| name.strip_prefix('$'));
    // A header button has no binding of its own, only the selection.
    let mut items = bound_items(slice);
    for key in named.map_or(&[][..], |name| state.selected(name)) {
        if !items.contains(key) {
            items.push(key.clone());
        }
    }
    (items, false)
}

/// Where a button's items come from, for the context.
pub struct Subject<'a> {
    /// What views need besides slices: kind schemas.
    pub host: &'a dyn ViewHost,
    /// The rest of the panel.
    pub scope: &'a dyn Scope,
    /// The panel's declared selections.
    pub decls: &'a BTreeMap<String, SelectionDecl>,
    /// The selections now.
    pub state: &'a ViewState,
    /// The button's component's own slice, looked in first.
    pub slice: &'a ModelSlice,
}

impl Subject<'_> {
    /// The item `key`, from the component's own slice when it shows it,
    /// else from the rest of the panel.
    fn item(&self, key: &str) -> Option<Value> {
        let own = match self.slice {
            ModelSlice::Item { item } | ModelSlice::Asset { item, .. } if item.key == key => {
                Some(item.clone())
            }
            ModelSlice::Collection { items } => items.iter().find(|item| item.key == key).cloned(),
            _ => None,
        };
        own.or_else(|| self.scope.item(key))
            .map(|item| item_object(self.host, &item))
    }

    /// The context for a button working on `items`: see the module docs.
    pub fn context(&self, items: &[String]) -> Value {
        let found: Vec<Value> = items.iter().filter_map(|key| self.item(key)).collect();
        let item = match found.as_slice() {
            [one] => one.clone(),
            _ => Value::Null,
        };
        let mut selection = Map::new();
        for (name, decl) in self.decls {
            let value = if decl.is_region() {
                self.state
                    .region(name)
                    .and_then(|region| serde_json::to_value(region).ok())
                    .unwrap_or(Value::Null)
            } else {
                let picked: Vec<Value> = self
                    .state
                    .selected(name)
                    .iter()
                    .filter_map(|key| self.item(key))
                    .collect();
                match (decl.cardinality, picked.as_slice()) {
                    (Cardinality::One, [one]) => one.clone(),
                    (Cardinality::One, _) => Value::Null,
                    (Cardinality::Many, _) => Value::Array(picked),
                }
            };
            selection.insert(name.clone(), value);
        }
        let mut slots = Map::new();
        for slot in self.scope.slots() {
            let value = self
                .scope
                .slot(&slot)
                .map_or(Value::Null, |slice| slice_value(self.host, &slice));
            slots.insert(slot, value);
        }
        json!({
            "item": item,
            "items": found,
            "selection": selection,
            "slot": slots,
        })
    }
}

#[cfg(test)]
mod tests;
