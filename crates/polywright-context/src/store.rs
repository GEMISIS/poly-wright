//! The one door every change to kinds and items goes through:
//! [`Store::apply`].
//!
//! A change arrives as an [`Envelope`]: a panel-spec [`Mutation`], who
//! makes it ([`Actor`]), from where ([`Origin`]), the version of the item
//! the writer last saw (the version guard), the run's [`RunScope`] when an
//! agent makes it, and what to do about possible duplicates when it
//! creates an item ([`OnDuplicate`]). The store checks it against the
//! kind's schema and edit policy, the scope, the guard, and that links
//! point at items that exist; applies it atomically, each item it changes
//! one version on; logs it with what undoes it ([`crate::log`]); and
//! announces it ([`crate::bus`]). A change it will not make is a
//! [`Refusal`], which maps to a panel-spec [`PanelError`] an agent can act
//! on.
//!
//! In-process writers that hold a whole record (an agent's output landed
//! as an item, a scaffold) use [`Store::apply_record`], which takes the
//! same checks, version, log and announcement. Where only a borrowed
//! [`ItemStore`] is at hand, the free functions [`apply`] and
//! [`apply_record`] do the same without a long-lived store; their changes
//! reach a project's subscribers through the bus shared by its root.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};

use panel_spec::error::{ErrorCode, PanelError};
use panel_spec::slice::{Actor, Mutation, MutationKind, Origin};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::backend::{ItemStore, StoreError};
use crate::bus::{Bus, Changed};
use crate::files::external::WatchState;
use crate::item::ItemRecord;
use crate::kind::KindDef;
use crate::log::{LandingUndo, Log};
use crate::registry::Candidate;
use crate::working::WorkingCopy;
use panel_spec::raster::Raster;
use panel_spec::slice::LayerInfo;

mod commit;
mod ops;
mod rehearse;
mod undo;

pub use ops::record::effects as record_effects;
pub use ops::text::MAX_FILE_TEXT_BYTES;
pub use rehearse::{rehearse, rehearsed_item};

/// What to do when an item being created may already exist.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "choice", rename_all = "snake_case")]
pub enum OnDuplicate {
    /// Refuse with the candidates, so someone decides (the default).
    #[default]
    Ask,
    /// Use the existing item instead: nothing is written.
    Reuse,
    /// Create it, linked to the best candidate by `rel`.
    Link {
        /// How the new item relates to the existing one.
        rel: Relation,
    },
    /// Create it anyway; the candidates are kept in its provenance.
    CreateAnyway,
}

/// How an item relates to a near duplicate it was created beside. Every
/// kind takes these links, whatever refs it declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Relation {
    /// A variant of it.
    VariantOf,
    /// Made from it.
    DerivedFrom,
    /// Related to it.
    RelatedTo,
}

impl Relation {
    /// Every relation.
    pub const ALL: [Relation; 3] = [
        Relation::VariantOf,
        Relation::DerivedFrom,
        Relation::RelatedTo,
    ];

    /// Its link name, `variant_of`, `derived_from` or `related_to`.
    pub fn name(self) -> &'static str {
        match self {
            Relation::VariantOf => "variant_of",
            Relation::DerivedFrom => "derived_from",
            Relation::RelatedTo => "related_to",
        }
    }
}

/// What an agent's run may change. Anything else it tries is refused as
/// out of scope.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunScope {
    /// The kinds it may create items of (and register, when new).
    #[serde(default)]
    pub create_kinds: BTreeSet<String>,
    /// The items it may change, by `kind/id`.
    #[serde(default)]
    pub mutate_items: BTreeSet<String>,
    /// The kinds whose items it may change, and which it may register.
    #[serde(default)]
    pub mutate_kinds: BTreeSet<String>,
}

/// A change, and everything the store needs to judge it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    /// The change.
    pub mutation: Mutation,
    /// Who makes it.
    pub actor: Actor,
    /// From where.
    pub origin: Origin,
    /// The version of the item it changes that the writer last saw;
    /// `None` takes whatever is there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_version: Option<u64>,
    /// What the run making it may change; `None` for people and
    /// PolyWright itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<RunScope>,
    /// For a create, what to do about possible duplicates.
    #[serde(default)]
    pub on_duplicate: OnDuplicate,
}

