//! Binding queries: a panel-spec [`Binding`], with the panel's selections,
//! resolved to the [`ModelSlice`] its view renders
//! ([`Store::resolve`]); and which bindings a change touches
//! ([`Subscriptions`]), so only those are resolved again.
//!
//! | Source | Resolves to |
//! |---|---|
//! | `item` | the item (following a tombstone to its survivor), or one of its files with `asset` |
//! | `items` | every live item of a kind (or one extending it) whose fields equal the filter's and whose links point at the items it names by selection (`{beat: $beat}`), read kind by kind |
//! | `linked` | the items `from` links through `link`; when its kind has no such link, the items linking to it through one of that name |
//! | `field` | one field's value |
//! | `log` | mutation log entries, newest first |
//! | `selection` | the items a selection holds |
//!
//! Transform steps run only through [`Store::resolve_with`] (see
//! [`crate::transforms`]); [`Store::resolve`] leaves a binding with any
//! pending ([`ModelSlice::Pending`]).

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::Path;

use panel_spec::binding::{Binding, ItemRef, LogFilter, Source};
use panel_spec::error::{ErrorCode, PanelError};
use panel_spec::slice::{ModelSlice, PartStatus, SliceItem, SlicePart, SliceSpec, ViewState};
use serde_json::Value;

use crate::bus::Changed;
use crate::item::{ItemKey, ItemRecord, PartStatus as FileStatus};
use crate::kind::contracts::files::Lookup;
use crate::kind::contracts::findings::{self, Files};
use crate::kind::{ItemFilter, KindCatalog};
use crate::measure::kept::Kept;
use panel_spec::address::{head_limit, is_inline_json, is_text};

use crate::log::LogQuery;
use crate::store::Store;
use crate::transforms::Transforms;

/// How many named bindings deep a binding may refer before it is taken
/// for a cycle.
const MAX_NAMED_DEPTH: usize = 8;

/// The largest JSON part whose content a slice carries, in bytes (defined
/// beside how an address is read, which depends on it).
pub use panel_spec::address::MAX_INLINE_JSON;

/// How many tombstones a reference follows to reach its survivor.
const MAX_TOMBSTONES: usize = 8;

/// The fields of `record` that can't be edited now, read from the project
/// at `root`: each bound to a constant its file no longer defines once
/// ([`crate::bound::broken_here`]), with why, the field named as its kind
/// in `catalog` labels it.
fn locked(
    record: &ItemRecord,
    catalog: &KindCatalog,
    root: Option<&Path>,
) -> BTreeMap<String, String> {
    let Some(root) = root else {
        return BTreeMap::new();
    };
    let mut out = BTreeMap::new();
    for binding in &record.constants {
        let here = crate::bound::defined_here(root, &binding.path, &binding.name);
        if let Some(why) = crate::bound::broken_here(&binding.path, here) {
            let label = catalog.field_label(record.kind.as_str(), &binding.field);
            let reason = format!("{label}'s constant {} {why}", binding.name);
            out.insert(binding.field.clone(), reason);
        }
    }
    out
}

/// Each contracted part of `record`'s kind in `catalog`, by slot, with the
/// item's spec of it.
fn specs(record: &ItemRecord, catalog: &KindCatalog) -> BTreeMap<String, SliceSpec> {
    let Some(def) = catalog.get(record.kind.as_str()) else {
        return BTreeMap::new();
    };
    def.parts
        .iter()
        .filter_map(|slot| {
            let contract = slot.contract?;
            let found = catalog.part_spec(record.kind.as_str(), &slot.name, &record.fields);
            found.map(|found| {
                let spec = match found {
                    Ok(spec) => SliceSpec {
                        contract,
                        spec: spec.spec,
                        problems: Vec::new(),
                        unmet: Vec::new(),
                    },
                    Err(problems) => SliceSpec {
                        contract,
                        spec: Value::Null,
                        problems,
                        unmet: Vec::new(),
                    },
                };
                (slot.name.clone(), spec)
            })
        })
        .collect()
}

