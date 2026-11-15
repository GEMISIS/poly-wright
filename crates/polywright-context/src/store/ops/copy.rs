//! Copying an item ([`Mutation::CopyItem`]): into a new item, or onto one
//! that is there, of its own kind or another.
//!
//! It is the one copy every surface makes: a panel's Duplicate button
//! (`ctl.copy`), the Project Agent's `copy_item`, and a run's
//! `propose_copy`. What is carried, and what is not:
//!
//! - **Fields** the target's kind names, whose value fits it. A field that
//!   is one of a part's spec values (its frame size, its states) goes with
//!   that part, to the field the target's kind keeps it in.
//! - **Parts**, each file written again as the target's own, where the
//!   target's kind lays it out: the copy never shares a file with the item
//!   copied, so changing one leaves the other alone. An animated part's
//!   index is rewritten to name its files as they are called now. A slot
//!   the target has no like of, one that takes another type or holds to
//!   another contract, and one with edits not saved yet are left out.
//! - **Links** the target's kind has, to items they take.
//! - Never the values file (a new item gets one of its own, when the item
//!   copied has one, written from the copy's fields) nor the constants in
//!   code its fields are bound to: two items never drive one constant.
//!
//! Whatever is left out is said in the answer ([`Copied::skipped`]) with
//! why, and never guessed at; only what the asker wrote themselves (`set`,
//! an id, a target) can refuse the copy. A new item is called after the
//! one copied (`Red Slime copy`, id `red-slime-copy`), records it as what
//! it was made from, and is linked to nothing for it. The duplicate check
//! is not run: a copy is meant to be one.
//!
//! ```mermaid
//! flowchart LR
//!   from["the item copied (only read)"] --> carry["what the target's kind takes"]
//!   carry --> new["a new item: its own name, id and files"]
//!   carry --> onto["an item that is there: the carried fields, parts and links replaced"]
//!   from -.->|"what it does not take"| skipped["said in the answer, with why"]
//! ```
//!
//! [`Mutation::CopyItem`]: panel_spec::slice::Mutation::CopyItem

use panel_spec::error::ErrorCode;
use panel_spec::path::ProjectPath;
use panel_spec::slice::{CopyMap, MutationKind};
use serde_json::{Map, Value};

use super::super::commit::{Plan, Write};
use super::super::{Copied, CopyPart, Refusal, Skipped};
use super::{Ctx, items, values};
use crate::bound::{self, VALUES_SLOT};
use crate::fresh;
use crate::ids::ItemId;
use crate::item::{ItemRecord, ItemRef, PartRef, RELATIONS};
use crate::kind::animation::files::{index_part, moved_beside, renamed};
use crate::kind::contracts::held::Via;
use crate::kind::contracts::{item_params, spec_field};
use crate::kind::{DEFAULT_LAYOUT_FILE, FILE, Layout, NAMING_FIELDS};

/// A copy, as asked for.
pub(super) struct Ask<'a> {
    /// The item copied.
    pub from: &'a str,
    /// The item copied onto, when it is not a new one.
    pub onto: Option<&'a str>,
    /// The new item's kind, when it is not the copied item's.
    pub kind: Option<&'a str>,
    /// The new item's id, when the asker chose it.
    pub id: Option<&'a str>,
    /// The fields to carry.
    pub fields: Option<&'a [String]>,
    /// The parts to carry.
    pub parts: Option<&'a [String]>,
    /// The links to carry.
    pub links: Option<&'a [String]>,
    /// What each is called on the target.
    pub map: &'a CopyMap,
    /// Field values written on top.
    pub set: &'a Map<String, Value>,
}

impl Ask<'_> {
    /// Whether `name` is to be carried, by `list`, the list of its sort:
    /// named there (or `"*"` is), or no list is given at all.
    fn wants(&self, list: Option<&[String]>, name: &str) -> bool {
        match list {
            Some(named) => named.iter().any(|one| one == name || one == "*"),
            None => self.fields.is_none() && self.parts.is_none() && self.links.is_none(),
        }
    }
}

