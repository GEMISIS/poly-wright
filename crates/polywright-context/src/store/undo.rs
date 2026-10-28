//! Undoing a log entry: what it changed is put back as it was, as a new
//! entry, so the undo is itself undoable and History reads in order.

use std::collections::BTreeSet;
use std::sync::{Mutex, PoisonError};

use leviath_core::mime::sha256_hex;
use panel_spec::error::ErrorCode;
use panel_spec::path::ProjectPath;
use panel_spec::slice::{Actor, Mutation, Origin};
use serde_json::Value;

use super::commit::{Plan, Write, commit};
use super::{Applied, Refusal};
use crate::backend::ItemStore;
use crate::bus::Changed;
use crate::item::{ItemKey, ItemRecord};
use crate::kind::KindId;
use crate::log::{Entry, LandingUndo, LandingUndoneEntry, Log, MutationEntry, Prior};
use crate::working::WorkingCopy;

/// Undo the entry `seq` of `log` as `actor` (see [`super::Store::undo`]).
/// A change is undone under the write lock; a landing is undone by
/// `landing` outside it, so the Lander may write to the store, and once
/// only: `undoing` holds the landings being undone now.
pub(super) fn undo(
    backend: &dyn ItemStore,
    log: &Log,
    seq: u64,
    actor: &Actor,
    force: bool,
    landing: Option<&dyn LandingUndo>,
    undoing: &Mutex<BTreeSet<u64>>,
) -> Result<(Applied, Changed), Refusal> {
    let Some(entry) = log.get(seq)? else {
        return Err(Refusal::rejected(
            ErrorCode::BindingUnresolvable,
            format!("the log has no entry {seq}"),
        ));
    };
    match entry {
        // The record would name a file that is no longer there, and the
        // watcher would see the edit again.
        Entry::Mutation(entry) if matches!(entry.mutation, Mutation::ExternalEdit { .. }) => {
            Err(Refusal::rejected(
                ErrorCode::MutationNotPermitted,
                format!(
                    "entry {seq} records a file changed outside PolyWright; change the file back \
                     to undo it"
                ),
            ))
        }
        Entry::Mutation(entry) => {
            let _writing = super::write_lock();
            let (mutation, plan) = restore(backend, &entry, force)?;
            commit(backend, log, plan, &mutation, actor, &Origin::Undo { seq })
        }
        Entry::Landed(landed) => {
            let Some(landing) = landing else {
                return Err(Refusal::Failed {
                    message: "nothing here can undo a landing yet".to_owned(),
                });
            };
            let _claim = Claim::take(undoing, seq)?;
            if was_undone(log, seq)? {
                return Err(Refusal::rejected(
                    ErrorCode::MutationNotPermitted,
                    format!("the landing of entry {seq} was undone already"),
                ));
            }
            landing
                .undo_landing(&landed.task, &landed.lander_record)
                .map_err(|message| Refusal::Failed { message })?;
            let _writing = super::write_lock();
            let undone = log.append(|next, at| {
                Entry::LandingUndone(LandingUndoneEntry {
                    seq: next,
                    at,
                    actor: actor.clone(),
                    of: seq,
                })
            })?;
            let applied = Applied {
                seq: Some(undone),
                ..Applied::default()
            };
            let changed = Changed {
                seq: Some(undone),
                ..Changed::default()
            };
            Ok((applied, changed))
        }
        Entry::LandingUndone(_) => Err(Refusal::rejected(
            ErrorCode::MutationNotPermitted,
            format!("entry {seq} undid a landing; land the task again instead"),
        )),
    }
}

/// Whether `log` records the landing `seq` as undone.
fn was_undone(log: &Log, seq: u64) -> Result<bool, Refusal> {
    let entries = log.entries()?;
    Ok(entries
        .iter()
        .any(|entry| matches!(entry, Entry::LandingUndone(undone) if undone.of == seq)))
}

/// A landing being undone, released when dropped.
struct Claim<'a> {
    /// The landings being undone.
    undoing: &'a Mutex<BTreeSet<u64>>,
    /// This one.
    seq: u64,
}

impl<'a> Claim<'a> {
    /// Claim the landing `seq`, refused while another undo of it runs.
    fn take(undoing: &'a Mutex<BTreeSet<u64>>, seq: u64) -> Result<Self, Refusal> {
        let mut held = undoing.lock().unwrap_or_else(PoisonError::into_inner);
        match held.insert(seq) {
            true => Ok(Self { undoing, seq }),
            false => Err(Refusal::rejected(
                ErrorCode::MutationNotPermitted,
                format!("the landing of entry {seq} is being undone already"),
            )),
        }
    }
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        let mut held = self.undoing.lock().unwrap_or_else(PoisonError::into_inner);
        held.remove(&self.seq);
    }
}