/// `record` as a view sees it, its parts' status and working copies read
/// from the project at `root` when it is on disk: each part's own copy,
/// kept under its address ([`SliceItem::address`]: the slot for the file
/// the slot alone names, `slot#n` for each other file of a slot that
/// holds many). A part whose file changed, under its record or under its
/// working copy, is stale; so is one whose file is there as recorded but
/// no longer meets what the item asks of it now ([`findings::unmet`], its
/// spec's `unmet` saying why), linked items found with `load`. This is
/// the one place a part's status is worked out: a panel's rows, the item
/// view and what an agent reads of an item all read it here.
pub fn slice_item(
    record: &ItemRecord,
    catalog: &KindCatalog,
    root: Option<&Path>,
    load: Lookup<'_>,
) -> SliceItem {
    let mut refs: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for link in &record.refs {
        refs.entry(link.name.clone())
            .or_default()
            .push(link.key().to_string());
    }
    let parts = record
        .parts
        .iter()
        .map(|part| {
            // A project file read as an item is its file as it is now:
            // nothing to hash again.
            let file = root
                .filter(|_| !is_project_file(record, part))
                .map(|root| part.status(root));
            let (status, now) = match file {
                None | Some(FileStatus::Present) => {
                    (PartStatus::Made, Some(part.blob.sha256.clone()))
                }
                Some(FileStatus::Changed { sha256 }) => (PartStatus::Stale, Some(sha256)),
                Some(FileStatus::Missing) => (PartStatus::Missing, None),
            };
            let value = root.and_then(|root| json_value(root, part));
            // A project file read as an item holds its text in its fields.
            let head = root
                .filter(|_| !is_project_file(record, part))
                .and_then(|root| text_head(root, part));
            let part = SlicePart {
                slot: part.slot.clone(),
                path: Some(part.path.to_string()),
                mime: Some(part.blob.mime_type.to_string()),
                sha256: Some(part.blob.sha256.clone()),
                status,
                working: None,
                value,
                size: Some(part.blob.size),
                head,
            };
            (part, now)
        })
        .collect::<Vec<_>>();
    // A project file that is not text, or only the start of whose text
    // was read, can't be edited.
    let policy = match record.file_text() {
        Some(false) => panel_spec::EditPolicy::Locked,
        _ => catalog
            .get(record.kind.as_str())
            .map(|kind| kind.policy)
            .unwrap_or_default(),
    };
    let (parts, now): (Vec<SlicePart>, Vec<Option<String>>) = parts.into_iter().unzip();
    let mut item = SliceItem {
        key: record.key().to_string(),
        kind: record.kind.to_string(),
        version: record.version,
        fields: record.fields.clone(),
        parts,
        refs,
        policy,
        derived: record.derivation.is_some(),
        pending: false,
        locked: locked(record, catalog, root),
        starts: BTreeMap::new(),
        specs: specs(record, catalog),
    };
    let key = record.key();
    for (at, (now, address)) in now.iter().zip(item.addresses()).enumerate() {
        // A copy that does not load is left out here; the store reports
        // it when it is changed.
        let Some(copy) = crate::working::load(root, &key, &address).ok().flatten() else {
            continue;
        };
        let part = &mut item.parts[at];
        let mut info = copy.info();
        info.stale = copy.stale || now.as_deref() != Some(copy.base_sha256.as_str());
        if info.stale {
            part.status = PartStatus::Stale;
        }
        part.working = Some(info);
    }
    if let Some(root) = root {
        held_to_spec(&mut item, record, catalog, (root, load));
    }
    item
}

