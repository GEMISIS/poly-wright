//! The changes to one item: create, set a field or an asset, link and
//! unlink, delete, annotate, and mark as a duplicate.

use panel_spec::error::{ErrorCode, PanelError};
use panel_spec::path::ProjectPath;
use panel_spec::pointer;
use panel_spec::slice::{Actor, MutationKind, Region};
use panel_spec::suggest;
use serde_json::{Map, Value};

use super::super::commit::{Plan, Write};
use super::super::{OnDuplicate, Refusal, Relation};
use super::{Ctx, writes};
use crate::backend::is_record_id;
use crate::ids::ItemId;
use crate::item::{Annotation, ItemKey, ItemRecord, ItemRef, PartRef, Provenance, detect_mime};
use crate::kind::KindId;
use crate::kind::NAMING_FIELDS;
use crate::kind::contracts::files;
use crate::registry;

/// The longest id made from a name.
const MAX_NAMED_ID: usize = 48;

/// Create an item of `kind`, under the duplicate protocol.
pub(super) fn create(
    ctx: &Ctx<'_>,
    kind: &str,
    id: Option<&str>,
    fields: &Map<String, Value>,
) -> Result<Plan, Refusal> {
    let kind_id = creatable(ctx, kind)?;
    let id = match id {
        Some(id) => named_id(id)?,
        None => fresh_id(ctx, &kind_id, fields)?,
    };
    made(ctx, kind_id, id, fields)
}

/// The kind `kind` names, which must exist and be one this change may make
/// items of: a run's scope names the kinds it may.
pub(super) fn creatable(ctx: &Ctx<'_>, kind: &str) -> Result<KindId, Refusal> {
    let Some(def) = ctx.catalog.get(kind) else {
        let ids: Vec<String> = ctx
            .catalog
            .kinds()
            .iter()
            .map(|k| k.id.to_string())
            .collect();
        return Err(Refusal::Rejected(
            PanelError::new(
                ErrorCode::SchemaViolation,
                format!("there is no kind {kind:?}"),
            )
            .suggest(suggest::near_owned(kind, &ids)),
        ));
    };
    if let Some(scope) = ctx.envelope.and_then(|envelope| envelope.scope.as_ref())
        && !scope.create_kinds.contains(kind)
    {
        return Err(Refusal::Rejected(
            PanelError::new(
                ErrorCode::OutOfScope,
                format!("this run may not create {kind} items"),
            )
            .expected(format!("one of the kinds {:?}", scope.create_kinds))
            .actual(kind.to_owned()),
        ));
    }
    Ok(def.id.clone())
}

/// `id` as a new item's id, which must be safe as a file's name.
pub(super) fn named_id(id: &str) -> Result<ItemId, Refusal> {
    match is_record_id(id) {
        true => Ok(ItemId(id.to_owned())),
        false => Err(Refusal::rejected(
            ErrorCode::SchemaViolation,
            format!("{id:?} can't name an item: use ASCII letters, digits, \"-\" and \"_\""),
        )),
    }
}

/// Create the item `id` of `kind_id` with `fields`, under the duplicate
/// protocol.
fn made(
    ctx: &Ctx<'_>,
    kind_id: KindId,
    id: ItemId,
    fields: &Map<String, Value>,
) -> Result<Plan, Refusal> {
    let choice = ctx
        .envelope
        .map_or(OnDuplicate::Ask, |envelope| envelope.on_duplicate);
    let mut record = ItemRecord::new(kind_id.clone(), id);
    record.fields = fields.clone();
    record.created = Some(ctx.now);
    record.updated = Some(ctx.now);
    *record.provenance_mut() = made_by(ctx.actor);
    if ctx.backend.load_item(&record.key())?.is_some() {
        // A key merged away is its survivor's now.
        let taken = ctx.live(&record.key().to_string())?;
        return match choice {
            OnDuplicate::Reuse => Ok(reused(&taken)),
            _ => Err(Refusal::PossibleDuplicate {
                candidates: vec![registry::Candidate::same_key(&taken)],
            }),
        };
    }
    ctx.permits(&record, MutationKind::CreateItem)?;
    ctx.fits_written(None, &record)?;
    let existing = ctx.backend.load_all_items()?;
    let found = registry::duplicates_among(&record, &ctx.catalog, &existing);
    if let Some((best, _)) = found.first() {
        match choice {
            OnDuplicate::Ask => {
                let candidates = found.into_iter().map(|(_, c)| c).collect();
                return Err(Refusal::PossibleDuplicate { candidates });
            }
            OnDuplicate::Reuse => return Ok(reused(best)),
            OnDuplicate::Link { rel } => record.refs.push(ItemRef {
                name: rel.name().to_owned(),
                kind: best.kind.clone(),
                id: best.id.clone(),
            }),
            OnDuplicate::CreateAnyway => {
                let keys = found.iter().map(|(item, _)| item.key());
                record.provenance_mut().overrode.extend(keys);
            }
        }
    }
    let mut plan = writes(record.clone());
    plan.applied.created = Some(record.key().to_string());
    Ok(plan)
}

