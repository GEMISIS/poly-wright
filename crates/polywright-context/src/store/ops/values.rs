//! An item's fields kept in step with the project files they are bound to
//! ([`crate::bound`]): a field set rewrites its values file's member and
//! its constants in the same change, and a values file changed any other
//! way is taken into the fields.

use std::collections::BTreeMap;

use panel_spec::error::ErrorCode;
use panel_spec::path::ProjectPath;

use super::super::Refusal;
use super::super::commit::Write;
use super::Ctx;
use super::text::followers;
use super::working::file_bytes;
use crate::bound::{self, VALUES_SLOT};
use crate::item::{ItemRecord, PartRef};

/// Refused when `path` is in PolyWright's own folder: an item's values are
/// never bound there, so the project's code never reads it.
fn outside_marker(path: &ProjectPath) -> Result<(), Refusal> {
    let own = path.as_str() == crate::MARKER_DIR
        || path
            .as_str()
            .starts_with(&format!("{}/", crate::MARKER_DIR));
    match own {
        true => Err(Refusal::rejected(
            ErrorCode::MutationNotPermitted,
            format!(
                "{path} is in PolyWright's own folder, which the project's code never reads: \
                 bind values to the project's own files"
            ),
        )),
        false => Ok(()),
    }
}

/// The top-level fields whose values `before` and `after` differ in.
fn changed(before: &ItemRecord, after: &ItemRecord) -> Vec<String> {
    let names = before.fields.keys().chain(after.fields.keys());
    let mut out: Vec<String> = Vec::new();
    for name in names {
        if !out.contains(name) && before.fields.get(name) != after.fields.get(name) {
            out.push(name.clone());
        }
    }
    out
}

/// What setting `before`'s fields to `record`'s writes besides the record:
/// each changed field's member in `record`'s values file and each
/// constant `record` binds it to, rewritten in place, and the records of
/// other items holding those files. `record`'s values part takes its
/// file's new version. Refused, with why, when a file can't take the
/// change: a values file that isn't a JSON object or loses a member, a
/// constant not defined exactly once, or one the code changed since.
pub(super) fn follow_fields(
    ctx: &Ctx<'_>,
    before: &ItemRecord,
    record: &mut ItemRecord,
) -> Result<Vec<Write>, Refusal> {
    let names = changed(before, record);
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let key = record.key();
    let mut files: BTreeMap<ProjectPath, Vec<u8>> = BTreeMap::new();
    if let Some(at) = record.parts.iter().position(|p| p.slot == VALUES_SLOT) {
        let part = record.parts[at].clone();
        outside_marker(&part.path)?;
        let original = file_bytes(ctx.backend, &part)?;
        let unfit = |why: String| {
            Refusal::rejected(
                ErrorCode::SchemaViolation,
                format!("{key}'s values file {} {why}", part.path),
            )
        };
        let members = bound::values_of(&original).map_err(unfit)?;
        let patched = names
            .iter()
            .filter(|name| members.contains_key(*name))
            .try_fold(original.clone(), |bytes, name| {
                let value = record
                    .fields
                    .get(name)
                    .ok_or_else(|| format!("keeps {name}, which the change takes off the item"))?;
                super::part::patched(&bytes, &panel_spec::pointer::push("", name), value)
            });
        let bytes = patched.map_err(unfit)?;
        if bytes != original {
            record.parts[at] = PartRef::detect(
                VALUES_SLOT,
                part.path.clone(),
                bytes.clone(),
                &ctx.registry()?,
            );
            files.insert(part.path, bytes);
        }
    }
    let bound: Vec<usize> = (0..record.constants.len())
        .filter(|at| names.contains(&record.constants[*at].field))
        .collect();
    let root = ctx.backend.project_root();
    let Some(root) = root.filter(|_| !bound.is_empty()) else {
        return match bound.is_empty() {
            true => follow_files(ctx, &key, files),
            false => Err(Refusal::rejected(
                ErrorCode::AssetUnavailable,
                format!(
                    "{key}'s values are bound to constants in code, which only a project on disk can change"
                ),
            )),
        };
    };
    for at in bound {
        let binding = record.constants[at].clone();
        let (name, field) = (&binding.name, &binding.field);
        outside_marker(&binding.path)?;
        let found = bound::locate(&root, &binding).map_err(|why| {
            Refusal::rejected(
                ErrorCode::BindingUnresolvable,
                format!(
                    "{key}'s {field}: its constant {name} {why}; fix the binding before changing it"
                ),
            )
        })?;
        let path = found.binding.path.clone();
        let text = files.get(&path).map_or(found.text, |bytes| {
            String::from_utf8_lossy(bytes).into_owned()
        });
        let Some(value) = record.fields.get(field) else {
            return Err(Refusal::rejected(
                ErrorCode::SchemaViolation,
                format!("{key}'s {field} is bound to {name} in {path}, so it can't be taken off"),
            ));
        };
        let rewritten =
            bound::rewrite_constant(&text, &found.binding, before.fields.get(field), value)
                .map_err(|unset| {
                    let (code, why) = unset.split();
                    Refusal::rejected(
                        code,
                        format!("{key}'s {field} is bound to {name}, but {path} {why}"),
                    )
                })?;
        record.constants[at] = found.binding;
        if let Some(rewritten) = rewritten {
            files.insert(path, rewritten.into_bytes());
        }
    }
    follow_files(ctx, &key, files)
}

/// The writes of `files`, each with the records of other items than `key`
/// holding it.
fn follow_files(
    ctx: &Ctx<'_>,
    key: &crate::item::ItemKey,
    files: BTreeMap<ProjectPath, Vec<u8>>,
) -> Result<Vec<Write>, Refusal> {
    let mut writes = Vec::new();
    for (path, bytes) in files {
        let others = followers(ctx, key, &path, &bytes)?;
        writes.push(Write::File { path, bytes });
        writes.extend(others);
    }
    Ok(writes)
}

/// `record` with its fields taken from its values file, when `slot` is
/// [`VALUES_SLOT`] and the file is now `bytes`: each member, every one a
/// field of its kind. Why not, when the file isn't a JSON object, names a
/// member that is no field, or its values don't fit the kind.
pub(super) fn take_values(
    ctx: &Ctx<'_>,
    record: &mut ItemRecord,
    slot: &str,
    bytes: &[u8],
) -> Result<(), String> {
    if slot != VALUES_SLOT {
        return Ok(());
    }
    let members = bound::values_of(bytes)?;
    let mut taken = record.clone();
    taken.fields = bound::taken(&ctx.catalog, record, &members)?;
    ctx.fits(&taken)
        .map_err(|refusal| refusal.panel_error().message)?;
    record.fields = taken.fields;
    Ok(())
}

#[cfg(test)]
mod tests;