/// `item`, the slice of `record`, with each part whose file is there as
/// recorded but no longer meets what the item asks of it now read as out
/// of date, that file alone, and its slot's spec saying why ([`findings::unmet`]): its
/// files read from the project at `root`, their facts kept by content
/// ([`Kept::for_root`]), so a file read before is not decoded again.
fn held_to_spec(
    item: &mut SliceItem,
    record: &ItemRecord,
    catalog: &KindCatalog,
    (root, load): (&Path, Lookup<'_>),
) {
    let hashed: BTreeMap<String, String> = record
        .parts
        .iter()
        .zip(&item.parts)
        .filter(|(part, shown)| shown.status == PartStatus::Made && !is_project_file(record, part))
        .map(|(part, _)| (part.path.to_string(), part.blob.sha256.clone()))
        .collect();
    let kept = Kept::for_root(Some(root));
    let files = Files {
        root,
        kept: &kept,
        hashed: &hashed,
    };
    let unmet = findings::unmet(catalog, record, load, &files);
    let out = |part: &SlicePart| {
        part.path
            .as_ref()
            .is_some_and(|path| unmet.files.contains(path))
    };
    let shown = item.parts.iter_mut().filter(|part| out(part));
    shown.for_each(|part| part.status = PartStatus::Stale);
    for (slot, errors) in unmet.slots {
        // Held to its spec only when complete, so the slot has one.
        item.specs
            .entry(slot)
            .and_modify(|spec| spec.unmet = errors);
    }
}

/// Whether `part` is the project file `record` is (`file/<path>`), read
/// as it is now.
fn is_project_file(record: &ItemRecord, part: &crate::item::PartRef) -> bool {
    record.kind.as_str() == crate::kind::FILE && part.path.as_str() == record.id.0
}

/// The content of `part`, a JSON file of at most [`MAX_INLINE_JSON`]
/// bytes in the project at `root`, read; `None` for any other part, or one
/// that is not there or does not parse.
fn json_value(root: &Path, part: &crate::item::PartRef) -> Option<Value> {
    if !is_inline_json(part.blob.mime_type.as_str(), part.blob.size) {
        return None;
    }
    let bytes = std::fs::read(root.join(part.path.as_str())).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// The start of `part`, a text file ([`is_text`]) in the project at
/// `root`, read: its first bytes, as text, as many as its type carries
/// ([`head_limit`]: more of a table file, whose rows are shown); `None`
/// for any other part, or one that is not there.
fn text_head(root: &Path, part: &crate::item::PartRef) -> Option<String> {
    if !is_text(part.blob.mime_type.as_str()) {
        return None;
    }
    let file = std::fs::File::open(root.join(part.path.as_str())).ok()?;
    let mut bytes = Vec::new();
    let most = head_limit(part.blob.mime_type.as_str());
    let read = file.take(most as u64).read_to_end(&mut bytes);
    read.ok()
        .map(|_| String::from_utf8_lossy(&bytes).into_owned())
}

/// A binding that can't be resolved, saying `message`.
fn unresolvable(message: impl Into<String>) -> PanelError {
    PanelError::new(ErrorCode::BindingUnresolvable, message)
}

/// What one resolution reads.
struct Resolver<'a> {
    /// The store.
    store: &'a Store,
    /// The kinds.
    catalog: KindCatalog,
    /// The panel's view state, for selections.
    view: &'a ViewState,
    /// The spec's named bindings.
    named: &'a BTreeMap<String, Binding>,
    /// Runs transform steps; without it a binding with steps is pending.
    transforms: Option<&'a Transforms>,
}

impl Resolver<'_> {
    /// The key `item` refers to now; `None` for an empty selection.
    fn key(&self, item: &ItemRef) -> Option<String> {
        match item {
            ItemRef::Key(key) => Some(key.clone()),
            ItemRef::Selection(name) => self.view.selected(name).first().cloned(),
            ItemRef::Linked { selection, link } => {
                let from = self.item(self.view.selected(selection).first()?).ok()?;
                let to = from.refs.iter().find(|to| &to.name == link)?;
                Some(format!("{}/{}", to.kind.as_str(), to.id.0))
            }
        }
    }

    /// The empty slice of `item`, which names no item now: an empty
    /// selection says to pick, and a picked item that links to nothing
    /// through the link followed says so, by its name.
    fn none(&self, item: &ItemRef) -> ModelSlice {
        let from = item
            .selection()
            .and_then(|name| self.view.selected(name).first());
        let from = from.and_then(|key| self.item(key).ok());
        match (item.link(), from) {
            (Some(link), Some(from)) => {
                let title = ["title", "name"]
                    .into_iter()
                    .find_map(|field| from.fields.get(field)?.as_str())
                    .map_or_else(|| from.id.0.clone(), str::to_owned);
                ModelSlice::Empty {
                    hint: format!("No {link} for {title} yet"),
                }
            }
            _ => empty(item),
        }
    }

    /// The item `key`, following tombstones to the survivor.
    fn item(&self, key: &str) -> Result<ItemRecord, PanelError> {
        let mut key = ItemKey::parse(key).map_err(unresolvable)?;
        for _ in 0..MAX_TOMBSTONES {
            let record = self
                .store
                .backend()
                .load_item(&key)
                .map_err(|e| unresolvable(e.to_string()))?
                .ok_or_else(|| unresolvable(format!("there is no item {key}")))?;
            match record.tombstone {
                Some(survivor) => key = survivor,
                None => return Ok(record),
            }
        }
        Err(unresolvable(format!("{key} is merged in a loop")))
    }

    /// Every live item.
    fn all(&self) -> Result<Vec<ItemRecord>, PanelError> {
        let items = self
            .store
            .backend()
            .load_all_items()
            .map_err(|e| unresolvable(e.to_string()))?;
        Ok(items
            .into_iter()
            .filter(|i| i.tombstone.is_none())
            .collect())
    }

    /// `record` as a view sees it.
    fn slice(&self, record: &ItemRecord) -> SliceItem {
        self.store.slice_item(record, &self.catalog)
    }

    /// `binding` resolved, `depth` named bindings down.
    fn resolve(&self, binding: &Binding, depth: usize) -> Result<ModelSlice, PanelError> {
        if !binding.transform.is_empty() {
            let Some(transforms) = self.transforms else {
                return Ok(ModelSlice::Pending);
            };
            let mut base = binding.clone();
            base.transform.clear();
            let slice = self.resolve(&base, depth)?;
            return transforms.apply(self.store, &self.catalog, &base, slice, &binding.transform);
        }
        match &binding.source {
            Source::Named(name) => {
                let Some(named) = self.named.get(name) else {
                    let names: Vec<String> = self.named.keys().cloned().collect();
                    return Err(unresolvable(format!("there is no binding named {name:?}"))
                        .suggest(panel_spec::suggest::near_owned(name, &names)));
                };
                if depth >= MAX_NAMED_DEPTH {
                    return Err(unresolvable(format!(
                        "the binding {name:?} refers to itself"
                    )));
                }
                let mut inner = named.clone();
                inner.asset = binding.asset.clone().or(inner.asset);
                self.resolve(&inner, depth + 1)
            }
            Source::Item(item) => {
                let Some(key) = self.key(item) else {
                    return Ok(self.none(item));
                };
                let record = self.item(&key)?;
                let item = self.slice(&record);
                match &binding.asset {
                    None => Ok(ModelSlice::Item { item }),
                    Some(slot) if self.catalog.slot(record.kind.as_str(), slot).is_some() => {
                        Ok(ModelSlice::Asset {
                            item,
                            slot: slot.clone(),
                        })
                    }
                    Some(slot) => Err(unresolvable(format!(
                        "a {} has no asset slot {slot:?}",
                        record.kind
                    ))),
                }
            }
            Source::Items { kind, filter } => {
                if self.catalog.get(kind).is_none() {
                    let ids: Vec<String> = self
                        .catalog
                        .kinds()
                        .iter()
                        .map(|k| k.id.to_string())
                        .collect();
                    return Err(unresolvable(format!("there is no kind {kind:?}"))
                        .suggest(panel_spec::suggest::near_owned(kind, &ids)));
                }
                // What its links must point at (`{beat: $beat}`), each the
                // item a selection holds now: none of them while one holds
                // nothing. The rest are its fields' values.
                let mut pointed: Vec<(&str, ItemKey)> = Vec::new();
                let mut values = filter.clone();
                for (link, want) in filter {
                    let Some(item) = panel_spec::binding::pointed_at(want) else {
                        continue;
                    };
                    let Some(key) = self.key(&item) else {
                        return Ok(self.none(&item));
                    };
                    pointed.push((link, self.item(&key)?.key()));
                    values.remove(link);
                }
                let points = |record: &ItemRecord| {
                    let has = |(link, to): &(&str, ItemKey)| {
                        let mut refs = record.refs.iter();
                        refs.any(|r| r.name == *link && r.key() == *to)
                    };
                    pointed.iter().all(has)
                };
                // Kind by kind, so a backend that projects a core kind
                // (tasks, agents) answers for it without listing it with
                // every item. The filter matches as a ref's `where` does:
                // a value, or one of a list; the kind's default for a field
                // an item leaves out.
                let filter = ItemFilter::from(&values);
                let mut items: Vec<(Option<f64>, SliceItem)> = Vec::new();
                for def in self.catalog.kinds() {
                    if !self.catalog.is_a(def.id.as_str(), kind) {
                        continue;
                    }
                    let records = self
                        .store
                        .backend()
                        .load_items(&def.id)
                        .map_err(|e| unresolvable(e.to_string()))?;
                    items.extend(
                        records
                            .iter()
                            .filter(|i| i.tombstone.is_none() && points(i))
                            .filter(|i| {
                                let value_of = |field: &str| {
                                    self.catalog.field_value(def.id.as_str(), &i.fields, field)
                                };
                                filter.matches(value_of)
                            })
                            .map(|i| (placed(i), self.slice(i))),
                    );
                }
                // Items that say where they come (`order`) come in that
                // order, the ones that don't after them, as they were.
                items.sort_by(|(a, _), (b, _)| {
                    let unplaced = a.is_none().cmp(&b.is_none());
                    unplaced.then(a.unwrap_or(0.0).total_cmp(&b.unwrap_or(0.0)))
                });
                let items = items.into_iter().map(|(_, item)| item).collect();
                Ok(ModelSlice::Collection { items })
            }
            Source::Linked { from, link } => {
                let Some(key) = self.key(from) else {
                    return Ok(self.none(from));
                };
                let record = self.item(&key)?;
                let items = self.linked(&record, link)?;
                Ok(ModelSlice::Collection {
                    items: items.iter().map(|i| self.slice(i)).collect(),
                })
            }
            Source::Field { item, path } => {
                let Some(key) = self.key(item) else {
                    return Ok(self.none(item));
                };
                let record = self.item(&key)?;
                let value = Value::Object(record.fields.clone())
                    .pointer(path)
                    .cloned()
                    .unwrap_or(Value::Null);
                Ok(ModelSlice::Field {
                    item: record.key().to_string(),
                    path: path.clone(),
                    value,
                })
            }
            Source::Log(filter) => self.log(filter),
            Source::Selection(name) => {
                let mut items = Vec::new();
                for key in self.view.selected(name) {
                    items.push(self.slice(&self.item(key)?));
                }
                Ok(ModelSlice::Collection { items })
            }
        }
    }

    /// The items `record` links through `link`, or, when its kind has no
    /// such link, the items that link to it through one of that name.
    fn linked(&self, record: &ItemRecord, link: &str) -> Result<Vec<ItemRecord>, PanelError> {
        let key = record.key();
        if self.catalog.reference(record.kind.as_str(), link).is_some()
            || record.refs.iter().any(|r| r.name == link)
        {
            let mut out = Vec::new();
            for target in record.refs.iter().filter(|r| r.name == link) {
                out.push(self.item(&target.key().to_string())?);
            }
            return Ok(out);
        }
        Ok(self
            .all()?
            .into_iter()
            .filter(|other| other.refs.iter().any(|r| r.name == link && r.key() == key))
            .collect())
    }

    /// The log entries `filter` wants, newest first.
    fn log(&self, filter: &LogFilter) -> Result<ModelSlice, PanelError> {
        let item = match &filter.item {
            Some(item) => match self.key(item) {
                Some(key) => Some(key),
                None => return Ok(self.none(item)),
            },
            None => None,
        };
        let query = LogQuery {
            item,
            kind: filter.kind.clone(),
            actor: filter.actor.clone(),
            after: None,
            limit: filter.limit.and_then(|limit| usize::try_from(limit).ok()),
        };
        let entries = self
            .store
            .log()
            .query(&query)
            .map_err(|e| unresolvable(e.to_string()))?;
        Ok(ModelSlice::Log {
            entries: entries.iter().filter_map(|e| e.as_slice_entry()).collect(),
        })
    }
}

