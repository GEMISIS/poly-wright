//! The items a link's picker knows of ([`Picks`]), and which of them a
//! link takes.
//!
//! The snapshot keeps every item of every kind (its key, its name and the
//! values links' `where`s pick by: small), and answers a picker with the
//! items of a kind, each marked whether the link takes it
//! ([`polywright_context::kind::ItemFilter`] decides). The answer for a
//! kind and a filter is worked out once per snapshot and shared, and why a
//! held item doesn't fit is said only when asked, by its key. The
//! filtering lives here, not in the hosts: a host hands on the field's
//! [`panel_spec::schema::WHERE_MARK`], and the app, a render and a test
//! all answer the same way.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

use panel_spec::Pick;
use polywright_context::item::ItemRecord;
use polywright_context::kind::{ItemFilter, KindCatalog};
use polywright_context::registry::name_of;
use serde_json::{Map, Value};

/// One item a picker may offer, as the snapshot keeps it.
#[derive(Debug, Clone, PartialEq)]
pub struct Pickable {
    /// The item, as `kind/id`.
    pub key: String,
    /// What it is called: its name ([`name_of`]), else its id.
    pub label: String,
    /// Its values of the fields some link's `where` picks by.
    pub fields: Map<String, Value>,
}

/// The answers worked out so far, by kind and filter (as JSON).
type Memo = BTreeMap<(String, String), Arc<Vec<Pick>>>;

/// Each kind's items a link's picker may offer, and the kinds they are
/// matched under.
#[derive(Debug, Default)]
pub struct Picks {
    /// The kinds, for their fields' defaults and names.
    catalog: KindCatalog,
    /// Each kind's items, by kind id.
    items: BTreeMap<String, Vec<Pickable>>,
    /// The answers given, kept as long as the snapshot.
    memo: Mutex<Memo>,
}

impl Clone for Picks {
    fn clone(&self) -> Self {
        Self {
            catalog: self.catalog.clone(),
            items: self.items.clone(),
            memo: Mutex::default(),
        }
    }
}

impl PartialEq for Picks {
    fn eq(&self, other: &Self) -> bool {
        self.catalog == other.catalog && self.items == other.items
    }
}

impl Picks {
    /// Every one of `records` that is not merged away or deleted, under
    /// `catalog`.
    pub fn new(catalog: KindCatalog, records: &[ItemRecord]) -> Self {
        let named: BTreeSet<String> = catalog
            .kinds()
            .into_iter()
            .flat_map(|kind| &kind.refs)
            .flat_map(|link| link.filter.0.keys().cloned())
            .collect();
        let mut picks = Self {
            catalog,
            ..Self::default()
        };
        for record in records.iter().filter(|record| record.tombstone.is_none()) {
            let label = name_of(record).unwrap_or_else(|| record.id.0.clone());
            let fields = record
                .fields
                .iter()
                .filter(|(name, _)| named.contains(*name))
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect();
            picks.push(
                record.kind.as_str(),
                &record.key().to_string(),
                &label,
                fields,
            );
        }
        picks
    }

    /// Add the item `key` of `kind`, called `label`, whose fields are
    /// `fields`.
    pub fn push(&mut self, kind: &str, key: &str, label: &str, fields: Map<String, Value>) {
        self.items
            .entry(kind.to_owned())
            .or_default()
            .push(Pickable {
                key: key.to_owned(),
                label: label.to_owned(),
                fields,
            });
        self.memo
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    /// Every item of `kind`, each marked whether a link whose `where` is
    /// `filter` takes it. An empty filter takes every one. Worked out once
    /// for a kind and a filter, then shared.
    pub fn picks(&self, kind: &str, filter: &Map<String, Value>) -> Arc<Vec<Pick>> {
        let asked = (kind.to_owned(), Value::Object(filter.clone()).to_string());
        let mut memo = self.memo.lock().unwrap_or_else(PoisonError::into_inner);
        let made = memo.entry(asked).or_insert_with(|| {
            let filter = ItemFilter::from(filter);
            let picks = self.items.get(kind).into_iter().flatten().map(|item| {
                let value_of = |field: &str| self.catalog.field_value(kind, &item.fields, field);
                Pick {
                    key: item.key.clone(),
                    label: item.label.clone(),
                    takes: filter.matches(value_of),
                }
            });
            Arc::new(picks.collect())
        });
        Arc::clone(made)
    }

    /// Why a link whose `where` is `filter` doesn't take the item `key` of
    /// `kind` ("Ada's role is author, not reviewer or lead"); `None` when
    /// it takes it, or there is no such item.
    pub fn misfit(&self, kind: &str, filter: &Map<String, Value>, key: &str) -> Option<String> {
        let item = self.items.get(kind)?.iter().find(|item| item.key == key)?;
        let filter = ItemFilter::from(filter);
        self.catalog
            .misfit_note(kind, &filter, &item.label, &item.fields)
    }

    /// Whether it knows of no item.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

#[cfg(test)]
mod tests;
