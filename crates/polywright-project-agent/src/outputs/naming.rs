//! What an item landed from a run is called, and which of its fields stay.

use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::KindCatalog;
use serde_json::Value;

/// `id` as a title to read: "blue-slime" is "Blue slime".
pub(super) fn titled(id: &str) -> String {
    let spaced = id.replace('-', " ");
    let mut chars = spaced.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Fill `item`'s `title` or `name` field (in that order, unlike
/// [`polywright_context::kind::NAMING_FIELDS`]: a kind with both has its
/// title filled), when its kind has one that is a
/// string and nothing has filled it, with its id as a title.
pub(super) fn fill_title(item: &mut ItemRecord, catalog: &KindCatalog) {
    let schema = catalog
        .get(item.kind.as_str())
        .and_then(|kind| kind.fields.as_ref());
    let field = ["title", "name"].into_iter().find(|field| {
        schema.is_some_and(|schema| schema["properties"][*field]["type"] == "string")
    });
    if let Some(field) = field
        && !item.fields.contains_key(field)
    {
        item.fields
            .insert(field.to_owned(), Value::String(titled(&item.id.0)));
    }
}

/// Take the fields `item`'s kind does not name off it, as the item was
/// `base`: a field it held goes back to its value, a new one goes. Each is
/// said in a sentence. Nothing is judged when `base` could not be read.
pub(super) fn without_strays(
    item: &mut ItemRecord,
    base: &Result<Option<ItemRecord>, String>,
    catalog: &KindCatalog,
    key: &ItemKey,
) -> Vec<String> {
    let Ok(held) = base else {
        return Vec::new();
    };
    let kind = item.kind.clone();
    let held = held.as_ref().map(|held| &held.fields);
    let mut said = Vec::new();
    for stray in catalog.refused_fields(kind.as_str(), &item.fields.clone(), held) {
        match held.and_then(|held| held.get(&stray.name)) {
            Some(was) => item.fields.insert(stray.name.clone(), was.clone()),
            None => item.fields.remove(&stray.name),
        };
        said.push(format!(
            "{key} was recorded without its field {:?}: it {}.",
            stray.name, stray.said
        ));
    }
    said
}