/// The empty slice of a reference to an empty selection.
fn empty(item: &ItemRef) -> ModelSlice {
    let hint = match item.selection() {
        Some(name) => format!("Select {name}"),
        None => "Nothing to show".to_owned(),
    };
    ModelSlice::Empty { hint }
}

impl Store {
    /// `record` as a view sees it ([`slice_item`]), its files read from
    /// the project and the items it links read from the store: what every
    /// reader of an item (a panel, an agent) is given.
    pub fn slice_item(&self, record: &ItemRecord, catalog: &KindCatalog) -> SliceItem {
        let load = |key: &ItemKey| self.backend().load_item(key).ok().flatten();
        slice_item(record, catalog, self.root().as_deref(), &load)
    }

    /// `binding` resolved against the model, reading selections from
    /// `view` and named bindings from `named`.
    pub fn resolve(
        &self,
        binding: &Binding,
        view: &ViewState,
        named: &BTreeMap<String, Binding>,
    ) -> Result<ModelSlice, PanelError> {
        self.resolve_via(binding, view, named, None)
    }

    /// [`Store::resolve`], its transform steps run by `transforms`.
    pub fn resolve_with(
        &self,
        binding: &Binding,
        view: &ViewState,
        named: &BTreeMap<String, Binding>,
        transforms: &Transforms,
    ) -> Result<ModelSlice, PanelError> {
        self.resolve_via(binding, view, named, Some(transforms))
    }