impl Envelope {
    /// `mutation` by `actor` from `origin`, unguarded and unscoped.
    pub fn new(mutation: Mutation, actor: Actor, origin: Origin) -> Self {
        Self {
            mutation,
            actor,
            origin,
            base_version: None,
            scope: None,
            on_duplicate: OnDuplicate::Ask,
        }
    }

    /// Held unless the item is still at `version`.
    pub fn base(mut self, version: u64) -> Self {
        self.base_version = Some(version);
        self
    }

    /// Refused when outside `scope`.
    pub fn scope(mut self, scope: RunScope) -> Self {
        self.scope = Some(scope);
        self
    }

    /// For a create, `choice` about possible duplicates.
    pub fn on_duplicate(mut self, choice: OnDuplicate) -> Self {
        self.on_duplicate = choice;
        self
    }

    /// A run's proposal the person accepted (from the inbox, or as
    /// "theirs" on a held change's card): applied as the agent's still,
    /// but no longer fenced by the run's scope. The scope held what the run
    /// could propose; the person is the asker, and their yes to this very
    /// change wins, a value a part is held to included.
    pub fn accepted(mut self) -> Self {
        self.scope = None;
        self
    }
}

/// A field two merged items both had, with different values. The
/// survivor's value was kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FieldConflict {
    /// The field.
    pub field: String,
    /// The survivor's value, which was kept.
    pub survivor: Value,
    /// The duplicate's value.
    pub duplicate: Value,
}

/// What an applied change did.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Applied {
    /// Its log entry; `None` when nothing was written (a reused item).
    pub seq: Option<u64>,
    /// The items it changed, by `kind/id`.
    pub keys: Vec<String>,
    /// The kinds it changed.
    pub kinds: Vec<String>,
    /// Each changed item's version now (absent for one it removed).
    pub versions: BTreeMap<String, u64>,
    /// The item it created.
    pub created: Option<String>,
    /// The existing item used instead of creating one.
    pub reused: Option<String>,
    /// For a merge, the fields both items had differently.
    pub conflicts: Vec<FieldConflict>,
    /// For a merge, the duplicate's working copies left on it, as
    /// `kind/id#slot`: they sit on another version of the file than the
    /// survivor's, so the conflict resolver offers a rebase.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept_working: Vec<String>,
    /// For a copy, what it carried and what it left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copied: Option<Box<Copied>>,
}

/// What a copy ([`Mutation::CopyItem`]) carried from one item to another,
/// by the target's names, and what it left out, by the source's.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Copied {
    /// The item copied.
    pub from: String,
    /// The item it was copied to: the new one, or the one copied onto.
    pub to: String,
    /// The fields it wrote on the target.
    #[serde(default)]
    pub fields: Vec<String>,
    /// The parts whose files it wrote for the target.
    #[serde(default)]
    pub parts: Vec<String>,
    /// The links it set on the target.
    #[serde(default)]
    pub links: Vec<String>,
    /// What it left out, and why.
    #[serde(default)]
    pub skipped: Vec<Skipped>,
}

/// Something a copy left out ([`Copied::skipped`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skipped {
    /// What sort of thing it is.
    pub what: CopyPart,
    /// Its name on the item copied.
    pub name: String,
    /// Why the target did not take it, in words.
    pub why: String,
}

/// The sorts of thing a copy carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CopyPart {
    /// A field.
    Field,
    /// A part: the files in one slot.
    Part,
    /// A link.
    Link,
}

impl CopyPart {
    /// Its word, `field`, `part` or `link`.
    pub fn word(self) -> &'static str {
        match self {
            CopyPart::Field => "field",
            CopyPart::Part => "part",
            CopyPart::Link => "link",
        }
    }
}