/// The names in `list` that `has` says the item copied lacks, each left
/// out as a `what` with why.
fn absent(
    list: Option<&[String]>,
    what: CopyPart,
    from: &ItemRecord,
    has: impl Fn(&str) -> bool,
) -> Vec<Skipped> {
    let named = list.into_iter().flatten();
    named
        .filter(|name| *name != "*" && !has(name))
        .map(|name| Skipped {
            what,
            name: name.clone(),
            why: format!("{} has no {} {name:?}", from.key(), what.word()),
        })
        .collect()
}

/// The files a part's copy writes: where, and what.
type Files = Vec<(ProjectPath, Vec<u8>)>;

/// Why a part's files can't be placed.
struct Unplaced {
    /// Why, in words.
    why: String,
    /// Whether a file is in the way: another id may have room.
    crowded: bool,
}

/// Where the copied parts' files go for one target.
#[derive(Default)]
struct Placed {
    /// Each part carried: the target's slot, and its files.
    slots: Vec<(String, Files)>,
    /// Where a new item's values file goes, when it gets one.
    values: Option<ProjectPath>,
    /// The parts left out.
    skipped: Vec<Skipped>,
    /// Whether a file was in the way of one.
    crowded: bool,
}

/// `name` in `list`, once.
fn note(list: &mut Vec<String>, name: &str) {
    if !list.iter().any(|known| known == name) {
        list.push(name.to_owned());
    }
}

/// That nothing is at `path`, so a copy's file can go there. A file
/// there is in the way (another id may have room); a path that can't be
/// looked at is not: no other id's would be either.
fn room(ctx: &Ctx<'_>, path: &ProjectPath) -> Result<(), Unplaced> {
    match ctx.backend.read_file(path) {
        Ok(None) => Ok(()),
        Ok(Some(_)) => Err(Unplaced {
            why: format!("a file is already at {path}"),
            crowded: true,
        }),
        Err(error) => Err(Unplaced {
            why: format!("{path} can't be looked at: {error}"),
            crowded: false,
        }),
    }
}

/// A refusal of what the asker wrote.
fn refused(message: impl Into<String>) -> Refusal {
    Refusal::rejected(ErrorCode::SchemaViolation, message.into())
}

/// Copy as `ask` says.
pub(super) fn copy(ctx: &Ctx<'_>, ask: &Ask<'_>) -> Result<Plan, Refusal> {
    let source = ctx.live(ask.from)?;
    if source.kind.as_str() == FILE || ask.kind == Some(FILE) {
        return Err(refused(
            "a project file is no item to copy: copy the file itself",
        ));
    }
    let (before, mut record, placed) = match ask.onto {
        Some(onto) => {
            let before = onto_target(ctx, ask, &source, onto)?;
            let placed = place(ctx, ask, &source, &before, false);
            let record = ctx.touched(&before);
            (Some(before), record, placed)
        }
        None => {
            let (record, placed) = new_target(ctx, ask, &source)?;
            (None, record, placed)
        }
    };
    let all = ctx.backend.load_all_items()?;
    let mut report = Copied {
        from: source.key().to_string(),
        to: record.key().to_string(),
        skipped: placed.skipped,
        ..Copied::default()
    };
    carry_fields(
        ctx,
        ask,
        &source,
        before.is_some(),
        &mut record,
        &mut report,
    );
    carry_links(ctx, ask, &source, &mut record, &mut report);
    match &before {
        Some(before) => keep_held(ctx, before, &mut record, &mut report),
        None => own_fields(ctx, &all, &mut record),
    }
    for (name, value) in ask.set {
        record.fields.insert(name.clone(), value.clone());
        note(&mut report.fields, name);
    }
    let mut writes = carry_parts(ctx, &all, placed.slots, &mut record, &mut report)?;
    writes.extend(match &before {
        Some(before) => values::follow_fields(ctx, before, &mut record)?,
        None => values_file(ctx, &source, placed.values, &mut record, &mut report)?,
    });
    let from = source.key();
    let provenance = record.provenance_mut();
    if !provenance.from.contains(&from) {
        provenance.from.push(from);
    }
    if before.is_none() {
        ctx.permits(&record, MutationKind::CreateItem)?;
    }
    ctx.fits_written(before.as_ref(), &record)?;
    // A copy onto an item that carried nothing writes nothing.
    let carried = !(report.fields.is_empty() && report.parts.is_empty() && report.links.is_empty());
    let created = before.is_none().then(|| record.key().to_string());
    let mut plan = Plan::default();
    if created.is_some() || carried {
        writes.push(Write::Item(Box::new(record)));
        plan.writes = writes;
    }
    plan.applied.created = created;
    plan.applied.copied = Some(Box::new(report));
    Ok(plan)
}

