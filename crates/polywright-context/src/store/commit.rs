//! Applying a checked change: writing its records, logging it with what
//! undoes it, and saying what to announce. A write that fails part way
//! puts back what was already written, so a change applies whole or not
//! at all.

use std::collections::BTreeMap;

use leviath_core::mime::sha256_hex;
use panel_spec::path::ProjectPath;
use panel_spec::slice::{Actor, Mutation, Origin};

use super::{Applied, Refusal};
use crate::backend::{ItemStore, StoreError, WriteToken};
use crate::bus::Changed;
use crate::item::{ItemKey, ItemRecord};
use crate::kind::{KindDef, KindId};
use crate::log::{Entry, Log, MutationEntry, Prior};
use crate::working::{CommitRecord, WorkingCopy};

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
    /// Write this item's working copy of an asset slot, or remove it.
    Working {
        /// The item.
        key: ItemKey,
        /// The asset slot.
        slot: String,
        /// The copy; `None` removes it.
        copy: Option<Box<WorkingCopy>>,
    },
    /// Replace a project file's bytes (a committed working copy). The
    /// bytes it replaces go to the blob cache first, so undo can put them
    /// back.
    File {
        /// The file.
        path: ProjectPath,
        /// Its new bytes.
        bytes: Vec<u8>,
    },
    /// Remove a project file (one a change made, put back). Its bytes go
    /// to the blob cache first, as for [`Write::File`].
    RemoveFile(ProjectPath),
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
    /// For a committed working copy, what it wrote.
    pub commit: Option<CommitRecord>,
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
    /// The item, when it was one (or its working copy).
    key: Option<String>,
    /// The kind, when it was one or an item's.
    kind: Option<String>,
    /// The item's version after, when the write sets it: `Some(None)`
    /// when it removes the item.
    version: Option<Option<u64>>,
}

/// Do `write` in `backend`.
fn put(backend: &dyn ItemStore, write: &Write) -> Result<(), StoreError> {
    let token = WriteToken::new();
    match write {
        Write::Item(record) => backend.write_item(record, token),
        Write::RemoveItem(key) => backend.delete_item(key, token),
        Write::Kind(def) => backend.write_kind(def, token),
        Write::RemoveKind(id) => backend.delete_kind(id, token),
        Write::Working { key, slot, copy } => {
            backend.write_working(key, slot, copy.as_deref(), token)
        }
        Write::File { path, bytes } => backend.write_file(path, bytes, token),
        Write::RemoveFile(path) => backend.remove_file(path, token),
    }
}

/// What `write` in `backend` will touch, read before it is done.
fn touches(backend: &dyn ItemStore, write: &Write) -> Result<Touched, StoreError> {
    match write {
        Write::Item(record) => item_touched(backend, &record.key(), Some(record.version)),
        Write::RemoveItem(key) => item_touched(backend, key, None),
        Write::Kind(def) => kind_touched(backend, &def.id, Some(def)),
        Write::RemoveKind(id) => kind_touched(backend, id, None),
        Write::Working { key, slot, copy } => {
            let before = backend.load_working(key, slot)?;
            Ok(Touched {
                prior: Prior::Working {
                    key: key.to_string(),
                    slot: slot.clone(),
                    copy: before.clone().map(Box::new),
                    after_rev: copy.as_ref().map(|copy| copy.rev),
                },
                restore: Write::Working {
                    key: key.clone(),
                    slot: slot.clone(),
                    copy: before.map(Box::new),
                },
                key: Some(key.to_string()),
                kind: Some(key.kind.to_string()),
                version: None,
            })
        }
        Write::File { path, bytes } => file_touched(backend, path, Some(bytes)),
        Write::RemoveFile(path) => file_touched(backend, path, None),
    }
}