impl Copied {
    /// What it left out as sentences, one each: "its field hp: a boss has
    /// no field hp".
    pub fn skipped_lines(&self) -> Vec<String> {
        self.skipped
            .iter()
            .map(|skip| format!("its {} {}: {}", skip.what.word(), skip.name, skip.why))
            .collect()
    }

    /// What it did, in words, for whoever asked: what it carried, by sort,
    /// then a line for each thing it left out.
    pub fn said(&self) -> String {
        let sorts = [
            ("fields", &self.fields),
            ("parts", &self.parts),
            ("links", &self.links),
        ];
        let carried: Vec<String> = sorts
            .iter()
            .filter(|(_, names)| !names.is_empty())
            .map(|(sort, names)| format!("its {sort} {}", names.join(", ")))
            .collect();
        let (from, to) = (&self.from, &self.to);
        let mut said = match carried.is_empty() {
            true => format!("Copied nothing from {from} to {to}."),
            false => format!("Copied {from} to {to}: {}.", carried.join("; ")),
        };
        for line in self.skipped_lines() {
            said.push_str(&format!("\nLeft out {line}."));
        }
        said
    }
}

/// Why a change was not made.
#[derive(Debug, Clone, PartialEq)]
pub enum Refusal {
    /// It breaks a rule: the schema, the edit policy, the run's scope, or
    /// it names what does not exist.
    Rejected(PanelError),
    /// The item changed since the writer saw it: held, for the conflict
    /// resolver.
    Held {
        /// The item.
        item: String,
        /// The version the writer saw.
        base: u64,
        /// Its version now (0 when it is gone).
        current: u64,
    },
    /// The item may already exist; the candidates say which and why.
    PossibleDuplicate {
        /// The candidates, exact matches first, then the nearest.
        candidates: Vec<Candidate>,
    },
    /// The store does not apply this kind of change yet.
    Unsupported {
        /// Its kind.
        op: MutationKind,
    },
    /// Reading or writing the project failed.
    Failed {
        /// What failed.
        message: String,
    },
}

impl Refusal {
    /// A [`Refusal::Rejected`] with `code` saying `message`.
    pub(crate) fn rejected(code: ErrorCode, message: impl Into<String>) -> Self {
        Refusal::Rejected(PanelError::new(code, message))
    }

    /// The refusal as an agent-legible [`PanelError`]. A held change is a
    /// stale base, `StaleWorkingCopy`; one not yet supported is
    /// `MutationNotPermitted`, as is a failed read or write.
    pub fn panel_error(&self) -> PanelError {
        match self {
            Refusal::Rejected(error) => error.clone(),
            Refusal::Held {
                item,
                base,
                current,
            } => PanelError::new(
                ErrorCode::StaleWorkingCopy,
                format!("{item} changed since version {base}: it is at {current} now, so this change is held"),
            )
            .expected(format!("version {base}"))
            .actual(format!("version {current}")),
            Refusal::PossibleDuplicate { candidates } => {
                let keys: Vec<&str> = candidates.iter().map(|c| c.existing.as_str()).collect();
                PanelError::new(
                    ErrorCode::PossibleDuplicate,
                    format!("this may already exist: {}", keys.join(", ")),
                )
                .suggest(keys)
            }
            Refusal::Unsupported { op } => PanelError::new(
                ErrorCode::MutationNotPermitted,
                format!("the store does not apply {op:?} yet"),
            ),
            Refusal::Failed { message } => {
                PanelError::new(ErrorCode::MutationNotPermitted, message.clone())
            }
        }
    }

    /// Its error code.
    pub fn code(&self) -> ErrorCode {
        self.panel_error().code
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.panel_error())
    }
}

impl std::error::Error for Refusal {}

impl From<StoreError> for Refusal {
    fn from(error: StoreError) -> Self {
        Refusal::Failed {
            message: error.to_string(),
        }
    }
}

/// Every write in this process, one at a time: a change is checked
/// against what it reads and written before the next is checked.
fn write_lock() -> MutexGuard<'static, ()> {
    static WRITES: Mutex<()> = Mutex::new(());
    WRITES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a store holds.