/// What a new item records about who made it.
pub(super) fn made_by(actor: &Actor) -> Provenance {
    let agent = match actor {
        Actor::Agent { id, .. } => Some(id.clone()),
        _ => None,
    };
    Provenance {
        agent,
        created_by: Some(actor.clone()),
        modified_by: Some(actor.clone()),
        ..Provenance::default()
    }
}

/// A plan that writes nothing and says it used `existing`.
fn reused(existing: &ItemRecord) -> Plan {
    let mut plan = Plan::default();
    plan.applied.reused = Some(existing.key().to_string());
    plan
}

/// An id for a new `kind` item: made from its name when it has one and
/// that is free, a generated one otherwise.
fn fresh_id(ctx: &Ctx<'_>, kind: &KindId, fields: &Map<String, Value>) -> Result<ItemId, Refusal> {
    let named = NAMING_FIELDS
        .iter()
        .find_map(|name| fields.get(*name).and_then(Value::as_str))
        .map(slug)
        .filter(|slug| !slug.is_empty());
    if let Some(slug) = named {
        let id = ItemId(slug);
        let key = crate::item::ItemKey {
            kind: kind.clone(),
            id: id.clone(),
        };
        if ctx.backend.load_item(&key)?.is_none() {
            return Ok(id);
        }
    }
    Ok(ItemId::generate())
}

/// `text` as an id: lowercase letters and digits, words joined by `-`.
pub(crate) fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let mut out: String = out
        .trim_end_matches('-')
        .chars()
        .take(MAX_NAMED_ID)
        .collect();
    while out.ends_with('-') {
        out.pop();
    }
    out
}

/// Set the field at `path` of `item` to `value`.
pub(super) fn set_field(
    ctx: &Ctx<'_>,
    item: &str,
    path: &str,
    value: &Value,
) -> Result<Plan, Refusal> {
    let before = ctx.changeable(item, MutationKind::SetField)?;
    let mut record = ctx.touched(&before);
    if path.is_empty() {
        let Value::Object(fields) = value else {
            return Err(Refusal::rejected(
                ErrorCode::SchemaViolation,
                "setting the whole of an item's fields takes an object",
            ));
        };
        record.fields = fields.clone();
    } else {
        let mut fields = Value::Object(record.fields);
        pointer::set_value(&mut fields, path, value.clone())
            .map_err(|message| Refusal::rejected(ErrorCode::SchemaViolation, message))?;
        record.fields = fields.as_object().cloned().unwrap_or_default();
    }
    ctx.fits_written(Some(&before), &record)?;
    let mut written = super::values::follow_fields(ctx, &before, &mut record)?;
    written.push(Write::Item(Box::new(record)));
    Ok(Plan::new(written))
}

/// Point `item`'s asset slot `slot` at the file `path`.
pub(super) fn set_asset(
    ctx: &Ctx<'_>,
    item: &str,
    slot: &str,
    path: &str,
) -> Result<Plan, Refusal> {
    let before = ctx.changeable(item, MutationKind::SetAsset)?;
    let kind = before.kind.as_str();
    let Some(def) = ctx.catalog.slot(kind, slot) else {
        let slots: Vec<String> = ctx
            .catalog
            .get(kind)
            .map(|k| k.parts.iter().map(|s| s.name.clone()).collect())
            .unwrap_or_default();
        return Err(Refusal::Rejected(
            PanelError::new(
                ErrorCode::SchemaViolation,
                format!("a {kind} has no asset slot {slot:?}"),
            )
            .suggest(suggest::near_owned(slot, &slots)),
        ));
    };
    let file = ProjectPath::new(path)
        .map_err(|message| Refusal::rejected(ErrorCode::AssetUnavailable, message))?;
    let bytes = match ctx.backend.project_root() {
        Some(root) => crate::working::inside(&root, &file)
            .map_err(|error| error.to_string())
            .and_then(|full| std::fs::read(full).map_err(|error| error.to_string()))
            .map_err(|error| {
                Refusal::rejected(
                    ErrorCode::AssetUnavailable,
                    format!("{path} can't be read: {error}"),
                )
            })?,
        None => Vec::new(),
    };
    let read = ctx.backend.project_root().is_some();
    let registry = ctx.registry()?;
    let mime = detect_mime(&bytes, file.file_name(), &registry);
    if !mime.matches_any(&def.accepts) {
        return Err(Refusal::Rejected(
            PanelError::new(
                ErrorCode::SchemaViolation,
                format!("{path} is {mime}, which {slot} does not take"),
            )
            .expected(def.accepts.join(", "))
            .actual(mime.to_string()),
        ));
    }
    // The file is held to the part's contract, measured, the one check
    // landing and a proposal's own check make: a store with no files to
    // read has nothing to measure.
    let load = |key: &ItemKey| ctx.backend.load_item(key).ok().flatten();
    let checked = read
        .then(|| {
            let file = (bytes.as_slice(), mime.as_str());
            files::check_file(&ctx.catalog, &before, slot, file, None, &load)
        })
        .flatten();
    if let Some(Err(errors)) = checked {
        let mut error = PanelError::new(
            ErrorCode::SchemaViolation,
            format!(
                "{path} breaks the contract of {item}'s {slot}:\n{}",
                panel_spec::contract::lines(&errors)
            ),
        );
        error.expected = errors.first().map(|first| first.expected.clone());
        error.actual = errors.first().map(|first| first.actual.clone());
        error.suggestions = errors
            .iter()
            .filter(|e| !e.fix.is_empty())
            .map(|e| e.fix.clone())
            .collect();
        return Err(Refusal::Rejected(error));
    }
    let part = PartRef::detect(slot, file, bytes, &registry);
    let mut record = ctx.touched(&before);
    record.parts.retain(|part| part.slot != slot);
    record.parts.push(part);
    ctx.fits(&record)?;
    Ok(writes(record))
}

