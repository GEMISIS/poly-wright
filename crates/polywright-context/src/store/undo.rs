//! Undoing a log entry: what it changed is put back as it was, as a new
//! entry, so the undo is itself undoable and History reads in order.

use std::collections::BTreeSet;
use std::sync::{Mutex, PoisonError};

use leviath_core::mime::sha256_hex;
use panel_spec::error::{ErrorCode, PanelError};
use panel_spec::path::ProjectPath;
use panel_spec::slice::{Actor, Mutation, Origin};
use serde_json::Value;

use super::commit::{Plan, Write, commit, kind_sha256};
use super::{Applied, Refusal};
use crate::backend::ItemStore;
use crate::bus::Changed;
use crate::item::{ItemKey, ItemRecord};
use crate::kind::{KindDef, KindId};
use crate::log::{Entry, LandingUndo, LandingUndoneEntry, Log, MutationEntry, Prior};
use crate::working::WorkingCopy;
use since::Since;

mod since;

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
            let (mutation, plan) = restore(backend, log, &entry, force)?;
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

/// Refused, with why in words, when putting `back` in place of `now`
/// would link an item its ref's `where` doesn't take (it changed since
/// the link was removed): an undo is asked for, like a click, so it is
/// refused, and nothing changes.
fn relinks(
    backend: &dyn ItemStore,
    back: &ItemRecord,
    now: Option<&ItemRecord>,
) -> Result<(), Refusal> {
    let catalog = crate::kind::KindCatalog::with_project(backend.load_kinds()?).0;
    let held = now.map(|now| now.refs.as_slice()).unwrap_or_default();
    for link in back.refs.iter().filter(|link| !held.contains(link)) {
        let Some(target) = backend.load_item(&link.key())? else {
            continue;
        };
        if let Some(why) = catalog.misfit(back.kind.as_str(), &link.name, &target) {
            return Err(Refusal::rejected(
                ErrorCode::SchemaViolation,
                format!(
                    "it would link {} to {} again, which its {} no longer takes: {why}",
                    back.key(),
                    target.key(),
                    link.name
                ),
            ));
        }
    }
    Ok(())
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

/// The plan that puts back what `entry` (of `log`) changed, and the
/// mutation it is logged as. Held when an item it changed changed again
/// and is not back as it left it (see [`Since`]), unless `force`.
fn restore(
    backend: &dyn ItemStore,
    log: &Log,
    entry: &MutationEntry,
    force: bool,
) -> Result<(Mutation, Plan), Refusal> {
    let mut since = Since::new(log, entry.seq);
    let mut writes = Vec::new();
    for prior in entry.inverse.iter().rev() {
        match prior {
            Prior::Item { key, record } => {
                let parsed = ItemKey::parse(key).map_err(|message| {
                    Refusal::rejected(ErrorCode::BindingUnresolvable, message)
                })?;
                let record_now = backend.load_item(&parsed)?;
                let now = record_now.as_ref().map(|r| r.version);
                let after = entry.after_versions.get(key).copied();
                if !force && now != after && !since.item_as_left(key, after, record_now.as_ref())? {
                    return Err(Refusal::Held {
                        item: key.clone(),
                        base: after.unwrap_or(0),
                        current: now.unwrap_or(0),
                    });
                }
                match record {
                    Some(record) => {
                        relinks(backend, record, record_now.as_ref())?;
                        let mut back = (**record).clone();
                        back.version = now.unwrap_or(0).max(back.version) + 1;
                        writes.push(Write::Item(Box::new(back)));
                    }
                    None if now.is_some() => writes.push(Write::RemoveItem(parsed)),
                    None => {}
                }
            }
            Prior::Kind {
                id,
                def,
                after_sha256,
            } => writes.push(kind_back(backend, id, def, after_sha256.as_deref(), force)?),
            Prior::Working {
                key,
                slot,
                copy,
                after_rev,
            } => writes.push(working_back(
                backend, &mut since, key, slot, copy, *after_rev, force,
            )?),
            Prior::File {
                path,
                sha256,
                after_sha256,
                existed,
            } => writes.push(file_back(
                backend,
                path,
                sha256,
                after_sha256,
                *existed,
                force,
            )?),
        }
    }
    orphans(backend, &writes)?;
    restale(backend, &mut writes);
    Ok((undoing(entry, &writes), Plan::new(writes)))
}

/// Give each working copy `writes` put back the stale flag it has over
/// its file as the undo leaves it: the flag changes without a revision
/// (the watcher sets it), so the copy's earlier flag may no longer hold.
/// A file or record that can't be read leaves the copy stale.
fn restale(backend: &dyn ItemStore, writes: &mut [Write]) {
    let flags: Vec<Option<bool>> = writes
        .iter()
        .map(|write| stale_after(backend, writes, write))
        .collect();
    for (write, flag) in writes.iter_mut().zip(flags) {
        if let (
            Write::Working {
                copy: Some(copy), ..
            },
            Some(stale),
        ) = (write, flag)
        {
            copy.stale = stale;
        }
    }
}

/// Whether the working copy `write` puts back is stale once `writes` are
/// done; `None` for a write that puts back no copy.
fn stale_after(backend: &dyn ItemStore, writes: &[Write], write: &Write) -> Option<bool> {
    let Write::Working {
        key,
        slot,
        copy: Some(copy),
    } = write
    else {
        return None;
    };
    let record = writes.iter().find_map(|write| match write {
        Write::Item(record) if record.key() == *key => Some((**record).clone()),
        _ => None,
    });
    let record = record.or_else(|| backend.load_item(key).ok().flatten());
    let root = backend.project_root();
    let now = record
        .and_then(|record| crate::working::copy_file(root.as_deref(), &record, slot))
        .and_then(|part| file_after(backend, writes, &part.path));
    Some(now.as_deref() != Some(copy.base_sha256.as_str()))
}

/// The SHA-256 of the file `path` once `writes` are done (`None`: not
/// there, or unreadable). An undo only removes a file a change made
/// beside a part's (a fork's variant), never a part's own, so only writes
/// are looked at.
fn file_after(backend: &dyn ItemStore, writes: &[Write], path: &ProjectPath) -> Option<String> {
    let written = writes.iter().find_map(|write| match write {
        Write::File { path: to, bytes } if to == path => Some(sha256_hex(bytes)),
        _ => None,
    });
    written.or_else(|| {
        let bytes = backend.read_file(path).ok().flatten();
        bytes.map(|bytes| sha256_hex(&bytes))
    })
}

/// The write that puts the project kind `id` back to `def` (removes it for
/// `None`). Held when it changed since the entry left it at
/// `after_sha256` (see [`kind_sha256`]), unless `force`.
fn kind_back(
    backend: &dyn ItemStore,
    id: &str,
    def: &Option<Box<KindDef>>,
    after_sha256: Option<&str>,
    force: bool,
) -> Result<Write, Refusal> {
    let parsed = KindId::new(id)
        .map_err(|message| Refusal::rejected(ErrorCode::SchemaViolation, message))?;
    let now = kind_sha256(backend.load_kind_record(&parsed)?.as_ref());
    if !force && after_sha256.is_some_and(|after| after != now) {
        return Err(Refusal::rejected(
            ErrorCode::StaleWorkingCopy,
            format!("the kind {id} changed since; undoing would lose that change"),
        ));
    }
    Ok(match def {
        Some(def) => Write::Kind(def.clone()),
        None => Write::RemoveKind(parsed),
    })
}

/// Refused when `writes` remove a kind that items still have, other than
/// items they remove too: they would be left with no kind.
fn orphans(backend: &dyn ItemStore, writes: &[Write]) -> Result<(), Refusal> {
    for write in writes {
        let Write::RemoveKind(kind) = write else {
            continue;
        };
        let removed = |key: &ItemKey| {
            writes
                .iter()
                .any(|write| matches!(write, Write::RemoveItem(gone) if gone == key))
        };
        let left: Vec<String> = backend
            .load_items(kind)?
            .iter()
            .map(ItemRecord::key)
            .filter(|key| !removed(key))
            .map(|key| key.to_string())
            .collect();
        if !left.is_empty() {
            return Err(Refusal::Rejected(
                PanelError::new(
                    ErrorCode::MutationNotPermitted,
                    format!(
                        "the kind {kind} still has items ({}); undo or delete them first",
                        left.join(", ")
                    ),
                )
                .suggest(left),
            ));
        }
    }
    Ok(())
}

/// The write that puts `key`'s working copy of `slot` back to `copy`, one
/// revision past whatever it is at now. Held when it changed since the
/// entry left it at `after_rev` and is not back as it left it (see
/// [`Since`]), unless `force`.
fn working_back(
    backend: &dyn ItemStore,
    since: &mut Since<'_>,
    key: &str,
    slot: &str,
    copy: &Option<Box<WorkingCopy>>,
    after_rev: Option<u64>,
    force: bool,
) -> Result<Write, Refusal> {
    let parsed = ItemKey::parse(key)
        .map_err(|message| Refusal::rejected(ErrorCode::BindingUnresolvable, message))?;
    let copy_now = backend.load_working(&parsed, slot)?;
    let now = copy_now.as_ref().map(|copy| copy.rev);
    if !force && now != after_rev && !since.copy_as_left(key, slot, after_rev, copy_now.as_ref())? {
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
/// the file `path`, or removes it when it was not there (`existed`).
/// Refused as stale when the file changed since the entry left it at
/// `after_sha256` (empty: removed), unless `force`.
fn file_back(
    backend: &dyn ItemStore,
    path: &str,
    sha256: &str,
    after_sha256: &str,
    existed: bool,
    force: bool,
) -> Result<Write, Refusal> {
    let parsed = ProjectPath::new(path)
        .map_err(|message| Refusal::rejected(ErrorCode::AssetUnavailable, message))?;
    let now = backend.read_file(&parsed)?.map(|bytes| sha256_hex(&bytes));
    let after = Some(after_sha256).filter(|after| !after.is_empty());
    if !force && now.as_deref() != after {
        return Err(Refusal::rejected(
            ErrorCode::StaleWorkingCopy,
            format!("{path} changed since; undoing would lose that change"),
        ));
    }
    if !existed {
        return Ok(Write::RemoveFile(parsed));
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
/// field set back to what it was, an unlink for a link, a file's text put
/// back (from `writes`, which undo it). One with no plain opposite is
/// logged as itself, from the undo.
fn undoing(entry: &MutationEntry, writes: &[Write]) -> Mutation {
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
        Mutation::SetFileText { item, text, .. } => {
            let back = writes.iter().find_map(|write| match write {
                Write::File { bytes, .. } => Some(bytes.as_slice()),
                _ => None,
            });
            Mutation::SetFileText {
                item: item.clone(),
                text: String::from_utf8_lossy(back.unwrap_or_default()).into_owned(),
                base_sha256: sha256_hex(text.as_bytes()),
            }
        }
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests;
