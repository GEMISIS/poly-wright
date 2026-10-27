//! Applying a checked change: writing its records, logging it with what
//! undoes it, and saying what to announce. A write that fails part way
//! puts back what was already written, so a change applies whole or not
//! at all.

use std::collections::BTreeMap;

use panel_spec::slice::{Actor, Mutation, Origin};

use super::{Applied, Refusal};
use crate::backend::{ItemStore, StoreError, WriteToken};
use crate::bus::Changed;
use crate::item::{ItemKey, ItemRecord};
use crate::kind::{KindDef, KindId};

use crate::log::{Entry, Log, MutationEntry, Prior};

/// One record a change writes.
#[derive(Debug, Clone)]
pub(super) enum Write {
    /// Write this item's record.
    Item(Box<ItemRecord>),
    /// Remove this item's record.
    RemoveItem(ItemKey),
    /// Write this project kind.
    Kind(Box<KindDef>),
    /// Remove this project kind.
    RemoveKind(KindId),
}

/// What a checked change writes, and what it says it did besides.
#[derive(Debug, Clone, Default)]
pub(super) struct Plan {
    /// The records, in order.
    pub writes: Vec<Write>,
    /// What it did besides writing (created, reused, conflicts).
    pub applied: Applied,
    /// For a whole record saved at once, each change it made.
    pub effects: Vec<Mutation>,
}

impl Plan {
    /// A plan that writes `writes`.
    pub fn new(writes: Vec<Write>) -> Self {
        Self {
            writes,
            ..Self::default()
        }
    }
}

/// What a write touched: the record before, how to put it back, and the
/// item or kind.
struct Touched {
    /// The record before.
    prior: Prior,
    /// The write that puts it back.
    restore: Write,
    /// The item, when it was one.
    key: Option<String>,
    /// The kind.
    kind: String,
    /// The item's version after (`None` when removed, or a kind).
    version: Option<u64>,
}

/// Do `write` in `backend`.
fn put(backend: &dyn ItemStore, write: &Write) -> Result<(), StoreError> {
    let token = WriteToken::new();
    match write {
        Write::Item(record) => backend.write_item(record, token),
        Write::RemoveItem(key) => backend.delete_item(key, token),
        Write::Kind(def) => backend.write_kind(def, token),
        Write::RemoveKind(id) => backend.delete_kind(id, token),
    }
}

/// What `write` in `backend` will touch, read before it is done.
fn touches(backend: &dyn ItemStore, write: &Write) -> Result<Touched, StoreError> {
    match write {
        Write::Item(record) => item_touched(backend, &record.key(), Some(record.version)),
        Write::RemoveItem(key) => item_touched(backend, key, None),
        Write::Kind(def) => kind_touched(backend, &def.id),
        Write::RemoveKind(id) => kind_touched(backend, id),
    }
}

/// What writing the item `key`, to `version` (`None` to remove it), touches.
fn item_touched(
    backend: &dyn ItemStore,
    key: &ItemKey,
    version: Option<u64>,
) -> Result<Touched, StoreError> {
    let before = backend.load_item(key)?;
    let restore = match &before {
        Some(record) => Write::Item(Box::new(record.clone())),
        None => Write::RemoveItem(key.clone()),
    };
    Ok(Touched {
        prior: Prior::Item {
            key: key.to_string(),
            record: before.map(Box::new),
        },
        restore,
        key: Some(key.to_string()),
        kind: key.kind.to_string(),
        version,
    })
}

/// What writing the project kind `id` touches.
fn kind_touched(backend: &dyn ItemStore, id: &KindId) -> Result<Touched, StoreError> {
    let before = backend
        .load_kinds()?
        .into_iter()
        .find(|kind| kind.id == *id);
    let restore = match &before {
        Some(def) => Write::Kind(Box::new(def.clone())),
        None => Write::RemoveKind(id.clone()),
    };
    Ok(Touched {
        prior: Prior::Kind {
            id: id.to_string(),
            def: before.map(Box::new),
        },
        restore,
        key: None,
        kind: id.to_string(),
        version: None,
    })
}

/// Put back what `touched` wrote, last first, best effort: a failure here
/// leaves the first failure's error to report.
fn put_back(backend: &dyn ItemStore, touched: &[Touched]) {
    for done in touched.iter().rev() {
        let _ignored = put(backend, &done.restore);
    }
}

/// Apply `plan` to `backend` and log it in `log` as `mutation` by `actor`
/// from `origin`; what it did and what to announce. A plan that writes
/// nothing is not logged.
pub(super) fn commit(
    backend: &dyn ItemStore,
    log: &Log,
    plan: Plan,
    mutation: &Mutation,
    actor: &Actor,
    origin: &Origin,
) -> Result<(Applied, Changed), Refusal> {
    if plan.writes.is_empty() {
        return Ok((plan.applied, Changed::default()));
    }
    let mut touched: Vec<Touched> = Vec::new();
    for write in &plan.writes {
        let done = touches(backend, write).and_then(|done| put(backend, write).map(|()| done));
        match done {
            Ok(done) => touched.push(done),
            Err(error) => {
                put_back(backend, &touched);
                return Err(error.into());
            }
        }
    }
    let mut keys: Vec<String> = Vec::new();
    let mut kinds: Vec<String> = Vec::new();
    let mut versions = BTreeMap::new();
    for done in &touched {
        if let Some(key) = &done.key
            && !keys.contains(key)
        {
            keys.push(key.clone());
        }
        if !kinds.contains(&done.kind) {
            kinds.push(done.kind.clone());
        }
        match (&done.key, done.version) {
            (Some(key), Some(version)) => {
                versions.insert(key.clone(), version);
            }
            (Some(key), None) => {
                versions.remove(key);
            }
            _ => {}
        }
    }
    let inverse: Vec<Prior> = touched.iter().map(|done| done.prior.clone()).collect();
    let logged = log.append(|seq, at| {
        Entry::Mutation(Box::new(MutationEntry {
            seq,
            at,
            actor: actor.clone(),
            origin: origin.clone(),
            mutation: mutation.clone(),
            effects: plan.effects.clone(),
            inverse: inverse.clone(),
            keys: keys.clone(),
            kinds: kinds.clone(),
            after_versions: versions.clone(),
        }))
    });
    let seq = match logged {
        Ok(seq) => seq,
        Err(error) => {
            put_back(backend, &touched);
            return Err(error.into());
        }
    };
    let changed = Changed {
        keys: keys.clone(),
        kinds: kinds.clone(),
        seq: Some(seq),
    };
    let applied = Applied {
        seq: Some(seq),
        keys,
        kinds,
        versions,
        ..plan.applied
    };
    Ok((applied, changed))
}