/// The item `onto` names, which `ask` copies `source` onto: one that may
/// be changed, and not `source` itself.
fn onto_target(
    ctx: &Ctx<'_>,
    ask: &Ask<'_>,
    source: &ItemRecord,
    onto: &str,
) -> Result<ItemRecord, Refusal> {
    if ask.kind.is_some() || ask.id.is_some() {
        return Err(refused(
            "a copy onto an item takes no kind or id: those are a new item's",
        ));
    }
    let before = ctx.changeable(onto, MutationKind::CopyItem)?;
    match before.key() == source.key() {
        true => Err(refused(format!(
            "{onto} can't be copied onto itself: leave `onto` out to make a new item like it"
        ))),
        false => Ok(before),
    }
}

/// The new item `ask` copies `source` into, with nothing carried yet, and
/// where its parts' files go. Its id is the one asked for, which must be
/// free; else `<id>-copy`, `<id>-copy-2` and on, the first that no item
/// has and whose files nothing is in the way of (an item deleted leaves
/// its files).
fn new_target(
    ctx: &Ctx<'_>,
    ask: &Ask<'_>,
    source: &ItemRecord,
) -> Result<(ItemRecord, Placed), Refusal> {
    let kind = items::creatable(ctx, ask.kind.unwrap_or(source.kind.as_str()))?;
    let mut n = 1;
    loop {
        let id = match (ask.id, n) {
            (Some(id), _) => items::named_id(id)?,
            (None, 1) => ItemId(format!("{}-copy", source.id.0)),
            (None, n) => ItemId(format!("{}-copy-{n}", source.id.0)),
        };
        let mut record = ItemRecord::new(kind.clone(), id);
        record.created = Some(ctx.now);
        record.updated = Some(ctx.now);
        *record.provenance_mut() = items::made_by(ctx.actor);
        let taken = ctx.backend.load_item(&record.key())?.is_some();
        let placed = place(ctx, ask, source, &record, true);
        match (taken, ask.id) {
            (true, Some(id)) => {
                return Err(refused(format!("{kind}/{id} is taken: give another id")));
            }
            (false, Some(_)) => return Ok((record, placed)),
            (false, None) if !placed.crowded => return Ok((record, placed)),
            _ => n += 1,
        }
    }
}

/// Where the files of each of `source`'s parts that `ask` carries go for
/// `target`, a `new` item or one that is there; a part that can't go is
/// left out, with why.
fn place(
    ctx: &Ctx<'_>,
    ask: &Ask<'_>,
    source: &ItemRecord,
    target: &ItemRecord,
    new: bool,
) -> Placed {
    let mut placed = Placed::default();
    let mut slots: Vec<&str> = Vec::new();
    for part in source.parts.iter().filter(|part| part.slot != VALUES_SLOT) {
        if !slots.contains(&part.slot.as_str()) {
            slots.push(&part.slot);
        }
    }
    for slot in &slots {
        if !ask.wants(ask.parts, slot) {
            continue;
        }
        let to = ask.map.parts.get(*slot).map_or(*slot, String::as_str);
        match place_slot(ctx, source, slot, target, to) {
            Ok(files) => placed.slots.push((to.to_owned(), files)),
            Err(unplaced) => {
                placed.crowded |= unplaced.crowded;
                placed.skipped.push(Skipped {
                    what: CopyPart::Part,
                    name: (*slot).to_owned(),
                    why: unplaced.why,
                });
            }
        }
    }
    let has = |name: &str| slots.contains(&name);
    placed
        .skipped
        .extend(absent(ask.parts, CopyPart::Part, source, has));
    if new && source.parts.iter().any(|part| part.slot == VALUES_SLOT) {
        let path = bound::values_path(target.kind.as_str(), &target.id.0);
        let path = ProjectPath::new(&path).expect("a kind's id and an item's make a path");
        match room(ctx, &path) {
            Ok(()) => placed.values = Some(path),
            Err(unplaced) => {
                placed.crowded |= unplaced.crowded;
                placed.skipped.push(Skipped {
                    what: CopyPart::Part,
                    name: VALUES_SLOT.to_owned(),
                    why: format!("{}, where its values file goes", unplaced.why),
                });
            }
        }
    }
    placed
}