struct Inner {
    /// Where kinds and items are kept.
    backend: Arc<dyn ItemStore>,
    /// The mutation log.
    log: Log,
    /// Where changes are announced.
    bus: Arc<Bus>,
    /// What undoes a landing, once the host gives one.
    landing: RwLock<Option<Arc<dyn LandingUndo>>>,
    /// The project files' fingerprints and the records' problems.
    watch: Mutex<WatchState>,
    /// The landings being undone now.
    undoing: Mutex<BTreeSet<u64>>,
}

/// A project's model store: the one writer of its kinds and items. Cheap
/// to clone; every clone is the same store, safe to share across threads.
#[derive(Clone)]
pub struct Store {
    /// What it holds.
    inner: Arc<Inner>,
}

impl fmt::Debug for Store {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Store")
            .field("root", &self.inner.backend.project_root())
            .finish_non_exhaustive()
    }
}

impl Store {
    /// The store over `backend`: its log is the project's, on disk, when
    /// the backend keeps the project on disk, and in memory otherwise.
    pub fn new(backend: Arc<dyn ItemStore>) -> Self {
        let root = backend.project_root();
        Self {
            inner: Arc::new(Inner {
                log: Log::for_root(root.as_deref()),
                bus: Bus::for_root(root.as_deref()),
                backend,
                landing: RwLock::new(None),
                watch: Mutex::default(),
                undoing: Mutex::default(),
            }),
        }
    }

    /// What it remembers of the project's files between checks.
    pub(crate) fn watch(&self) -> MutexGuard<'_, WatchState> {
        self.inner
            .watch
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Where its kinds and items are kept, for reading.
    pub fn backend(&self) -> &dyn ItemStore {
        self.inner.backend.as_ref()
    }

    /// Its mutation log.
    pub fn log(&self) -> &Log {
        &self.inner.log
    }

    /// The project's root, when it is on disk.
    pub fn root(&self) -> Option<PathBuf> {
        self.inner.backend.project_root()
    }

    /// Check `envelope`'s change and apply it, or say why not.
    pub fn apply(&self, envelope: Envelope) -> Result<Applied, Refusal> {
        if let Mutation::CommitAsset { item, .. } = &envelope.mutation {
            // A file changed outside is recorded first, so the commit is
            // judged against it.
            self.check_item_files(item);
        }
        let _writing = write_lock();
        let result = ops::apply(self.backend(), &self.inner.log, &envelope);
        announced(&self.inner.bus, &envelope, result)
    }

    /// Check each of `envelopes` and apply it, in order, as one batch from
    /// one interaction: each result says what it did or why not, and a
    /// refusal does not stop the rest.
    pub fn apply_all(&self, envelopes: Vec<Envelope>) -> Vec<Result<Applied, Refusal>> {
        envelopes
            .into_iter()
            .map(|envelope| self.apply(envelope))
            .collect()
    }

    /// Save `record` whole, as a trusted in-process writer holding one
    /// (an agent's output landed as an item): checked against its kind and
    /// edit policy, held unless the item is still at `base_version`, one
    /// version on, logged and announced.
    pub fn apply_record(
        &self,
        record: ItemRecord,
        actor: Actor,
        origin: Origin,
        base_version: Option<u64>,
    ) -> Result<Applied, Refusal> {
        let _writing = write_lock();
        let (applied, changed) = ops::apply_record(
            self.backend(),
            &self.inner.log,
            record,
            &actor,
            &origin,
            base_version,
        )?;
        self.inner.bus.send(changed);
        Ok(applied)
    }

    /// Register `defs` together, as `actor` from `origin`: kinds that
    /// link to each other register at once (see
    /// [`Mutation::RegisterType`] for one).
    pub fn register_kinds(
        &self,
        defs: Vec<KindDef>,
        actor: Actor,
        origin: Origin,
    ) -> Result<Applied, Refusal> {
        let _writing = write_lock();
        let (applied, changed) =
            ops::register_kinds(self.backend(), &self.inner.log, defs, &actor, &origin)?;
        self.inner.bus.send(changed);
        Ok(applied)
    }

