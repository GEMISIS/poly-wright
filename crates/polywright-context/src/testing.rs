//! Direct writes for other crates' tests (the `test-support` feature): a
//! test seeds a store with records, valid or not, without going through
//! [`crate::Store::apply`]. Never enabled outside dev-dependencies.

use crate::backend::{ItemStore, StoreError, WriteToken};
use crate::item::{ItemKey, ItemRecord};
use crate::kind::{KindDef, KindId};

/// Seeding writes on any [`ItemStore`].
pub trait Seed {
    /// Write `item`'s record as it is.
    fn save_item(&self, item: &ItemRecord) -> Result<(), StoreError>;
    /// Remove the item `key`'s record.
    fn remove_item(&self, key: &ItemKey) -> Result<(), StoreError>;
    /// Write the kind `kind` as it is.
    fn save_kind(&self, kind: &KindDef) -> Result<(), StoreError>;
    /// Remove the kind `id`.
    fn remove_kind(&self, id: &KindId) -> Result<(), StoreError>;
}

impl<T: ItemStore + ?Sized> Seed for T {
    fn save_item(&self, item: &ItemRecord) -> Result<(), StoreError> {
        self.write_item(item, WriteToken::new())
    }
    fn remove_item(&self, key: &ItemKey) -> Result<(), StoreError> {
        self.delete_item(key, WriteToken::new())
    }
    fn save_kind(&self, kind: &KindDef) -> Result<(), StoreError> {
        self.write_kind(kind, WriteToken::new())
    }
    fn remove_kind(&self, id: &KindId) -> Result<(), StoreError> {
        self.delete_kind(id, WriteToken::new())
    }
}