/// The files `source`'s part in `slot` writes as `target`'s part in `to`,
/// each where `target`'s kind lays it out, or why it can't be its part.
fn place_slot(
    ctx: &Ctx<'_>,
    source: &ItemRecord,
    slot: &str,
    target: &ItemRecord,
    to: &str,
) -> Result<Files, Unplaced> {
    let kind = target.kind.as_str();
    let no = |why: String| Unplaced {
        why,
        crowded: false,
    };
    if to == VALUES_SLOT {
        return Err(no(
            "an item's values file is its own, never another's part".to_owned()
        ));
    }
    let Some(def) = ctx.catalog.slot(kind, to) else {
        return Err(no(format!("a {kind} has no part {to:?}")));
    };
    let parts: Vec<&PartRef> = source.parts.iter().filter(|p| p.slot == slot).collect();
    let unfit = parts
        .iter()
        .find(|part| !part.blob.mime_type.matches_any(&def.accepts));
    if let Some(part) = unfit {
        let (path, mime) = (&part.path, &part.blob.mime_type);
        return Err(no(format!(
            "{path} is {mime}, which a {kind}'s {to} does not take"
        )));
    }
    let held_to = ctx
        .catalog
        .slot(source.kind.as_str(), slot)
        .and_then(|def| def.contract);
    if let Some(contract) = def.contract.filter(|contract| Some(*contract) != held_to) {
        return Err(no(format!(
            "a {kind}'s {to} holds to {contract}, which {}'s {slot} is not held to",
            source.key()
        )));
    }
    if parts.len() > 1 && !def.many && def.animation().is_none() {
        return Err(no(format!(
            "it holds {} files, and a {kind}'s {to} takes one",
            parts.len()
        )));
    }
    if matches!(ctx.backend.load_working(&target.key(), to), Ok(Some(_))) {
        return Err(no(format!(
            "{}'s {to} has edits not saved yet: save or discard them first",
            target.key()
        )));
    }
    let layout = ctx
        .catalog
        .get(kind)
        .and_then(|def| def.layout.clone())
        .unwrap_or_else(|| Layout::new(kind, DEFAULT_LAYOUT_FILE));
    let id = target.id.0.as_str();
    let ext = |path: &ProjectPath| {
        let name = path.file_name();
        name.rsplit_once('.').map_or("", |(_, ext)| ext).to_owned()
    };
    // An animated part's files are named after its index, so they move
    // with it; any other part's files go where the layout numbers them.
    let animated = ctx
        .catalog
        .slot(source.kind.as_str(), slot)
        .is_some_and(|def| def.animation().is_some());
    let index = index_part(source, slot)
        .filter(|_| animated)
        .and_then(|index| {
            let new = layout.path_for(id, to, 1, &ext(&index.path)).ok();
            new.map(|new| (&index.path, new))
        });
    let mut files = Files::new();
    for (part, n) in parts.iter().zip(1..) {
        let Ok(Some(bytes)) = ctx.backend.read_file(&part.path) else {
            return Err(no(format!("{} is not there", part.path)));
        };
        let (path, bytes) = match &index {
            Some((old, new)) if **old == part.path => {
                let moved = renamed(&bytes, old, new);
                (Ok(new.clone()), moved.unwrap_or(bytes))
            }
            Some((old, new)) => (ProjectPath::new(&moved_beside(old, new, &part.path)), bytes),
            None => (layout.path_for(id, to, n, &ext(&part.path)), bytes),
        };
        let path = path.map_err(no)?;
        let own = target.parts.iter().any(|p| p.slot == to && p.path == path);
        if !own {
            room(ctx, &path)?;
        }
        files.push((path, bytes));
    }
    Ok(files)
}

