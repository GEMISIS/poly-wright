//! Editing a project file's text from a panel
//! ([`Mutation::SetFileText`](panel_spec::slice::Mutation::SetFileText)):
//! the item `file/<path>` is the file, so the edit is the file rewritten.
//!
//! It is written like a committed working copy: the bytes it replaces go
//! to the blob cache and the log entry names both versions' SHA-256, so
//! undo puts them back. Any item record whose part is that file takes the
//! new version in the same entry (as an external edit would), so the
//! watcher finds nothing to explain when it sees the file change. It is
//! refused when the file is no longer the version the edit started from
//! (another program changed it meanwhile), for PolyWright's own files and
//! the files git would not keep (which are not items), for a file that is
//! not text or whose text a panel only saw the start of, and past
//! [`MAX_FILE_TEXT_BYTES`]. Only a person edits a file this way: an
//! agent's changes to files land with its task.

use leviath_core::mime::sha256_hex;
use panel_spec::error::{ErrorCode, PanelError};
use panel_spec::path::ProjectPath;
use panel_spec::slice::{Actor, MutationKind};

use super::super::Refusal;
use super::super::commit::{Plan, Write};
use super::Ctx;
use super::working::copy_write;
use crate::item::{ItemKey, PartRef};

/// The largest text a project file is edited to, in bytes: as much as a
/// file read as an item carries.
pub const MAX_FILE_TEXT_BYTES: usize = 256 * 1024;

/// Rewrite the project file `item` (`file/<path>`) with `text`, when it is
/// still the version whose SHA-256 is `base_sha256`.
pub(super) fn set_file_text(
    ctx: &Ctx<'_>,
    item: &str,
    text: &str,
    base_sha256: &str,
) -> Result<Plan, Refusal> {
    let rejected = |code, message: String| Err(Refusal::rejected(code, message));
    if !matches!(ctx.actor, Actor::User) {
        return rejected(
            ErrorCode::MutationNotPermitted,
            "only a person edits a project file from a panel; an agent's changes to files land \
             with its task"
                .to_owned(),
        );
    }
    let key = ctx.key(item)?;
    let file = key.kind.as_str() == crate::kind::FILE;
    let Some(path) = file.then(|| ProjectPath::new(&key.id.0).ok()).flatten() else {
        return rejected(
            ErrorCode::MutationNotPermitted,
            format!("{item} is not a project file: only file/<path> takes its text"),
        );
    };
    let own = path.as_str() == crate::MARKER_DIR
        || path
            .as_str()
            .starts_with(&format!("{}/", crate::MARKER_DIR));
    if own {
        return rejected(
            ErrorCode::MutationNotPermitted,
            format!("PolyWright keeps {path} itself; a panel can show it, not change it"),
        );
    }
    let Some(record) = ctx.backend.load_item(&key)? else {
        return Err(not_an_item(ctx, &path));
    };
    ctx.in_scope(&record)?;
    match record.file_text() {
        Some(true) => {}
        Some(false) if record.fields.contains_key("truncated") => {
            return rejected(
                ErrorCode::MutationNotPermitted,
                format!("{path} is too large to edit in a panel"),
            );
        }
        _ => {
            return rejected(
                ErrorCode::MutationNotPermitted,
                format!("{path} is not text, so a panel can't edit it"),
            );
        }
    }
    ctx.permits(&record, MutationKind::SetFileText)?;
    if text.len() > MAX_FILE_TEXT_BYTES {
        return rejected(
            ErrorCode::SchemaViolation,
            format!(
                "the new text of {path} is {} bytes, over the {MAX_FILE_TEXT_BYTES} a panel edits",
                text.len()
            ),
        );
    }
    let Some(now) = ctx.backend.read_file(&path)? else {
        return rejected(ErrorCode::AssetUnavailable, format!("{path} is not there"));
    };
    let now_sha256 = sha256_hex(&now);
    if now_sha256 != base_sha256 {
        return Err(Refusal::Rejected(
            PanelError::new(
                ErrorCode::StaleWorkingCopy,
                format!("{path} changed on disk since the edit started; saving would lose that"),
            )
            .expected(base_sha256.to_owned())
            .actual(now_sha256),
        ));
    }
    let bytes = text.as_bytes().to_vec();
    if bytes == now {
        return Ok(Plan::default());
    }
    let mut writes = vec![Write::File {
        path: path.clone(),
        bytes: bytes.clone(),
    }];
    writes.extend(followers(ctx, &key, &path, &bytes)?);
    Ok(Plan::new(writes))
}

/// Why the project file `path` is not an item: git would not keep it, or
/// it is not there.
fn not_an_item(ctx: &Ctx<'_>, path: &ProjectPath) -> Refusal {
    let there = ctx
        .backend
        .project_root()
        .is_some_and(|root| root.join(path.as_str()).is_file());
    let message = match there {
        true => format!(
            "{path} is not one of the project's files (it is ignored, hidden or in a tool's \
             folder), so a panel can't change it"
        ),
        false => format!("there is no file {path}"),
    };
    Refusal::rejected(ErrorCode::BindingUnresolvable, message)
}

/// What the item records whose part is the file `path` write when it
/// becomes `bytes`: each takes the new version, and a working copy over
/// it is stale exactly when it no longer sits on it. `key` is the file's
/// own item, which is no record.
pub(super) fn followers(
    ctx: &Ctx<'_>,
    key: &ItemKey,
    path: &ProjectPath,
    bytes: &[u8],
) -> Result<Vec<Write>, Refusal> {
    let sha256 = sha256_hex(bytes);
    let registry = ctx.registry()?;
    let mut writes = Vec::new();
    for record in ctx.backend.load_all_items()? {
        if record.key() == *key || record.tombstone.is_some() {
            continue;
        }
        let mut changed = ctx.touched(&record);
        let mut slots = Vec::new();
        for part in changed.parts.iter_mut().filter(|part| part.path == *path) {
            *part = PartRef::detect(&part.slot, path.clone(), bytes.to_vec(), &registry);
            slots.push(part.slot.clone());
        }
        if slots.is_empty() {
            continue;
        }
        let record_key = record.key();
        for slot in &slots {
            super::values::take_values(ctx, &mut changed, slot, bytes).map_err(|why| {
                Refusal::rejected(
                    ErrorCode::SchemaViolation,
                    format!("{path} holds {record_key}'s values, which can't take it: {why}"),
                )
            })?;
        }
        writes.push(Write::Item(Box::new(changed)));
        for slot in slots {
            if let Some(mut copy) = ctx.backend.load_working(&record_key, &slot)?
                && copy.stale != (copy.base_sha256 != sha256)
            {
                copy.stale = !copy.stale;
                writes.push(copy_write(record_key.clone(), &slot, Some(copy)));
            }
        }
    }
    Ok(writes)
}

#[cfg(test)]
mod tests;