    /// Undo the log entry `seq` as `actor`: put back what it changed, as a
    /// new entry from [`Origin::Undo`]. Held when something it changed
    /// changed again since, unless `force`. A landing is undone by the
    /// host's [`LandingUndo`], once, and outside the store's write lock,
    /// so the Lander may write to the store while it undoes.
    pub fn undo(&self, seq: u64, actor: Actor, force: bool) -> Result<Applied, Refusal> {
        let landing = self
            .inner
            .landing
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let (applied, changed) = undo::undo(
            self.backend(),
            &self.inner.log,
            seq,
            &actor,
            force,
            landing.as_deref(),
            &self.inner.undoing,
        )?;
        self.inner.bus.send(changed);
        Ok(applied)
    }

    /// Record that the task `task` landed, as the Lander recorded it
    /// (`lander_record`), so History shows it and undo reaches it.
    pub fn record_landing(
        &self,
        task: &str,
        lander_record: Value,
        actor: Actor,
    ) -> Result<u64, StoreError> {
        let _writing = write_lock();
        let seq = self.inner.log.append_landed(task, lander_record, actor)?;
        self.inner.bus.send(Changed {
            seq: Some(seq),
            ..Changed::default()
        });
        Ok(seq)
    }

    /// Undo landings with `handler` from now on.
    pub fn set_landing_undo(&self, handler: Arc<dyn LandingUndo>) {
        *self
            .inner
            .landing
            .write()
            .unwrap_or_else(PoisonError::into_inner) = Some(handler);
    }

    /// `item`'s file in the asset `slot` with the visible layers of its
    /// working copy on top, as panels render it (the file alone when it
    /// has no copy). The file itself is untouched until
    /// [`Mutation::CommitAsset`].
    pub fn composite(&self, item: &str, slot: &str) -> Result<Raster, Refusal> {
        ops::working::composite(self.backend(), item, slot)
    }

    /// The layers of `item`'s working copy of `slot`, bottom first,
    /// payloads and all, for an agent that asks for the stack rather than
    /// the composite; none when it has no copy.
    pub fn layers(&self, item: &str, slot: &str) -> Result<Vec<LayerInfo>, Refusal> {
        let copy = ops::working::copy(self.backend(), item, slot)?;
        Ok(copy.map(|copy| copy.layers).unwrap_or_default())
    }

    /// `item`'s working copy of `slot` whole (base, stale flag, layers);
    /// `None` when it has none.
    pub fn working_copy(&self, item: &str, slot: &str) -> Result<Option<WorkingCopy>, Refusal> {
        ops::working::copy(self.backend(), item, slot)
    }

    /// The decoded picture of the image layer `layer` (from a slice's
    /// [`LayerInfo`]), from the blob cache: what a canvas hands
    /// [`panel_spec::raster::composite`] for it.
    pub fn layer_picture(&self, layer: &LayerInfo) -> Result<Raster, Refusal> {
        ops::working::picture(self.backend(), layer)
    }

    /// For the file watcher: mark `item`'s working copy of `slot` stale
    /// when its file is no longer the version the copy sits on (and not
    /// stale once it is again), announcing the item when that changed.
    /// Whether the copy is stale now (`false` when there is none).
    pub fn mark_stale_if_changed(&self, item: &str, slot: &str) -> Result<bool, Refusal> {
        let _writing = write_lock();
        let (stale, changed) = ops::working::sync_stale(self.backend(), item, slot)?;
        if changed {
            self.inner.bus.send(Changed {
                keys: vec![item.to_owned()],
                ..Changed::default()
            });
        }
        Ok(stale)
    }

    /// Hear about every change from now on.
    pub fn subscribe(&self) -> std::sync::mpsc::Receiver<Changed> {
        self.inner.bus.subscribe()
    }

    /// Announce that `paths` changed on disk behind the store's back (an
    /// edit by hand, a `git pull`, another process): the items and kinds
    /// whose records they are. What was announced.
    pub fn reload_from_disk(&self, paths: &[PathBuf]) -> Changed {
        let changed = match self.root() {
            Some(root) => changed_paths(&root, paths),
            None => Changed::default(),
        };
        if !changed.is_empty() {
            self.inner.bus.send(changed.clone());
        }
        changed
    }
}