/// Why `kind` doesn't take `value` as its field `to`, beside `fields`;
/// `None` when it does.
fn misfit(
    ctx: &Ctx<'_>,
    kind: &str,
    fields: &Map<String, Value>,
    to: &str,
    value: &Value,
) -> Option<String> {
    let mut trial = fields.clone();
    trial.insert(to.to_owned(), value.clone());
    let at = panel_spec::pointer::push("", to);
    let under = format!("{at}/");
    ctx.catalog
        .field_errors(kind, &Value::Object(trial))
        .into_iter()
        .find(|error| error.pointer == at || error.pointer.starts_with(&under))
        .map(|error| format!("a {kind}'s {to} {}", error.message))
}

/// Carry `source`'s fields that `ask` names onto `record`, each one its
/// kind names and takes; the rest is left out in `report`. A field that
/// is a part's spec value goes when its part does, to the field
/// `record`'s kind keeps that value in. An item copied `onto` keeps what
/// it is called, unless `ask` names that field.
fn carry_fields(
    ctx: &Ctx<'_>,
    ask: &Ask<'_>,
    source: &ItemRecord,
    onto: bool,
    record: &mut ItemRecord,
    report: &mut Copied,
) {
    let kind = record.kind.to_string();
    let target = ctx.catalog.get(&kind);
    let names = ctx.catalog.field_names(&kind);
    // The source's fields that are its parts' spec values, each with its
    // slot and the spec's parameter.
    let specs: Vec<(String, &str, String)> = ctx
        .catalog
        .get(source.kind.as_str())
        .into_iter()
        .flat_map(|def| {
            def.parts.iter().flat_map(move |slot| {
                item_params(slot).into_iter().map(move |param| {
                    (
                        spec_field(def, &slot.name, &param),
                        slot.name.as_str(),
                        param,
                    )
                })
            })
        })
        .collect();
    let listed = |name: &str| {
        ask.fields
            .is_some_and(|list| list.iter().any(|n| n == name))
    };
    for (name, value) in &source.fields {
        let spec = specs.iter().find(|(field, ..)| field == name);
        let with_part = spec.is_some_and(|(_, slot, _)| ask.wants(ask.parts, slot));
        if !(ask.wants(ask.fields, name) || with_part) {
            continue;
        }
        let renamed = ask.map.fields.get(name).cloned();
        let to = renamed.unwrap_or_else(|| {
            let moved = spec.zip(target).and_then(|((_, slot, param), def)| {
                let slot = ask.map.parts.get(*slot).map_or(*slot, String::as_str);
                let has = def.parts.iter().any(|part| part.name == slot);
                has.then(|| spec_field(def, slot, param))
            });
            moved.unwrap_or_else(|| name.clone())
        });
        let why = if onto && NAMING_FIELDS.contains(&to.as_str()) && !listed(name) {
            Some(format!(
                "{} keeps what it is called: name {name:?} in `fields` to copy it too",
                record.key()
            ))
        } else if names.as_ref().is_some_and(|names| !names.contains(&to)) {
            Some(format!("a {kind} has no field {to:?}"))
        } else {
            misfit(ctx, &kind, &record.fields, &to, value)
        };
        match why {
            Some(why) => report.skipped.push(Skipped {
                what: CopyPart::Field,
                name: name.clone(),
                why,
            }),
            None => {
                record.fields.insert(to.clone(), value.clone());
                note(&mut report.fields, &to);
            }
        }
    }
    let has = |name: &str| source.fields.contains_key(name);
    report
        .skipped
        .extend(absent(ask.fields, CopyPart::Field, source, has));
}