/// What writing the project file `path` (to `after`; `None` removes it)
/// touches. The bytes it replaces go to the blob cache; a file that was
/// not there is removed again to put it back.
fn file_touched(
    backend: &dyn ItemStore,
    path: &ProjectPath,
    after: Option<&[u8]>,
) -> Result<Touched, StoreError> {
    let before = backend.read_file(path)?;
    let existed = before.is_some();
    let before = before.unwrap_or_default();
    let sha256 = sha256_hex(&before);
    let restore = match existed {
        true => {
            backend.put_blob(&sha256, &before)?;
            Write::File {
                path: path.clone(),
                bytes: before,
            }
        }
        false => Write::RemoveFile(path.clone()),
    };
    Ok(Touched {
        prior: Prior::File {
            path: path.to_string(),
            sha256,
            after_sha256: after.map(sha256_hex).unwrap_or_default(),
            existed,
        },
        restore,
        // The file is an item too, `file/<path>`: its views read it again.
        key: Some(format!("{}/{path}", crate::kind::FILE)),
        kind: Some(crate::kind::FILE.to_owned()),
        version: None,
    })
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
        kind: Some(key.kind.to_string()),
        version: Some(version),
    })
}

/// The SHA-256 a [`Prior::Kind`] keeps of `def` (of nothing, for `None`).
pub(super) fn kind_sha256(def: Option<&KindDef>) -> String {
    let text = def.map(|def| serde_json::to_string(def).expect("a kind always serializes"));
    sha256_hex(text.unwrap_or_default().as_bytes())
}

/// What writing the project kind `id` (as `after`; `None` removes it)
/// touches: its record as kept, so putting it back writes what was there.
fn kind_touched(
    backend: &dyn ItemStore,
    id: &KindId,
    after: Option<&KindDef>,
) -> Result<Touched, StoreError> {
    let before = backend.load_kind_record(id)?;
    let restore = match &before {
        Some(def) => Write::Kind(Box::new(def.clone())),
        None => Write::RemoveKind(id.clone()),
    };
    Ok(Touched {
        prior: Prior::Kind {
            id: id.to_string(),
            def: before.map(Box::new),
            after_sha256: Some(kind_sha256(after)),
        },
        restore,
        key: None,
        kind: Some(id.to_string()),
        version: None,
    })
}

/// What a commit wrote so far, put back (last first, best effort) unless
/// it is kept: when a later write or the log fails, and when anything
/// panics part way, so a change applies whole or not at all.
struct Rollback<'a> {
    /// Where it writes.
    backend: &'a dyn ItemStore,
    /// What it wrote, and how to put each back.
    touched: Vec<Touched>,
    /// Whether the change is whole and logged.
    kept: bool,
}

impl Drop for Rollback<'_> {
    fn drop(&mut self) {
        if self.kept {
            return;
        }
        for done in self.touched.iter().rev() {
            let _ignored = put(self.backend, &done.restore);
        }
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
    let mut rollback = Rollback {
        backend,
        touched: Vec::new(),
        kept: false,
    };
    for write in &plan.writes {
        let done = touches(backend, write)?;
        // A write that fails part way is put back with the rest.
        let put = put(backend, write);
        rollback.touched.push(done);
        put?;
    }
    let mut keys: Vec<String> = Vec::new();
    let mut kinds: Vec<String> = Vec::new();
    let mut versions = BTreeMap::new();
    for done in &rollback.touched {
        if let Some(key) = &done.key
            && !keys.contains(key)
        {
            keys.push(key.clone());
        }
        if let Some(kind) = &done.kind
            && !kinds.contains(kind)
        {
            kinds.push(kind.clone());
        }
        match (&done.key, done.version) {
            (Some(key), Some(Some(version))) => {
                versions.insert(key.clone(), version);
            }
            (Some(key), Some(None)) => {
                versions.remove(key);
            }
            _ => {}
        }
    }
    let inverse: Vec<Prior> = rollback
        .touched
        .iter()
        .map(|done| done.prior.clone())
        .collect();
    let seq = log.append(|seq, at| {
        Entry::Mutation(Box::new(MutationEntry {
            seq,
            at,
            actor: actor.clone(),
            origin: origin.clone(),
            mutation: mutation.clone(),
            effects: plan.effects.clone(),
            commit: plan.commit.clone(),
            inverse: inverse.clone(),
            keys: keys.clone(),
            kinds: kinds.clone(),
            after_versions: versions.clone(),
        }))
    })?;
    rollback.kept = true;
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
