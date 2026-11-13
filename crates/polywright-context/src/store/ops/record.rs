//! Saving a whole record at once, for in-process writers that hold one.
//! It is checked like any change and logged as the changes it makes: the
//! fields it sets, the files it points slots at, the links it adds and
//! removes, the constants it binds elsewhere or unbinds.

use panel_spec::slice::{Mutation, MutationKind};
use serde_json::Value;

use super::super::Refusal;
use super::super::commit::Plan;
use super::{Ctx, writes};
use crate::item::{ItemRecord, ItemRef};

/// The mutation `record`'s save is logged as, and its plan.
pub(super) fn plan(
    ctx: &Ctx<'_>,
    record: ItemRecord,
    base_version: Option<u64>,
) -> Result<(Mutation, Plan), Refusal> {
    let key = record.key();
    let before = ctx.backend.load_item(&key)?;
    let current = before.as_ref().map_or(0, |b| b.version);
    if let Some(base) = base_version
        && base != current
    {
        return Err(Refusal::Held {
            item: key.to_string(),
            base,
            current,
        });
    }
    let mut record = record;
    match &before {
        Some(before) => {
            ctx.permits(before, MutationKind::SetField)?;
            record.version = before.version + 1;
            record.created = before.created.or(record.created).or(Some(ctx.now));
            let made_by = before
                .provenance
                .as_ref()
                .and_then(|p| p.created_by.clone());
            let provenance = record.provenance_mut();
            provenance.created_by = made_by.or_else(|| provenance.created_by.clone());
        }
        None => {
            ctx.permits(&record, MutationKind::CreateItem)?;
            record.version = crate::item::FIRST_VERSION;
            record.created = record.created.or(Some(ctx.now));
            let provenance = record.provenance_mut();
            provenance.created_by = provenance.created_by.clone().or(Some(ctx.actor.clone()));
        }
    }
    // A writer that stamped the change itself (with its own clock) keeps
    // its stamp; one that left none, or an older one, gets the time now.
    let last = before.as_ref().and_then(|b| b.updated);
    if record.updated.is_none() || record.updated < last {
        record.updated = Some(ctx.now);
    }
    record.provenance_mut().modified_by = Some(ctx.actor.clone());
    // A new link to a merged-away item links its survivor.
    let old = before.as_ref().map(|b| b.refs.clone()).unwrap_or_default();
    let mut refs: Vec<ItemRef> = Vec::new();
    for mut link in std::mem::take(&mut record.refs) {
        if !old.contains(&link)
            && let Some(target) = ctx.backend.load_item(&link.key())?
            && target.tombstone.is_some()
        {
            let live = ctx.live(&link.key().to_string())?.key();
            (link.kind, link.id) = (live.kind, live.id);
        }
        if !refs.contains(&link) {
            refs.push(link);
        }
    }
    // A whole record is a fact (a file read back, a landing, a derived
    // item): a link its ref's `where` doesn't take is kept, and reported
    // like any held misfit, never a reason to lose the record.
    record.refs = refs;
    ctx.fits(&record)?;
    let follow = match &before {
        Some(before) => super::values::follow_fields(ctx, before, &mut record)?,
        None => Vec::new(),
    };
    let effects = effects(before.as_ref(), &record);
    let mutation = match (&before, effects.first()) {
        (None, _) => Mutation::CreateItem {
            kind: record.kind.to_string(),
            id: Some(record.id.0.clone()),
            fields: record.fields.clone(),
        },
        (Some(_), Some(first)) => first.clone(),
        (Some(_), None) => Mutation::SetField {
            item: key.to_string(),
            path: String::new(),
            value: Value::Object(record.fields.clone()),
        },
    };
    let mut plan = writes(record);
    plan.writes.splice(0..0, follow);
    if before.is_none() {
        plan.applied.created = Some(key.to_string());
    }
    plan.effects = effects;
    Ok((mutation, plan))
}

/// The changes from `before` (nothing, for a new item) to `after`, in
/// order: fields set, slots pointed at files, links added and removed,
/// constant bindings moved or dropped.
pub fn effects(before: Option<&ItemRecord>, after: &ItemRecord) -> Vec<Mutation> {
    let item = after.key().to_string();
    let empty = ItemRecord::new(after.kind.clone(), after.id.clone());
    let before = before.unwrap_or(&empty);
    let mut out = Vec::new();
    let names = before.fields.keys().chain(after.fields.keys());
    let mut seen: Vec<&String> = Vec::new();
    for name in names {
        if seen.contains(&name) {
            continue;
        }
        seen.push(name);
        let (old, new) = (before.fields.get(name), after.fields.get(name));
        if old != new {
            out.push(Mutation::SetField {
                item: item.clone(),
                path: panel_spec::pointer::push("", name),
                value: new.cloned().unwrap_or(Value::Null),
            });
        }
    }
    for part in after.parts.iter().filter(|p| !before.parts.contains(p)) {
        out.push(Mutation::SetAsset {
            item: item.clone(),
            slot: part.slot.clone(),
            path: part.path.to_string(),
        });
    }
    for link in after.refs.iter().filter(|r| !before.refs.contains(r)) {
        out.push(Mutation::AddLink {
            from: item.clone(),
            link: link.name.clone(),
            to: link.key().to_string(),
        });
    }
    for link in before.refs.iter().filter(|r| !after.refs.contains(r)) {
        out.push(Mutation::RemoveLink {
            from: item.clone(),
            link: link.name.clone(),
            to: link.key().to_string(),
        });
    }
    // A field's constant bound elsewhere, or no longer bound.
    for old in &before.constants {
        let now = after
            .constants
            .iter()
            .find(|binding| binding.field == old.field && binding.name == old.name);
        if now != Some(old) {
            out.push(Mutation::Rebind {
                item: item.clone(),
                field: old.field.clone(),
                name: old.name.clone(),
                path: now.map(|binding| binding.path.to_string()),
            });
        }
    }
    out
}
