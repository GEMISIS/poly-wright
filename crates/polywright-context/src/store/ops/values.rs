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
use crate::bound::{self, ConstantBinding, Standing, Unset, VALUES_SLOT};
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

/// `binding` of `key`, checked against the project at `root` before its
/// constant is set: as it is when its constant is still where it is
/// bound, bound to the one file it moved to, else refused with why (a
/// guessed place is never written).
fn located(
    root: &std::path::Path,
    key: &crate::item::ItemKey,
    binding: &ConstantBinding,
) -> Result<ConstantBinding, Refusal> {
    match bound::standing(root, binding) {
        Standing::Found => Ok(binding.clone()),
        Standing::Moved(path) => Ok(ConstantBinding {
            path,
            ..binding.clone()
        }),
        Standing::Broken { why, .. } => Err(Refusal::rejected(
            ErrorCode::BindingUnresolvable,
            format!(
                "{key}'s {}: its constant {} {why}; fix the binding before changing it",
                binding.field, binding.name
            ),
        )),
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
        let mut bytes = file_bytes(ctx.backend, &part)?;
        let unfit = |why: String| {
            Refusal::rejected(
                ErrorCode::SchemaViolation,
                format!("{key}'s values file {} {why}", part.path),
            )
        };
        let members = bound::values_of(&bytes).map_err(unfit)?;
        for name in names.iter().filter(|name| members.contains_key(*name)) {
            let Some(value) = record.fields.get(name) else {
                return Err(unfit(format!(
                    "keeps {name}, which the change takes off the item"
                )));
            };
            let pointer = panel_spec::pointer::push("", name);
            bytes = super::part::patched(&bytes, &pointer, value).map_err(unfit)?;
        }
        if bytes != file_bytes(ctx.backend, &part)? {
            record.parts[at] = PartRef::detect(
                VALUES_SLOT,
                part.path.clone(),
                bytes.clone(),
                &ctx.registry()?,
            );
            files.insert(part.path, bytes);
        }
    }
    let root = ctx.backend.project_root();
    for at in 0..record.constants.len() {
        if !names.contains(&record.constants[at].field) {
            continue;
        }
        if let Some(root) = &root {
            record.constants[at] = located(root, &key, &record.constants[at])?;
        }
        let binding = &record.constants[at];
        let (path, name, field) = (&binding.path, &binding.name, &binding.field);
        outside_marker(path)?;
        let text = match files.get(path) {
            Some(bytes) => Some(bytes.clone()),
            None => ctx.backend.read_file(path)?,
        };
        let Some(text) = text.and_then(|bytes| String::from_utf8(bytes).ok()) else {
            return Err(Refusal::rejected(
                ErrorCode::AssetUnavailable,
                format!("{key}'s {field} is bound to {name} in {path}, which is not there as text"),
            ));
        };
        let Some(value) = record.fields.get(field) else {
            return Err(Refusal::rejected(
                ErrorCode::SchemaViolation,
                format!("{key}'s {field} is bound to {name} in {path}, so it can't be taken off"),
            ));
        };
        let rewritten = bound::rewrite_constant(&text, binding, before.fields.get(field), value)
            .map_err(|unset| {
                let (code, why) = match unset {
                    Unset::Unclear(why) => (ErrorCode::BindingUnresolvable, why),
                    Unset::Changed(why) => (ErrorCode::StaleWorkingCopy, why),
                    Unset::NotPlain(why) => (ErrorCode::SchemaViolation, why),
                };
                Refusal::rejected(
                    code,
                    format!("{key}'s {field} is bound to {name}, but {path} {why}"),
                )
            })?;
        if let Some(rewritten) = rewritten {
            files.insert(path.clone(), rewritten.into_bytes());
        }
    }
    let mut writes = Vec::new();
    for (path, bytes) in files {
        let others = followers(ctx, &key, &path, &bytes)?;
        writes.push(Write::File { path, bytes });
        writes.extend(others);
    }
    Ok(writes)
}

/// `record` with its fields taken from its values file, when `slot` is
/// [`VALUES_SLOT`] and the file is now `bytes`: each member that names one
/// of its kind's fields. Why not, when the file isn't a JSON object or its
/// values don't fit the kind.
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
    taken.fields = bound::taken(&ctx.catalog, record, &members);
    ctx.fits(&taken)
        .map_err(|refusal| refusal.panel_error().message)?;
    record.fields = taken.fields;
    Ok(())
}