/// Whether `kind` links through `link`: one of its refs, or a relation
/// every kind takes.
fn has_link(ctx: &Ctx<'_>, kind: &str, link: &str) -> Result<bool, Refusal> {
    if Relation::ALL.iter().any(|rel| rel.name() == link) {
        return Ok(true);
    }
    match ctx.catalog.reference(kind, link) {
        Some(_) => Ok(true),
        None => {
            let mut names: Vec<String> = ctx
                .catalog
                .get(kind)
                .map(|k| k.refs.iter().map(|r| r.name.clone()).collect())
                .unwrap_or_default();
            names.extend(Relation::ALL.iter().map(|rel| rel.name().to_owned()));
            Err(Refusal::Rejected(
                PanelError::new(
                    ErrorCode::SchemaViolation,
                    format!("a {kind} has no link {link:?}"),
                )
                .suggest(suggest::near_owned(link, &names)),
            ))
        }
    }
}

/// Link `from` to `to` through `link`. Linking what is linked already
/// changes nothing; a link that takes one item is replaced; an item the
/// link's `where` doesn't take is refused, with why.
pub(super) fn add_link(ctx: &Ctx<'_>, from: &str, link: &str, to: &str) -> Result<Plan, Refusal> {
    let before = ctx.changeable(from, MutationKind::AddLink)?;
    has_link(ctx, before.kind.as_str(), link)?;
    let record = ctx.live(to)?;
    let target = record.key();
    let linked = |r: &ItemRef| r.name == link && r.key() == target;
    if before.refs.iter().any(linked) {
        return Ok(Plan::default());
    }
    ctx.takes(before.kind.as_str(), link, &record)?;
    let single = ctx
        .catalog
        .reference(before.kind.as_str(), link)
        .is_some_and(|def| !def.many);
    let mut record = ctx.touched(&before);
    if single {
        record.refs.retain(|r| r.name != link);
    }
    record.refs.push(ItemRef {
        name: link.to_owned(),
        kind: target.kind,
        id: target.id,
    });
    ctx.fits(&record)?;
    Ok(writes(record))
}

/// Unlink `to` from `from`'s `link`. Unlinking what is not linked changes
/// nothing.
pub(super) fn remove_link(
    ctx: &Ctx<'_>,
    from: &str,
    link: &str,
    to: &str,
) -> Result<Plan, Refusal> {
    let before = ctx.changeable(from, MutationKind::RemoveLink)?;
    let target = ctx.key(to)?;
    let linked = |r: &ItemRef| r.name == link && r.key() == target;
    if !before.refs.iter().any(linked) {
        return Ok(Plan::default());
    }
    let mut record = ctx.touched(&before);
    record.refs.retain(|r| !linked(r));
    Ok(writes(record))
}

/// Delete `item`'s record; its files stay.
pub(super) fn delete(ctx: &Ctx<'_>, item: &str) -> Result<Plan, Refusal> {
    let before = ctx.changeable(item, MutationKind::DeleteItem)?;
    Ok(Plan::new(vec![Write::RemoveItem(before.key())]))
}

/// Attach `note` to `item`, about `region` when given.
pub(super) fn annotate(
    ctx: &Ctx<'_>,
    item: &str,
    note: &str,
    region: Option<&Region>,
) -> Result<Plan, Refusal> {
    let before = ctx.changeable(item, MutationKind::Annotate)?;
    let mut record = ctx.touched(&before);
    record.annotations.push(Annotation {
        note: note.to_owned(),
        region: region.cloned(),
        by: ctx.actor.clone(),
        at: ctx.now,
    });
    Ok(writes(record))
}

/// Record that `item` duplicates `of`.
pub(super) fn mark_duplicate(ctx: &Ctx<'_>, item: &str, of: &str) -> Result<Plan, Refusal> {
    let before = ctx.changeable(item, MutationKind::MarkDuplicate)?;
    let original = ctx.live(of)?.key();
    if original == before.key() {
        return Err(Refusal::rejected(
            ErrorCode::SchemaViolation,
            "an item can't be a duplicate of itself",
        ));
    }
    let mut record = ctx.touched(&before);
    record.provenance_mut().duplicate_of = Some(original);
    Ok(writes(record))
}