/// Announce what `result` changed on `bus`: what it applied, or for a
/// commit refused as stale, the item (its copy was just marked stale).
fn announced(
    bus: &Bus,
    envelope: &Envelope,
    result: Result<(Applied, Changed), Refusal>,
) -> Result<Applied, Refusal> {
    match result {
        Ok((applied, changed)) => {
            bus.send(changed);
            Ok(applied)
        }
        Err(refusal) => {
            if let (Refusal::Rejected(error), Mutation::CommitAsset { item, .. }) =
                (&refusal, &envelope.mutation)
                && error.code == ErrorCode::StaleWorkingCopy
            {
                bus.send(Changed {
                    keys: vec![item.clone()],
                    ..Changed::default()
                });
            }
            Err(refusal)
        }
    }
}

/// The items and kinds whose records in the project at `root` are among
/// `paths` (absolute, or relative to the root).
fn changed_paths(root: &Path, paths: &[PathBuf]) -> Changed {
    let state = root.join(crate::MARKER_DIR);
    let mut changed = Changed::default();
    for path in paths {
        let full = match path.is_absolute() {
            true => path.clone(),
            false => root.join(path),
        };
        let Ok(rest) = full.strip_prefix(&state) else {
            continue;
        };
        if rest.extension().and_then(|ext| ext.to_str()) != Some(crate::backend::RECORD_EXTENSION) {
            continue;
        }
        let parts: Vec<String> = rest
            .components()
            .map(|part| part.as_os_str().to_string_lossy().into_owned())
            .collect();
        let stem = |name: &str| {
            name.rsplit_once('.')
                .map_or(name, |(stem, _)| stem)
                .to_owned()
        };
        match parts.as_slice() {
            [dir, file] if dir == crate::backend::KINDS_DIR => changed.kinds.push(stem(file)),
            [dir, kind, file] if dir == crate::backend::ITEMS_DIR => {
                changed.keys.push(format!("{kind}/{}", stem(file)));
                if !changed.kinds.contains(kind) {
                    changed.kinds.push(kind.clone());
                }
            }
            _ => {}
        }
    }
    changed
}

/// Check `envelope`'s change and apply it to `backend`, without a
/// long-lived [`Store`]: logged in the project's log when it is on disk,
/// and announced on the bus its root shares.
pub fn apply(backend: &dyn ItemStore, envelope: Envelope) -> Result<Applied, Refusal> {
    let root = backend.project_root();
    let log = Log::for_root(root.as_deref());
    let _writing = write_lock();
    let result = ops::apply(backend, &log, &envelope);
    announced(&Bus::for_root(root.as_deref()), &envelope, result)
}

/// [`Store::apply_record`] on a borrowed `backend` (see [`apply`]).
pub fn apply_record(
    backend: &dyn ItemStore,
    record: ItemRecord,
    actor: Actor,
    origin: Origin,
    base_version: Option<u64>,
) -> Result<Applied, Refusal> {
    let root = backend.project_root();
    let log = Log::for_root(root.as_deref());
    let _writing = write_lock();
    let (applied, changed) =
        ops::apply_record(backend, &log, record, &actor, &origin, base_version)?;
    Bus::for_root(root.as_deref()).send(changed);
    Ok(applied)
}

/// [`Store::register_kinds`] on a borrowed `backend` (see [`apply`]).
pub fn register_kinds(
    backend: &dyn ItemStore,
    defs: Vec<KindDef>,
    actor: Actor,
    origin: Origin,
) -> Result<Applied, Refusal> {
    let root = backend.project_root();
    let log = Log::for_root(root.as_deref());
    let _writing = write_lock();
    let (applied, changed) = ops::register_kinds(backend, &log, defs, &actor, &origin)?;
    Bus::for_root(root.as_deref()).send(changed);
    Ok(applied)
}

#[cfg(test)]
mod tests;