    /// The resolution both entry points share.
    fn resolve_via(
        &self,
        binding: &Binding,
        view: &ViewState,
        named: &BTreeMap<String, Binding>,
        transforms: Option<&Transforms>,
    ) -> Result<ModelSlice, PanelError> {
        let catalog = self.catalog().map_err(|e| unresolvable(e.to_string()))?;
        let resolver = Resolver {
            store: self,
            catalog,
            view,
            named,
            transforms,
        };
        resolver.resolve(binding, 0)
    }
}

/// What a resolved binding depends on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Deps {
    /// These items.
    pub keys: BTreeSet<String>,
    /// Any item of these kinds (a collection, a backlink).
    pub kinds: BTreeSet<String>,
    /// The log: any change at all.
    pub log: bool,
}

impl Deps {
    /// What resolving `binding` to `slice` depends on, given the spec's
    /// `named` bindings.
    pub fn of(binding: &Binding, slice: &ModelSlice, named: &BTreeMap<String, Binding>) -> Self {
        let mut deps = Deps::default();
        let mut source = &binding.source;
        for _ in 0..MAX_NAMED_DEPTH {
            match source {
                Source::Named(name) => match named.get(name) {
                    Some(inner) => source = &inner.source,
                    None => break,
                },
                _ => break,
            }
        }
        match source {
            Source::Item(ItemRef::Key(key))
            | Source::Field {
                item: ItemRef::Key(key),
                ..
            }
            | Source::Linked {
                from: ItemRef::Key(key),
                ..
            } => {
                deps.keys.insert(key.clone());
            }
            Source::Items { kind, .. } => {
                deps.kinds.insert(kind.clone());
            }
            Source::Log(_) => deps.log = true,
            _ => {}
        }
        if let Source::Linked { .. } = source {
            // A backlink appears when any item links to it.
            for item in slice_items(slice) {
                deps.kinds.insert(item.kind.clone());
            }
        }
        for item in slice_items(slice) {
            deps.keys.insert(item.key.clone());
            for targets in item.refs.values() {
                deps.keys.extend(targets.iter().cloned());
            }
        }
        if let ModelSlice::Field { item, .. } = slice {
            deps.keys.insert(item.clone());
        }
        deps
    }