/// Why `kind`'s link `to` doesn't take the item `link` points at, `full`
/// when it takes one item and has it; `None` when it does.
fn link_misfit(ctx: &Ctx<'_>, kind: &str, to: &str, link: &ItemRef, full: bool) -> Option<String> {
    let key = link.key();
    if full {
        return Some(format!(
            "a {kind}'s {to} takes one item, so {key} is left out"
        ));
    }
    let Ok(Some(linked)) = ctx.backend.load_item(&key) else {
        return Some(format!("{key} is not there"));
    };
    let want = ctx
        .catalog
        .reference(kind, to)
        .and_then(|def| def.kind.as_ref())
        .filter(|want| !ctx.catalog.is_a(link.kind.as_str(), want.as_str()));
    match want {
        Some(want) => Some(format!(
            "a {kind}'s {to} links to a {want}, not a {}",
            link.kind
        )),
        None => ctx.catalog.misfit(kind, to, &linked),
    }
}

/// Carry `source`'s links that `ask` names onto `record`, each through a
/// link its kind has, to the items that link takes: they replace what
/// `record` linked there. The rest is left out in `report`.
fn carry_links(
    ctx: &Ctx<'_>,
    ask: &Ask<'_>,
    source: &ItemRecord,
    record: &mut ItemRecord,
    report: &mut Copied,
) {
    let kind = record.kind.to_string();
    let mut names: Vec<&str> = Vec::new();
    for link in &source.refs {
        if !names.contains(&link.name.as_str()) {
            names.push(&link.name);
        }
    }
    for name in &names {
        if !ask.wants(ask.links, name) {
            continue;
        }
        let to = ask.map.links.get(*name).map_or(*name, String::as_str);
        let def = ctx.catalog.reference(&kind, to);
        let single = def.is_some_and(|def| !def.many);
        let mut carried: Vec<ItemRef> = Vec::new();
        let mut whys: Vec<String> = Vec::new();
        if def.is_none() && !RELATIONS.contains(&to) {
            whys.push(format!("a {kind} has no link {to:?}"));
        } else {
            for link in source.refs.iter().filter(|link| link.name == *name) {
                let full = single && !carried.is_empty();
                match link_misfit(ctx, &kind, to, link, full) {
                    Some(why) => whys.push(why),
                    None => carried.push(ItemRef {
                        name: to.to_owned(),
                        kind: link.kind.clone(),
                        id: link.id.clone(),
                    }),
                }
            }
        }
        if !carried.is_empty() {
            record.refs.retain(|link| link.name != to);
            record.refs.extend(carried);
            note(&mut report.links, to);
        }
        report.skipped.extend(whys.into_iter().map(|why| Skipped {
            what: CopyPart::Link,
            name: (*name).to_owned(),
            why,
        }));
    }
    let has = |name: &str| names.contains(&name);
    report
        .skipped
        .extend(absent(ask.links, CopyPart::Link, source, has));
}

/// Put back on `record` what a run's copy onto `before`, an item it did
/// not make, would move that the item's parts are held to
/// ([`Ctx::moves`]): those are the asker's to change, so they are left
/// out in `report` and the rest of the copy stands.
fn keep_held(ctx: &Ctx<'_>, before: &ItemRecord, record: &mut ItemRecord, report: &mut Copied) {
    for moved in ctx.moves(before, record) {
        let (what, name) = match &moved.via {
            Via::Field(name) => {
                match before.fields.get(name) {
                    Some(value) => record.fields.insert(name.clone(), value.clone()),
                    None => record.fields.remove(name),
                };
                report.fields.retain(|field| field != name);
                (CopyPart::Field, name)
            }
            Via::Link(name) => {
                record.refs.retain(|link| link.name != *name);
                let held = before.refs.iter().filter(|link| link.name == *name);
                record.refs.extend(held.cloned());
                report.links.retain(|link| link != name);
                (CopyPart::Link, name)
            }
        };
        report.skipped.push(Skipped {
            what,
            name: name.clone(),
            why: format!(
                "{}'s {} is held to it, which is the asker's to change, not a run's",
                before.key(),
                moved.slot
            ),
        });
    }
}