/// The plan that puts back what `entry` changed, and the mutation it is
/// logged as. Held when an item it changed changed again, unless `force`.
fn restore(
    backend: &dyn ItemStore,
    entry: &MutationEntry,
    force: bool,
) -> Result<(Mutation, Plan), Refusal> {
    let mut writes = Vec::new();
    for prior in entry.inverse.iter().rev() {
        match prior {
            Prior::Item { key, record } => {
                let parsed = ItemKey::parse(key).map_err(|message| {
                    Refusal::rejected(ErrorCode::BindingUnresolvable, message)
                })?;
                let now = backend.load_item(&parsed)?.map(|r| r.version);
                let after = entry.after_versions.get(key).copied();
                if !force && now != after {
                    return Err(Refusal::Held {
                        item: key.clone(),
                        base: after.unwrap_or(0),
                        current: now.unwrap_or(0),
                    });
                }
                match record {
                    Some(record) => {
                        let mut back = (**record).clone();
                        back.version = now.unwrap_or(0).max(back.version) + 1;
                        writes.push(Write::Item(Box::new(back)));
                    }
                    None if now.is_some() => writes.push(Write::RemoveItem(parsed)),
                    None => {}
                }
            }
            Prior::Kind { id, def } => match (def, KindId::new(id)) {
                (Some(def), _) => writes.push(Write::Kind(def.clone())),
                (None, Ok(id)) => writes.push(Write::RemoveKind(id)),
                (None, Err(message)) => {
                    return Err(Refusal::rejected(ErrorCode::SchemaViolation, message));
                }
            },
            Prior::Working {
                key,
                slot,
                copy,
                after_rev,
            } => writes.push(working_back(backend, key, slot, copy, *after_rev, force)?),
            Prior::File {
                path,
                sha256,
                after_sha256,
            } => writes.push(file_back(backend, path, sha256, after_sha256, force)?),
        }
    }
    Ok((undoing(entry), Plan::new(writes)))
}

/// The write that puts `key`'s working copy of `slot` back to `copy`, one
/// revision past whatever it is at now. Held when it changed since the
/// entry left it at `after_rev`, unless `force`.
fn working_back(
    backend: &dyn ItemStore,
    key: &str,
    slot: &str,
    copy: &Option<Box<WorkingCopy>>,
    after_rev: Option<u64>,
    force: bool,
) -> Result<Write, Refusal> {
    let parsed = ItemKey::parse(key)
        .map_err(|message| Refusal::rejected(ErrorCode::BindingUnresolvable, message))?;
    let now = backend.load_working(&parsed, slot)?.map(|copy| copy.rev);
    if !force && now != after_rev {
        return Err(Refusal::Held {
            item: key.to_owned(),
            base: after_rev.unwrap_or(0),
            current: now.unwrap_or(0),
        });
    }
    let copy = copy.clone().map(|mut back| {
        back.rev = now.unwrap_or(0).max(back.rev) + 1;
        back
    });
    Ok(Write::Working {
        key: parsed,
        slot: slot.to_owned(),
        copy,
    })
}

/// The write that puts the bytes the blob cache keeps as `sha256` back in
/// the file `path`. Refused as stale when the file changed since the entry
/// left it at `after_sha256`, unless `force`.
fn file_back(
    backend: &dyn ItemStore,
    path: &str,
    sha256: &str,
    after_sha256: &str,
    force: bool,
) -> Result<Write, Refusal> {
    let parsed = ProjectPath::new(path)
        .map_err(|message| Refusal::rejected(ErrorCode::AssetUnavailable, message))?;
    let now = backend.read_file(&parsed)?.map(|bytes| sha256_hex(&bytes));
    if !force && now.as_deref() != Some(after_sha256) {
        return Err(Refusal::rejected(
            ErrorCode::StaleWorkingCopy,
            format!("{path} changed since; undoing would lose that change"),
        ));
    }
    match backend.load_blob(sha256)? {
        Some(bytes) => Ok(Write::File {
            path: parsed,
            bytes,
        }),
        None => Err(Refusal::rejected(
            ErrorCode::AssetUnavailable,
            format!("the version of {path} to put back ({sha256}) is not in the blob cache"),
        )),
    }
}

/// The prior record of `key` in `entry`, when it had one.
fn prior_of<'a>(entry: &'a MutationEntry, key: &str) -> Option<&'a ItemRecord> {
    entry.inverse.iter().find_map(|prior| prior.item(key))
}

/// The mutation that reads as undoing `entry`'s: a delete for a create, a
/// field set back to what it was, an unlink for a link. One with no plain
/// opposite is logged as itself, from the undo.
fn undoing(entry: &MutationEntry) -> Mutation {
    let first = entry.keys.first().cloned().unwrap_or_default();
    match &entry.mutation {
        Mutation::CreateItem { .. } => Mutation::DeleteItem { item: first },
        Mutation::DeleteItem { item } => {
            let before = prior_of(entry, item);
            Mutation::CreateItem {
                kind: before.map_or_else(String::new, |r| r.kind.to_string()),
                id: before.map(|r| r.id.0.clone()),
                fields: before.map(|r| r.fields.clone()).unwrap_or_default(),
            }
        }
        Mutation::SetField { item, path, .. } => {
            let value = prior_of(entry, item)
                .and_then(|r| Value::Object(r.fields.clone()).pointer(path).cloned())
                .unwrap_or(Value::Null);
            Mutation::SetField {
                item: item.clone(),
                path: path.clone(),
                value,
            }
        }
        Mutation::SetAsset { item, slot, .. } => {
            let path = prior_of(entry, item)
                .and_then(|r| r.parts.iter().find(|p| p.slot == *slot))
                .map(|p| p.path.to_string())
                .unwrap_or_default();
            Mutation::SetAsset {
                item: item.clone(),
                slot: slot.clone(),
                path,
            }
        }
        Mutation::AddLink { from, link, to } => Mutation::RemoveLink {
            from: from.clone(),
            link: link.clone(),
            to: to.clone(),
        },
        Mutation::RemoveLink { from, link, to } => Mutation::AddLink {
            from: from.clone(),
            link: link.clone(),
            to: to.clone(),
        },
        other => other.clone(),
    }
}