    /// Whether `changed` touches what it depends on.
    pub fn touched_by(&self, changed: &Changed) -> bool {
        (self.log && changed.seq.is_some())
            || changed.keys.iter().any(|key| self.keys.contains(key))
            || changed.kinds.iter().any(|kind| self.kinds.contains(kind))
    }
}

/// The items in `slice`.
fn slice_items(slice: &ModelSlice) -> Vec<&SliceItem> {
    match slice {
        ModelSlice::Item { item } | ModelSlice::Asset { item, .. } => vec![item],
        ModelSlice::Collection { items } => items.iter().collect(),
        _ => Vec::new(),
    }
}

/// Which of a panel's bindings each change touches.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Subscriptions {
    /// Binding name (a component slot, a named binding) → what it
    /// depends on.
    bindings: BTreeMap<String, Deps>,
}

impl Subscriptions {
    /// None yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Track `name`, last resolved from `binding` to `slice`.
    pub fn track(
        &mut self,
        name: &str,
        binding: &Binding,
        slice: &ModelSlice,
        named: &BTreeMap<String, Binding>,
    ) {
        self.bindings
            .insert(name.to_owned(), Deps::of(binding, slice, named));
    }

    /// Stop tracking `name`.
    pub fn untrack(&mut self, name: &str) {
        self.bindings.remove(name);
    }

    /// The tracked bindings `changed` touches, by name.
    pub fn affected(&self, changed: &Changed) -> Vec<String> {
        self.bindings
            .iter()
            .filter(|(_, deps)| deps.touched_by(changed))
            .map(|(name, _)| name.clone())
            .collect()
    }
}

/// Where `item` says it comes among its kind's items: its `order` field,
/// when that is a number.
fn placed(item: &ItemRecord) -> Option<f64> {
    item.fields.get(ORDER_FIELD).and_then(Value::as_f64)
}

/// The field an item's place among its kind's items is kept in, which a
/// list is shown by and dragging a row rewrites.
pub const ORDER_FIELD: &str = "order";

#[cfg(test)]
mod tests;