/// Make `record`, a new item, its own among its kind's items in `all`,
/// the project's: what it is called, and each number that orders them
/// ([`fresh::copy_fields`]).
fn own_fields(ctx: &Ctx<'_>, all: &[ItemRecord], record: &mut ItemRecord) {
    let others: Vec<&Map<String, Value>> = all
        .iter()
        .filter(|other| other.kind == record.kind && other.tombstone.is_none())
        .map(|other| &other.fields)
        .collect();
    let schema = ctx
        .catalog
        .get(record.kind.as_str())
        .and_then(|def| def.fields.clone())
        .unwrap_or_default();
    fresh::copy_fields(&schema, &mut record.fields, &others);
}

/// Make `slots`, each a slot and its files, `record`'s parts: the files
/// to write, and those of the parts they replace to remove, unless
/// another item in `all`, the project's, holds one. Each is noted in
/// `report`.
fn carry_parts(
    ctx: &Ctx<'_>,
    all: &[ItemRecord],
    slots: Vec<(String, Files)>,
    record: &mut ItemRecord,
    report: &mut Copied,
) -> Result<Vec<Write>, Refusal> {
    let registry = ctx.registry()?;
    let mut writes = Vec::new();
    let mut replaced: Vec<ProjectPath> = Vec::new();
    for (to, files) in slots {
        let old = record.parts.iter().filter(|part| part.slot == to);
        replaced.extend(old.map(|part| part.path.clone()));
        record.parts.retain(|part| part.slot != to);
        for (path, bytes) in files {
            let part = PartRef::detect(&to, path.clone(), bytes.clone(), &registry);
            record.parts.push(part);
            writes.push(Write::File { path, bytes });
        }
        note(&mut report.parts, &to);
    }
    replaced.retain(|path| !record.parts.iter().any(|part| part.path == *path));
    let key = record.key();
    let shared = |path: &ProjectPath| {
        let holds = |other: &ItemRecord| other.parts.iter().any(|part| part.path == *path);
        all.iter().any(|other| other.key() != key && holds(other))
    };
    let gone = replaced.into_iter().filter(|path| !shared(path));
    writes.extend(gone.map(Write::RemoveFile));
    Ok(writes)
}

/// Give `record`, a new item, a values file of its own at `path`, when
/// `source` has one: the members `source`'s file keeps, at `record`'s
/// values. Left out in `report` when `source`'s can't be read as one.
fn values_file(
    ctx: &Ctx<'_>,
    source: &ItemRecord,
    path: Option<ProjectPath>,
    record: &mut ItemRecord,
    report: &mut Copied,
) -> Result<Vec<Write>, Refusal> {
    let held = source.parts.iter().find(|part| part.slot == VALUES_SLOT);
    let Some((path, held)) = path.zip(held) else {
        return Ok(Vec::new());
    };
    let read = ctx.backend.read_file(&held.path).ok().flatten();
    let Some(Ok(members)) = read.map(|bytes| bound::values_of(&bytes)) else {
        report.skipped.push(Skipped {
            what: CopyPart::Part,
            name: VALUES_SLOT.to_owned(),
            why: format!("{} can't be read as a values file", held.path),
        });
        return Ok(Vec::new());
    };
    let own: Map<String, Value> = members
        .keys()
        .filter_map(|name| Some((name.clone(), record.fields.get(name)?.clone())))
        .collect();
    let mut bytes = serde_json::to_vec_pretty(&own).unwrap_or_default();
    bytes.push(b'\n');
    let part = PartRef::detect(VALUES_SLOT, path.clone(), bytes.clone(), &ctx.registry()?);
    record.parts.push(part);
    Ok(vec![Write::File { path, bytes }])
}

#[cfg(test)]
mod tests;
